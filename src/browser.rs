// --- Núcleo del navegador, protocolo app:// y modo transparente ---

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use tao::dpi::{PhysicalPosition, PhysicalSize};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
#[cfg(target_os = "windows")]
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::{Fullscreen, Icon, Window, WindowBuilder, WindowId};
use wry::http::{Request, Response, StatusCode};
use wry::{NewWindowResponse, PageLoadEvent, RGBA, Rect, WebContext, WebView, WebViewBuilder};

#[cfg(target_os = "linux")]
use gtk::prelude::*;
#[cfg(target_os = "linux")]
use tao::platform::unix::WindowExtUnix;
#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;
#[cfg(target_os = "windows")]
use wry::WebViewBuilderExtWindows;

use crate::adblock_engine::{self, AdblockShields};
use crate::addons::{self, AddonManager};
use crate::auth;
use crate::bookmarks;
use crate::display_audit::{self, AuditTarget};
use crate::downloads::{self, DownloadManager};
use crate::importer;
use crate::ipc::{
    AppEvent, BackdropMode, BackgroundMode, DownloadId, HostEvent, OverlayRect, TabId, UiCommand,
    UiLayoutMode, WebViewSource,
};
use crate::mcp::{self, McpCommand, McpReply, McpServer};
use crate::passwords::{self, PasswordVault};
use crate::permissions::PermissionManager;
use crate::scriptlets;
use crate::search::SearchEngine;
use crate::security;
use crate::settings::{PhysRect, SettingsManager};
use crate::shortcuts;
use crate::storage::{self, Storage};
use crate::tabs::{SplitDir, Tab, TabManager};
use crate::updater;

// --- Constantes y assets embebidos ---

pub const CHROME_HEIGHT: f64 = 78.0;
pub const APP_SCHEME: &str = "app";
pub const APP_UI_URL: &str = "app://ui";
pub const APP_NEWTAB_URL: &str = "app://newtab";
pub const APP_ADDONS_URL: &str = "app://addons";
pub const APP_SETTINGS_URL: &str = "app://settings";
pub const APP_DOWNLOADS_URL: &str = "app://downloads";
pub const APP_BLOCKED_URL: &str = "app://blocked";
pub const APP_UNSAFE_WARNING_URL: &str = "app://unsafe-warning";
pub const APP_TILE_OVERLAY_URL: &str = "app://tile-overlay";
pub const TRANSPARENT_BG: RGBA = (0, 0, 0, 0);
pub const OPAQUE_BG: RGBA = (11, 12, 14, 255);
pub const INCOGNITO_BG: RGBA = (11, 12, 14, 255);
static BACKDROP_IS_TRANSPARENT: AtomicBool = AtomicBool::new(true);
#[cfg(target_os = "windows")]
static FULLSCREEN_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

fn initial_tab_bg(transparent: bool, backdrop_mode: BackdropMode) -> RGBA {
    if transparent && backdrop_mode != BackdropMode::Solid {
        TRANSPARENT_BG
    } else {
        OPAQUE_BG
    }
}

fn initial_incognito_tab_bg() -> RGBA {
    INCOGNITO_BG
}

const OPAQUE_EXTERNAL_BG_JS: &str = r#"(() => {
  if (window.self !== window.top) {
    return;
  }
  if ((location.protocol !== 'http:' && location.protocol !== 'https:') || location.hostname === 'app.localhost') {
    return;
  }
  const isTransparentBg = (el) => {
    if (!el) return true;
    const bg = getComputedStyle(el).backgroundColor;
    return !bg || bg === 'transparent' || bg === 'rgba(0, 0, 0, 0)';
  };
  const ensureOpaqueBg = () => {
    const html = document.documentElement;
    if (!html || html.style.backgroundColor) return;
    if (!isTransparentBg(html) || !isTransparentBg(document.body)) return;
    const cs = (getComputedStyle(html).colorScheme || '').toLowerCase();
    const useDark = cs.includes('dark') && !cs.includes('light');
    html.style.backgroundColor = useDark ? '#121216' : '#ffffff';
  };
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', ensureOpaqueBg, { once: true });
  } else {
    ensureOpaqueBg();
  }
  window.addEventListener('load', ensureOpaqueBg, { once: true });
})();"#;
const PEEK_LINK_CLICK_JS: &str = r#"(() => {
  if (window.__navitoPeekLinkHooked) return;
  window.__navitoPeekLinkHooked = true;
  document.addEventListener('click', (e) => {
    if (!e.shiftKey || e.ctrlKey || e.altKey || e.metaKey || e.button !== 0) return;
    if (location.protocol === 'app:') return;
    const targetEl = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!targetEl) return;
    const rawHref = targetEl.getAttribute('href') || targetEl.href;
    if (!rawHref) return;
    let resolved;
    try {
      resolved = new URL(rawHref, location.href);
    } catch (_) {
      return;
    }
    if (resolved.protocol !== 'http:' && resolved.protocol !== 'https:') return;
    if (
      resolved.origin === location.origin &&
      resolved.pathname === location.pathname &&
      resolved.search === location.search &&
      resolved.hash
    ) {
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (window.ipc && window.ipc.postMessage) {
      window.ipc.postMessage(JSON.stringify({ type: 'OpenPeek', url: resolved.href }));
    }
  }, { capture: true });
})();"#;
const PEEK_ESCAPE_JS: &str = r#"(() => {
  if (window.__navitoPeekEscHooked) return;
  window.__navitoPeekEscHooked = true;
  window.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || e.shiftKey || e.ctrlKey || e.altKey || e.metaKey) return;
    e.preventDefault();
    e.stopPropagation();
    if (window.ipc && window.ipc.postMessage) {
      window.ipc.postMessage(JSON.stringify({ type: 'ClosePeek' }));
    }
  }, { capture: true });
})();"#;
const SEARCH_RESULT_LIMIT: usize = 8;
const SETTING_CLEAN_EXIT: &str = "session_clean_exit";

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

const UI_HTML: &str = include_str!("../assets/ui.html");
const TOKENS_CSS: &str = include_str!("../assets/tokens.css");
const UI_CSS: &str = include_str!("../assets/ui.css");
const UI_JS: &str = include_str!("../assets/ui.js");
const I18N_JS: &str = include_str!("../assets/i18n.js");
const NEWTAB_HTML: &str = include_str!("../assets/newtab.html");
const NEWTAB_CSS: &str = include_str!("../assets/newtab.css");
const NEWTAB_JS: &str = include_str!("../assets/newtab.js");
const ADDONS_HTML: &str = include_str!("../assets/addons_panel.html");
const ADDONS_CSS: &str = include_str!("../assets/addons_panel.css");
const ADDONS_JS: &str = include_str!("../assets/addons_panel.js");
const SETTINGS_HTML: &str = include_str!("../assets/settings.html");
const SETTINGS_CSS: &str = include_str!("../assets/settings.css");
const SETTINGS_JS: &str = include_str!("../assets/settings.js");
const DOWNLOADS_HTML: &str = include_str!("../assets/downloads.html");
const DOWNLOADS_CSS: &str = include_str!("../assets/downloads.css");
const DOWNLOADS_JS: &str = include_str!("../assets/downloads.js");
const UNSAFE_WARNING_HTML: &str = include_str!("../assets/unsafe_warning.html");
const UNSAFE_WARNING_CSS: &str = include_str!("../assets/unsafe_warning.css");
const UNSAFE_WARNING_JS: &str = include_str!("../assets/unsafe_warning.js");
const TILE_OVERLAY_HTML: &str = include_str!("../assets/tile_overlay.html");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelMode {
    Closed,
    Hub,
    Prompt,
    Shield,
    Downloads,
}

impl PanelMode {
    fn as_str(self) -> &'static str {
        match self {
            PanelMode::Closed => "closed",
            PanelMode::Hub => "hub",
            PanelMode::Prompt => "prompt",
            PanelMode::Shield => "shield",
            PanelMode::Downloads => "downloads",
        }
    }
}

pub enum FlowAction {
    Continue,
    Exit,
}

// --- Estado principal ---

struct IncognitoDir(PathBuf);

impl Drop for IncognitoDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct DetachedWindow {
    window: Window,
    chrome_ui: WebView,
    tile_overlay: WebView,
    tabs: TabManager,
    split_dividers: Arc<Mutex<Vec<crate::tabs::SplitDivider>>>,
    split_handles: SplitHandlePool,
    overlay_rects: Vec<OverlayRect>,
    is_incognito: bool,
    is_always_on_top: bool,
    dragging_for_dock: bool,
    ai_drawer_open: bool,
    incognito_context: Option<WebContext>,
    _incognito_dir: Option<IncognitoDir>,
    pending_incognito_reveal: Option<(TabId, Vec<TabId>)>,
    #[cfg(target_os = "linux")]
    fixed_container: gtk::Fixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneDragDrop {
    Untile,
    Swap(TabId),
    Split(TabId, crate::ipc::DockZone),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReconcileSnapshot {
    size: (u32, u32),
    dpi: u32,
    dpi_bits: u64,
    monitor: isize,
    chrome: PhysRect,
    content: PhysRect,
    layout_mode: UiLayoutMode,
    bookmarks: bool,
    collapsed: bool,
    vertical_tabs: bool,
    vertical_tabs_collapsed: bool,
    fullscreen: bool,
}

struct PeekState {
    webview: WebView,
    url: String,
    domain: String,
    title: String,
    last_logical_rects: Option<(OverlayRect, OverlayRect)>,
}

struct PendingScreenshot {
    window_id: WindowId,
    captured: crate::screenshot::CapturedScreenshot,
    filename: String,
}

const AUTO_SYNC_STARTUP_DELAY: std::time::Duration = std::time::Duration::from_secs(4);
const AUTO_SYNC_DEBOUNCE: std::time::Duration = std::time::Duration::from_secs(8);

enum PendingVaultAction {
    RevealPassword {
        source: WebViewSource,
        id: i64,
    },
    RevealDetachedPassword {
        window_id: WindowId,
        id: i64,
    },
    AutofillPassword {
        window_id: WindowId,
        origin: String,
        username: String,
    },
    ExportPasswordsCsv {
        source: WebViewSource,
        window_id: Option<WindowId>,
    },
    UpdatePassword {
        source: WebViewSource,
        window_id: Option<WindowId>,
        id: i64,
        origin: String,
        username: String,
        password: String,
    },
    CleanPasswordVault {
        source: WebViewSource,
        window_id: Option<WindowId>,
    },
    DisableOsAuth,
}

struct FtsIndexJob {
    url: String,
    domain: String,
    title: String,
    body: String,
}

fn spawn_fts_worker(db_path: Option<PathBuf>) -> Option<std::sync::mpsc::SyncSender<FtsIndexJob>> {
    let path = db_path?;
    let (tx, rx) = std::sync::mpsc::sync_channel::<FtsIndexJob>(64);
    let spawned = std::thread::Builder::new()
        .name("navito-fts-worker".to_string())
        .spawn(move || {
            let mut storage = match Storage::open_at(&path) {
                Ok(s) => s,
                Err(err) => {
                    eprintln!("[fts] Worker failed to open SQLite DB: {err}");
                    return;
                }
            };
            while let Ok(job) = rx.recv() {
                if let Err(err) =
                    storage.upsert_history_content(&job.url, &job.domain, &job.title, &job.body)
                {
                    eprintln!("[fts] Failed to index page content: {err}");
                }
            }
        });
    match spawned {
        Ok(_) => Some(tx),
        Err(err) => {
            eprintln!("[fts] Failed to spawn FTS5 worker thread: {err}");
            None
        }
    }
}

pub struct BrowserApp {
    window: Window,
    detached_windows: HashMap<WindowId, DetachedWindow>,
    popups: HashMap<isize, crate::popup::PopupWindow>,
    web_context: WebContext,
    chrome_ui: WebView,
    addons_panel: Option<WebView>,
    tile_overlay: WebView,
    panel_mode: PanelMode,
    is_fullscreen: bool,
    was_maximized_before_fullscreen: bool,
    is_always_on_top: bool,
    main_window_hidden: bool,
    dragging_for_dock: bool,
    incognito_seq: u64,
    tabs: TabManager,
    storage: Storage,
    settings: SettingsManager,
    search: SearchEngine,
    addons: AddonManager,
    shields: AdblockShields,
    security_exceptions: security::SecurityExceptions,
    mcp_token: String,
    mcp_server: McpServer,
    downloads: DownloadManager,
    permissions: PermissionManager,
    passwords: PasswordVault,
    custom_bg_path: Arc<RwLock<Option<PathBuf>>>,
    download_seq: Arc<AtomicU64>,
    active_downloads: Arc<Mutex<HashMap<String, DownloadId>>>,
    highlighted_drop_target: Option<WindowId>,
    dock_preview_target: Option<(WindowId, usize)>,
    tile_drag_target: Option<(WindowId, TabId, crate::ipc::DockZone)>,
    dock_tile_target: Option<(WindowId, TabId, crate::ipc::DockZone)>,
    pane_drag_target: Option<(WindowId, TabId, PaneDragDrop)>,
    main_split_dividers: Arc<Mutex<Vec<crate::tabs::SplitDivider>>>,
    main_split_handles: SplitHandlePool,
    last_reconciled: HashMap<WindowId, ReconcileSnapshot>,
    pending_omnibox_focus: HashMap<WindowId, TabId>,
    staged_update_path: Option<PathBuf>,
    last_update_status: HostEvent,
    pending_session_restore: Option<(Vec<String>, usize, Vec<usize>)>,
    shared_browser_args: Option<String>,
    downloads_anchor: Option<(f64, f64)>,
    downloads_panel_height: f64,
    last_panel_blur_close: Option<(PanelMode, std::time::Instant)>,
    last_dl_progress_emit: HashMap<String, (u64, std::time::Instant)>,
    job_guard: Option<crate::ProcessJobGuard>,
    resource_monitor: crate::resources::ResourceMonitor,
    resource_monitor_open: bool,
    ai_drawer_open: bool,
    last_shortcut_at: Option<(shortcuts::ShortcutAction, std::time::Instant)>,
    chrome_overlay_rects: Vec<OverlayRect>,
    reader_mode_tabs: HashSet<TabId>,
    reader_mode_tokens: HashMap<TabId, String>,
    armed_zapper_tab: Option<(WindowId, TabId)>,
    auto_hibernate_ticker_started: bool,
    peek: Option<PeekState>,
    pending_screenshot: Option<PendingScreenshot>,
    google_syncing: bool,
    google_last_error: Option<String>,
    sync_dirty: bool,
    sync_generation: u64,
    auto_sync_startup_scheduled: bool,
    profile_avatar_version: u64,
    pending_settings_section: Option<String>,
    vault_auth: auth::VaultAuthState,
    pending_vault_action: Option<(u64, PendingVaultAction)>,
    next_auth_request_id: u64,
    fts_tx: Option<std::sync::mpsc::SyncSender<FtsIndexJob>>,
    reconcile_gen: Arc<AtomicU64>,
    proxy: EventLoopProxy<AppEvent>,
    #[cfg(target_os = "linux")]
    fixed_container: gtk::Fixed,
}

impl BrowserApp {
    pub fn new(
        window: Window,
        proxy: EventLoopProxy<AppEvent>,
        job_guard: Option<crate::ProcessJobGuard>,
    ) -> wry::Result<Self> {
        let storage = Storage::open_default().unwrap_or_else(|_| {
            Storage::open_in_memory().expect("No se pudo inicializar SQLite en memoria")
        });
        let settings = SettingsManager::load(&storage);
        let initial_backdrop_mode = settings.get().backdrop_mode;
        let initial_chrome_transparent = initial_backdrop_mode != BackdropMode::Solid;
        BACKDROP_IS_TRANSPARENT.store(initial_chrome_transparent, Ordering::Relaxed);
        let initial_bg_path = {
            let raw = settings.get().newtab_bg_value.trim();
            if raw.is_empty() {
                None
            } else {
                Some(PathBuf::from(raw))
            }
        };
        let custom_bg_path = Arc::new(RwLock::new(initial_bg_path));

        #[cfg(target_os = "windows")]
        apply_window_background_forced(&window, initial_backdrop_mode);

        #[cfg(target_os = "linux")]
        let fixed_container = {
            let fixed = gtk::Fixed::new();
            if let Some(vbox) = window.default_vbox() {
                vbox.pack_start(&fixed, true, true, 0);
            }
            fixed.show_all();
            fixed
        };

        let main_window_id = window.id();
        let main_split_dividers = Arc::new(Mutex::new(Vec::new()));
        attach_exit_sizemove_subclass(&window, proxy.clone(), Arc::clone(&main_split_dividers));
        #[cfg(target_os = "windows")]
        {
            use tao::platform::windows::WindowExtWindows;
            win32_strip_sysmenu(window.hwnd());
        }

        let (client_size, client_scale) = win32_client_size_and_scale(&window);
        let (chrome_phys, _) = settings.window_rects_physical(client_size, client_scale);
        let chrome_bounds = chrome_phys.to_wry_rect();

        let mut web_context = WebContext::new(Some(ensure_profile_subdir("webview2_profile")));
        #[cfg(target_os = "windows")]
        let shared_browser_args = security::build_windows_browser_args(
            addons::windows_extension_browser_args(),
            settings.get().hardware_acceleration,
            settings.get().webrtc_ip_protection,
            settings.get().smartscreen_enabled,
        );
        #[cfg(not(target_os = "windows"))]
        let shared_browser_args: Option<String> = None;

        let chrome_proxy = proxy.clone();
        let chrome_ready_proxy = proxy.clone();
        let chrome_bg = Arc::clone(&custom_bg_path);
        #[allow(unused_mut)]
        let mut chrome_builder = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_bounds(chrome_bounds)
            .with_transparent(true)
            .with_devtools(cfg!(debug_assertions))
            .with_background_color(initial_tab_bg(true, initial_backdrop_mode))
            .with_initialization_script(shortcuts::SHORTCUTS_JS)
            .with_custom_protocol(APP_SCHEME.to_string(), move |_, request| {
                handle_app_protocol(request, &chrome_bg)
            })
            .with_ipc_handler(move |request| {
                let _ = chrome_proxy.send_event(AppEvent::Ipc {
                    source: WebViewSource::ChromeUi,
                    message: request.body().clone(),
                });
            })
            .with_on_page_load_handler(move |event, _| {
                if matches!(event, PageLoadEvent::Finished) {
                    let _ = chrome_ready_proxy.send_event(AppEvent::ChromeReady);
                }
            })
            .with_url(platform_load_url(APP_UI_URL));

        #[cfg(target_os = "windows")]
        if let Some(ref args) = shared_browser_args {
            chrome_builder = chrome_builder.with_additional_browser_args(args.clone());
        }

        let chrome_ui = build_child_webview(
            chrome_builder,
            &window,
            #[cfg(target_os = "linux")]
            &fixed_container,
        )?;
        apply_webview_surface_color(&chrome_ui, initial_chrome_transparent);
        shortcuts::attach_accelerator_handler(&chrome_ui, main_window_id, proxy.clone());

        let (_, initial_content_phys) = settings.window_rects_physical(client_size, client_scale);
        let overlay_bg = Arc::clone(&custom_bg_path);
        let overlay_ipc_proxy = proxy.clone();
        #[allow(unused_mut)]
        let mut overlay_builder = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_bounds(initial_content_phys.to_wry_rect())
            .with_visible(false)
            .with_transparent(true)
            .with_devtools(cfg!(debug_assertions))
            .with_background_color(TRANSPARENT_BG)
            .with_custom_protocol(APP_SCHEME.to_string(), move |_, request| {
                handle_app_protocol(request, &overlay_bg)
            })
            .with_ipc_handler(move |request| {
                let _ = overlay_ipc_proxy.send_event(AppEvent::Ipc {
                    source: WebViewSource::ChromeUi,
                    message: request.body().clone(),
                });
            })
            .with_url(platform_load_url(APP_TILE_OVERLAY_URL));

        #[cfg(target_os = "windows")]
        if let Some(ref args) = shared_browser_args {
            overlay_builder = overlay_builder.with_additional_browser_args(args.clone());
        }

        let tile_overlay = build_child_webview(
            overlay_builder,
            &window,
            #[cfg(target_os = "linux")]
            &fixed_container,
        )?;
        apply_webview_surface_color(&tile_overlay, true);
        win32_clear_webview_region(&tile_overlay);
        win32_set_webview_visible_no_activate(&tile_overlay, false);

        let addons = AddonManager::new();
        let shields = AdblockShields::new(&storage);
        shields.set_block_local_scan(settings.get().block_local_network_scan);
        let security_exceptions = security::SecurityExceptions::load(&storage);
        let mcp_token = mcp::load_or_create_token(&storage);
        let mcp_server = McpServer::new(mcp_token.clone(), settings.get().mcp_allow_interactions);
        let permissions = PermissionManager::new(&storage);
        let passwords = PasswordVault::new();
        let mut downloads = DownloadManager::new();
        downloads.load_from_storage(&storage);
        let initial_dl_seq = downloads.next_sequence_start();

        let mut tabs = TabManager::new();
        tabs.set_tile_gap(settings.get().tiling_gap_px as f64);
        tabs.set_dpi_scale(client_scale);

        let fts_tx = spawn_fts_worker(storage.db_path().map(std::path::Path::to_path_buf));

        let mut search = SearchEngine::default();
        search.set_engine(
            &settings.get().search_engine,
            &settings.get().custom_search_url,
        );

        let mut app = Self {
            window,
            detached_windows: HashMap::new(),
            popups: HashMap::new(),
            web_context,
            chrome_ui,
            addons_panel: None,
            tile_overlay,
            panel_mode: PanelMode::Closed,
            is_fullscreen: false,
            was_maximized_before_fullscreen: false,
            is_always_on_top: false,
            main_window_hidden: false,
            dragging_for_dock: false,
            incognito_seq: 1,
            tabs,
            storage,
            settings,
            search,
            addons,
            shields,
            security_exceptions,
            mcp_token,
            mcp_server,
            downloads,
            permissions,
            passwords,
            custom_bg_path,
            download_seq: Arc::new(AtomicU64::new(initial_dl_seq)),
            active_downloads: Arc::new(Mutex::new(HashMap::new())),
            highlighted_drop_target: None,
            dock_preview_target: None,
            tile_drag_target: None,
            dock_tile_target: None,
            pane_drag_target: None,
            main_split_dividers,
            main_split_handles: SplitHandlePool::new(),
            last_reconciled: HashMap::new(),
            pending_omnibox_focus: HashMap::new(),
            staged_update_path: None,
            last_update_status: HostEvent::UpdateStatus {
                state: "idle".to_string(),
                current_version: updater::CURRENT_VERSION.to_string(),
                latest_version: None,
                release_notes: None,
                error: None,
                downloaded_bytes: None,
                total_bytes: None,
                percent: None,
                log_path: None,
            },
            pending_session_restore: None,
            shared_browser_args,
            downloads_anchor: None,
            downloads_panel_height: 196.0,
            last_panel_blur_close: None,
            last_dl_progress_emit: HashMap::new(),
            job_guard,
            resource_monitor: crate::resources::ResourceMonitor::new(),
            resource_monitor_open: false,
            ai_drawer_open: false,
            last_shortcut_at: None,
            chrome_overlay_rects: Vec::new(),
            reader_mode_tabs: HashSet::new(),
            reader_mode_tokens: HashMap::new(),
            armed_zapper_tab: None,
            auto_hibernate_ticker_started: false,
            peek: None,
            pending_screenshot: None,
            google_syncing: false,
            google_last_error: None,
            sync_dirty: false,
            sync_generation: 0,
            auto_sync_startup_scheduled: false,
            profile_avatar_version: 1,
            pending_settings_section: None,
            vault_auth: auth::VaultAuthState::default(),
            pending_vault_action: None,
            next_auth_request_id: 1,
            fts_tx,
            reconcile_gen: Arc::new(AtomicU64::new(0)),
            proxy,
            #[cfg(target_os = "linux")]
            fixed_container,
        };

        let prev_clean_exit = app
            .storage
            .get_setting(SETTING_CLEAN_EXIT)
            .ok()
            .flatten()
            .map(|v| v != "false")
            .unwrap_or(true);
        let _ = app.storage.set_setting(SETTING_CLEAN_EXIT, "false");
        app.init_startup_session(prev_clean_exit)?;
        app.reconcile_window_geometry(main_window_id);
        app.sync_mcp_server();
        app.broadcast_tabs();
        app.schedule_suspend_for_hidden_tabs();
        std::thread::spawn(updater::cleanup_stale_update_artifacts);
        if adblock_engine::needs_list_refresh(&app.storage, adblock_engine::now_unix_secs()) {
            app.shields.spawn_list_update(app.proxy.clone());
        }
        if app.settings.get().auto_check_updates {
            updater::spawn_delayed_update_check(
                app.proxy.clone(),
                std::time::Duration::from_secs(5),
            );
        }
        Ok(app)
    }

    // --- Geometría y redimensionado ---

    fn close_all_popups(&mut self) {
        let all_hwnds: Vec<isize> = self.popups.keys().copied().collect();
        for hwnd in all_hwnds {
            self.popups.remove(&hwnd);
            crate::popup::close_popup_window(hwnd);
        }
    }

    fn close_popups_for_parent(&mut self, parent_hwnd: isize) {
        let child_hwnds: Vec<isize> = self
            .popups
            .values()
            .filter(|popup| popup.parent_hwnd == parent_hwnd)
            .map(|popup| popup.hwnd)
            .collect();
        for hwnd in child_hwnds {
            self.popups.remove(&hwnd);
            crate::popup::close_popup_window(hwnd);
        }
    }

    fn close_popups_for_detached_window(&mut self, window_id: WindowId) {
        #[cfg(target_os = "windows")]
        let detached_hwnd = {
            use tao::platform::windows::WindowExtWindows;
            self.detached_windows
                .get(&window_id)
                .map(|d| d.window.hwnd())
        };
        #[cfg(not(target_os = "windows"))]
        let detached_hwnd: Option<isize> = None;
        if let Some(hwnd) = detached_hwnd {
            self.close_popups_for_parent(hwnd);
        }
    }

    fn close_popups_for_main_window(&mut self) {
        #[cfg(target_os = "windows")]
        let main_hwnd = {
            use tao::platform::windows::WindowExtWindows;
            self.window.hwnd()
        };
        #[cfg(not(target_os = "windows"))]
        let main_hwnd: isize = 0;
        self.close_popups_for_parent(main_hwnd);
    }

    fn destroy_detached_window(&mut self, window_id: WindowId) {
        if self.highlighted_drop_target == Some(window_id) {
            self.highlighted_drop_target = None;
        }
        if self.dock_preview_target.map(|(id, _)| id) == Some(window_id) {
            self.dock_preview_target = None;
        }
        if self.tile_drag_target.map(|(id, _, _)| id) == Some(window_id) {
            self.tile_drag_target = None;
        }
        if self.dock_tile_target.map(|(id, _, _)| id) == Some(window_id) {
            self.dock_tile_target = None;
        }
        if self.pane_drag_target.map(|(id, _, _)| id) == Some(window_id) {
            self.pane_drag_target = None;
        }
        self.last_reconciled.remove(&window_id);
        self.pending_omnibox_focus.remove(&window_id);
        self.close_popups_for_detached_window(window_id);
        self.clear_pending_screenshot_for_window(window_id);
        if let Some(mut detached) = self.detached_windows.remove(&window_id) {
            detached.pending_incognito_reveal = None;
            detached.window.set_visible(false);
            #[cfg(target_os = "windows")]
            {
                use tao::platform::windows::WindowExtWindows;
                const SW_HIDE: i32 = 0;
                unsafe extern "system" {
                    fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
                }
                let hwnd = detached.window.hwnd();
                if hwnd != 0 {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
            let _ = detached.chrome_ui.set_visible(false);
            let _ = detached.tile_overlay.set_visible(false);
            detached.tabs.hide_and_clear_all();
            #[cfg(target_os = "windows")]
            {
                use tao::platform::windows::WindowExtWindows;
                unsafe extern "system" {
                    fn IsWindow(hwnd: isize) -> i32;
                    fn DestroyWindow(hwnd: isize) -> i32;
                }
                let hwnd = detached.window.hwnd();
                if hwnd != 0 && unsafe { IsWindow(hwnd) } != 0 {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
            drop(detached);
        }
    }

    fn bring_window_to_foreground(window: &Window) {
        if window.is_minimized() {
            return;
        }
        #[cfg(target_os = "windows")]
        {
            use tao::platform::windows::WindowExtWindows;
            unsafe extern "system" {
                fn SetForegroundWindow(hwnd: isize) -> i32;
            }
            let hwnd = window.hwnd();
            if hwnd != 0 {
                unsafe {
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        }
        window.set_focus();
    }

    pub fn handle_close_requested(&mut self, window_id: WindowId) -> bool {
        if window_id == self.window.id() {
            if self.detached_windows.is_empty() {
                self.save_last_closed_session_from_open_tabs();
                self.close_all_popups();
                return true;
            }
            self.close_popups_for_main_window();
            self.save_session();
            self.window.set_visible(false);
            self.main_window_hidden = true;
            return false;
        }
        self.destroy_detached_window(window_id);
        if self.main_window_hidden && self.detached_windows.is_empty() {
            self.close_all_popups();
            return true;
        }
        false
    }

    fn snapshot_for_window(
        &self,
        window: &Window,
        fullscreen: bool,
    ) -> (ReconcileSnapshot, PhysicalSize<u32>, f64) {
        let (size, dpi, scale) = win32_client_size_dpi_scale(window);
        let monitor = win32_monitor_handle(window);
        let (chrome, content) = self.settings.window_rects_physical(size, scale);
        let cfg = self.settings.get();
        let snap = ReconcileSnapshot {
            size: (size.width, size.height),
            dpi,
            dpi_bits: scale.to_bits(),
            monitor,
            chrome,
            content,
            layout_mode: cfg.layout_mode,
            bookmarks: cfg.show_bookmarks_bar,
            collapsed: cfg.sidebar_collapsed,
            vertical_tabs: cfg.vertical_tabs,
            vertical_tabs_collapsed: cfg.vertical_tabs_collapsed,
            fullscreen,
        };
        (snap, size, scale)
    }

    pub fn reconcile_window_geometry(&mut self, window_id: WindowId) {
        self.reconcile_window_geometry_with_log(window_id, false);
    }

    fn reconcile_window_geometry_with_log(&mut self, window_id: WindowId, force_dpi_log: bool) {
        if window_id == self.window.id() {
            let (mut snap, mut size, mut scale) =
                self.snapshot_for_window(&self.window, self.is_fullscreen);
            let prev_snap = self.last_reconciled.get(&window_id).copied();
            let monitor_changed = prev_snap
                .map(|prev| prev.monitor != snap.monitor)
                .unwrap_or(false);
            if monitor_changed && !self.is_fullscreen && clamp_window_width_to_monitor(&self.window)
            {
                (snap, size, scale) = self.snapshot_for_window(&self.window, self.is_fullscreen);
            }
            #[cfg(debug_assertions)]
            let should_log_dpi = force_dpi_log
                || monitor_changed
                || prev_snap.map(|prev| prev.dpi != snap.dpi).unwrap_or(false);
            let curr_backdrop = self.settings.get().backdrop_mode;
            let chrome_transparent = curr_backdrop != BackdropMode::Solid;
            #[cfg(target_os = "windows")]
            let backdrop_mode = if monitor_changed || force_dpi_log {
                use tao::platform::windows::WindowExtWindows;
                let hwnd = self.window.hwnd();
                let (label, _hr, _wca_ok, _bb_disabled) =
                    apply_window_backdrop(hwnd, curr_backdrop, false);
                label
            } else {
                backdrop_label(curr_backdrop)
            };
            #[cfg(not(target_os = "windows"))]
            let backdrop_mode = "non_windows";
            #[cfg(not(debug_assertions))]
            let _ = backdrop_mode;
            if self.is_fullscreen {
                win32_clear_webview_region(&self.chrome_ui);
                let _ = self.chrome_ui.set_visible(false);
                hide_tile_overlay(&self.tile_overlay);
                let full_rect = PhysRect {
                    x: 0,
                    y: 0,
                    width: size.width.max(1),
                    height: size.height.max(1),
                };
                self.tabs.resize_active(full_rect.to_wry_rect());
            } else {
                self.tabs.set_dpi_scale(scale);
                let ai_drawer_rect = if self.ai_drawer_open {
                    let (adjusted, drawer_rect) = compute_ai_drawer_rect(snap.content, scale);
                    snap.content = adjusted;
                    Some(drawer_rect)
                } else {
                    None
                };
                let has_overlay = self.resource_monitor_open
                    || ai_drawer_rect.is_some()
                    || self.peek.is_some()
                    || !self.chrome_overlay_rects.is_empty();
                if has_overlay {
                    let full_rect = PhysRect {
                        x: 0,
                        y: 0,
                        width: size.width.max(1),
                        height: size.height.max(1),
                    };
                    apply_webview_bounds_with_scale(&self.chrome_ui, full_rect, scale);
                    let mut base_rects = Vec::with_capacity(3);
                    let mut floating_rects = Vec::with_capacity(self.chrome_overlay_rects.len());
                    let mut peek_cutout = None;
                    if self.peek.is_some() {
                        let peek_layout = compute_peek_layout(snap.content, scale);
                        base_rects.push(snap.content);
                        peek_cutout = Some(peek_layout.webview);
                    }
                    if let Some(drawer_rect) = ai_drawer_rect {
                        base_rects.push(drawer_rect);
                    }
                    if self.resource_monitor_open {
                        let win_w = i64::from(size.width.max(1)).min(i64::from(i32::MAX));
                        let win_h = i64::from(size.height.max(1)).min(i64::from(i32::MAX));
                        let sidebar_w = (360.0 * scale.max(0.1)).round().clamp(0.0, win_w as f64) as i64;
                        let chrome_bottom = i64::from(snap.chrome.y)
                            .saturating_add(i64::from(snap.chrome.height))
                            .clamp(0, win_h);
                        let sidebar_top = if snap.chrome.width >= size.width {
                            chrome_bottom
                        } else {
                            0
                        };
                        let sidebar_h = (win_h - sidebar_top).max(0) as u32;
                        base_rects.push(PhysRect {
                            x: 0,
                            y: sidebar_top as i32,
                            width: sidebar_w as u32,
                            height: sidebar_h,
                        });
                    }
                    for rect in &self.chrome_overlay_rects {
                        if let Some(scaled) = scale_overlay_rect(*rect, scale, size) {
                            if peek_cutout.is_some()
                                && is_backdrop_covering_rect(scaled, snap.content)
                            {
                                continue;
                            }
                            floating_rects.push(scaled);
                        }
                    }
                    win32_set_chrome_overlay_region_with_cutout(
                        &self.chrome_ui,
                        snap.chrome,
                        size,
                        &base_rects,
                        peek_cutout,
                        &floating_rects,
                    );
                } else {
                    apply_webview_bounds_with_scale(&self.chrome_ui, snap.chrome, scale);
                    win32_clear_webview_region(&self.chrome_ui);
                }
                apply_webview_surface_color(&self.chrome_ui, chrome_transparent);
                self.tabs.resize_layout(
                    snap.content.x as f64,
                    snap.content.y as f64,
                    snap.content.width as f64,
                    snap.content.height as f64,
                );
                self.position_addons_panel_physical(size, scale);
            }
            let divs = if self.is_fullscreen {
                Vec::new()
            } else {
                self.tabs.compute_dividers(snap.content)
            };
            self.main_split_handles
                .sync(&self.window, &divs, &self.proxy);
            self.sync_tiled_panes_overlay(window_id);
            let mut peek_sync_event = None;
            if !self.is_fullscreen
                && let Some(peek) = self.peek.as_mut()
            {
                let layout = compute_peek_layout(snap.content, scale);
                apply_webview_bounds_with_scale(&peek.webview, layout.webview, scale);
                win32_bring_chrome_webview_to_top(&peek.webview);
                let backdrop_logical = phys_to_logical_overlay_rect(layout.backdrop, scale);
                let header_logical = phys_to_logical_overlay_rect(layout.header, scale);
                let pair = (backdrop_logical, header_logical);
                if peek.last_logical_rects != Some(pair) {
                    peek.last_logical_rects = Some(pair);
                    peek_sync_event = Some(HostEvent::PeekStateChanged {
                        open: true,
                        url: peek.url.clone(),
                        domain: peek.domain.clone(),
                        title: peek.title.clone(),
                        backdrop: Some(backdrop_logical),
                        header: Some(header_logical),
                    });
                }
            }
            win32_bring_chrome_webview_to_top(&self.chrome_ui);
            if let Some(event) = peek_sync_event {
                self.send_to_chrome(&event);
            }
            if let Ok(mut guard) = self.main_split_dividers.lock() {
                *guard = divs;
            }
            if monitor_changed {
                #[cfg(target_os = "windows")]
                {
                    use tao::platform::windows::WindowExtWindows;
                    win32_redraw_window(self.window.hwnd());
                }
            }
            #[cfg(debug_assertions)]
            if should_log_dpi {
                let active_wv = self.tabs.active_tab().and_then(|t| t.webview.as_ref());
                append_dpi_debug_log(
                    window_id,
                    snap.monitor,
                    snap.dpi,
                    scale,
                    backdrop_mode,
                    size,
                    snap.chrome,
                    snap.content,
                    &self.chrome_ui,
                    active_wv,
                );
            }
            self.last_reconciled.insert(window_id, snap);
            return;
        }
        let Some(detached) = self.detached_windows.get(&window_id) else {
            return;
        };
        let (mut snap, mut size, mut scale) = self.snapshot_for_window(&detached.window, false);
        let prev_snap = self.last_reconciled.get(&window_id).copied();
        let monitor_changed = prev_snap
            .map(|prev| prev.monitor != snap.monitor)
            .unwrap_or(false);
        if monitor_changed && clamp_window_width_to_monitor(&detached.window) {
            (snap, size, scale) = self.snapshot_for_window(&detached.window, false);
        }
        #[cfg(not(debug_assertions))]
        let _ = size;
        #[cfg(debug_assertions)]
        let should_log_dpi = force_dpi_log
            || monitor_changed
            || prev_snap.map(|prev| prev.dpi != snap.dpi).unwrap_or(false);
        let curr_backdrop = self.settings.get().backdrop_mode;
        let chrome_transparent = curr_backdrop != BackdropMode::Solid;
        #[cfg(target_os = "windows")]
        let backdrop_mode = if monitor_changed || force_dpi_log {
            use tao::platform::windows::WindowExtWindows;
            let hwnd = detached.window.hwnd();
            let (label, _hr, _wca_ok, _bb_disabled) =
                apply_window_backdrop(hwnd, curr_backdrop, false);
            label
        } else {
            backdrop_label(curr_backdrop)
        };
        #[cfg(not(target_os = "windows"))]
        let backdrop_mode = "non_windows";
        #[cfg(not(debug_assertions))]
        let _ = backdrop_mode;
        let ai_drawer_rect = if detached.ai_drawer_open {
            let (adjusted, drawer_rect) = compute_ai_drawer_rect(snap.content, scale);
            snap.content = adjusted;
            Some(drawer_rect)
        } else {
            None
        };
        if !detached.overlay_rects.is_empty() || ai_drawer_rect.is_some() {
            let full_rect = PhysRect {
                x: 0,
                y: 0,
                width: size.width.max(1),
                height: size.height.max(1),
            };
            apply_webview_bounds_with_scale(&detached.chrome_ui, full_rect, scale);
            let mut extra_rects = Vec::with_capacity(detached.overlay_rects.len() + 1);
            if let Some(drawer_rect) = ai_drawer_rect {
                extra_rects.push(drawer_rect);
            }
            for rect in &detached.overlay_rects {
                if let Some(scaled) = scale_overlay_rect(*rect, scale, size) {
                    extra_rects.push(scaled);
                }
            }
            win32_set_chrome_overlay_region(&detached.chrome_ui, snap.chrome, size, &extra_rects);
        } else {
            apply_webview_bounds_with_scale(&detached.chrome_ui, snap.chrome, scale);
            win32_clear_webview_region(&detached.chrome_ui);
        }
        apply_webview_surface_color(&detached.chrome_ui, chrome_transparent);
        detached.tabs.resize_layout(
            snap.content.x as f64,
            snap.content.y as f64,
            snap.content.width as f64,
            snap.content.height as f64,
        );
        if let Some((pending_id, _)) = detached.pending_incognito_reveal
            && let Some(new_wv) = detached
                .tabs
                .get(pending_id)
                .and_then(|t| t.webview.as_ref())
        {
            let _ = new_wv.set_visible(false);
        }
        let divs = detached.tabs.compute_dividers(snap.content);
        if let Ok(mut guard) = detached.split_dividers.lock() {
            *guard = divs.clone();
        }
        if monitor_changed {
            #[cfg(target_os = "windows")]
            {
                use tao::platform::windows::WindowExtWindows;
                win32_redraw_window(detached.window.hwnd());
            }
        }
        #[cfg(debug_assertions)]
        if should_log_dpi {
            let active_wv = detached.tabs.active_tab().and_then(|t| t.webview.as_ref());
            append_dpi_debug_log(
                window_id,
                snap.monitor,
                snap.dpi,
                scale,
                backdrop_mode,
                size,
                snap.chrome,
                snap.content,
                &detached.chrome_ui,
                active_wv,
            );
        }
        if let Some(detached_mut) = self.detached_windows.get_mut(&window_id) {
            detached_mut.tabs.set_dpi_scale(scale);
            detached_mut
                .split_handles
                .sync(&detached_mut.window, &divs, &self.proxy);
            win32_bring_chrome_webview_to_top(&detached_mut.chrome_ui);
        }
        self.sync_tiled_panes_overlay(window_id);
        self.last_reconciled.insert(window_id, snap);
    }

    fn run_and_log_display_audit(
        &self,
        window_id: WindowId,
        reason: &str,
    ) -> display_audit::DisplayAuditReport {
        let use_transparent = self.settings.get().backdrop_mode != BackdropMode::Solid;
        let report = if window_id == self.window.id() {
            let (snap, size, _scale) = self.snapshot_for_window(&self.window, self.is_fullscreen);
            let tile_rects = self.tabs.visible_tab_rects(snap.content);
            let mut targets = Vec::new();
            targets.push(AuditTarget {
                role: "chrome_ui".to_string(),
                url: APP_UI_URL.to_string(),
                webview: &self.chrome_ui,
                expected_rect: snap.chrome,
                expected_visible: !self.is_fullscreen,
                expected_transparent: use_transparent,
            });
            for tab in self.tabs.all_tabs() {
                if let Some(wv) = tab.webview.as_ref() {
                    let tile_rect = tile_rects
                        .iter()
                        .find(|(id, _)| *id == tab.id)
                        .map(|(_, r)| *r);
                    let is_vis = if self.is_fullscreen {
                        self.tabs.active_id() == Some(tab.id)
                    } else {
                        tile_rect.is_some()
                    };
                    let expected_rect = if self.is_fullscreen && is_vis {
                        PhysRect {
                            x: 0,
                            y: 0,
                            width: size.width.max(1),
                            height: size.height.max(1),
                        }
                    } else {
                        tile_rect.unwrap_or(snap.content)
                    };
                    targets.push(AuditTarget {
                        role: format!("tab:{}", tab.id),
                        url: tab.url.clone(),
                        webview: wv,
                        expected_rect,
                        expected_visible: is_vis,
                        expected_transparent: tab.is_transparent && use_transparent,
                    });
                }
            }
            display_audit::capture_window_audit(
                &self.window,
                "main",
                reason,
                snap.chrome,
                snap.content,
                &targets,
            )
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            let (snap, _, _) = self.snapshot_for_window(&detached.window, false);
            let tile_rects = detached.tabs.visible_tab_rects(snap.content);
            let mut targets = Vec::new();
            targets.push(AuditTarget {
                role: "chrome_ui".to_string(),
                url: APP_UI_URL.to_string(),
                webview: &detached.chrome_ui,
                expected_rect: snap.chrome,
                expected_visible: true,
                expected_transparent: use_transparent,
            });
            for tab in detached.tabs.all_tabs() {
                if let Some(wv) = tab.webview.as_ref() {
                    let tile_rect = tile_rects
                        .iter()
                        .find(|(id, _)| *id == tab.id)
                        .map(|(_, r)| *r);
                    let is_vis = tile_rect.is_some();
                    targets.push(AuditTarget {
                        role: format!("tab:{}", tab.id),
                        url: tab.url.clone(),
                        webview: wv,
                        expected_rect: tile_rect.unwrap_or(snap.content),
                        expected_visible: is_vis,
                        expected_transparent: tab.is_transparent && use_transparent,
                    });
                }
            }
            display_audit::capture_window_audit(
                &detached.window,
                "detached",
                reason,
                snap.chrome,
                snap.content,
                &targets,
            )
        } else {
            let (snap, _, _) = self.snapshot_for_window(&self.window, self.is_fullscreen);
            display_audit::capture_window_audit(
                &self.window,
                "unknown",
                reason,
                snap.chrome,
                snap.content,
                &[],
            )
        };
        #[cfg(debug_assertions)]
        display_audit::append_audit_log(&report);
        report
    }

    fn schedule_reconcile_cycle(&self, window_id: WindowId) {
        let cycle_id = self.reconcile_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let gen_ref = Arc::clone(&self.reconcile_gen);
        let proxy = self.proxy.clone();
        let _ = proxy.send_event(AppEvent::ReconcileLayout {
            window_id,
            attempt: 0,
            dpi_event: false,
        });
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            if gen_ref.load(Ordering::SeqCst) != cycle_id {
                return;
            }
            let _ = proxy.send_event(AppEvent::ReconcileLayout {
                window_id,
                attempt: 1,
                dpi_event: false,
            });
            std::thread::sleep(std::time::Duration::from_millis(120));
            if gen_ref.load(Ordering::SeqCst) != cycle_id {
                return;
            }
            let _ = proxy.send_event(AppEvent::ReconcileLayout {
                window_id,
                attempt: 2,
                dpi_event: false,
            });
        });
    }

    fn handle_reconcile_layout(&mut self, window_id: WindowId, attempt: u8, dpi_event: bool) {
        if attempt > 0 && !dpi_event {
            let current = if window_id == self.window.id() {
                Some(self.snapshot_for_window(&self.window, self.is_fullscreen).0)
            } else {
                self.detached_windows
                    .get(&window_id)
                    .map(|d| self.snapshot_for_window(&d.window, false).0)
            };
            if let (Some(curr), Some(prev)) = (current, self.last_reconciled.get(&window_id))
                && curr == *prev
            {
                #[cfg(debug_assertions)]
                if attempt == 2 {
                    let _ = self.run_and_log_display_audit(window_id, "reconcile_settled");
                }
                return;
            }
        }
        self.reconcile_window_geometry_with_log(window_id, dpi_event);
        #[cfg(debug_assertions)]
        if attempt == 2 {
            let _ = self.run_and_log_display_audit(window_id, "reconcile_final");
        }
        #[cfg(not(debug_assertions))]
        let _ = attempt;
    }

    pub fn handle_window_focused(&mut self, window_id: WindowId, focused: bool) {
        if !focused {
            return;
        }
        if self.dragging_for_dock
            || self.pane_drag_target.is_some()
            || self.detached_windows.values().any(|d| d.dragging_for_dock)
        {
            return;
        }
        if window_id == self.window.id() {
            if self.window.is_minimized() {
                return;
            }
            let omnibox_pending = self.pending_omnibox_focus.contains_key(&window_id);
            if omnibox_pending {
                let _ = focus_webview_safe(&self.chrome_ui);
                return;
            }
            if let Some(active) = self.tabs.active_tab()
                && active.url != APP_NEWTAB_URL
                && let Some(wv) = active.webview.as_ref()
            {
                let _ = focus_webview_safe(wv);
            }
            return;
        }
        if let Some(detached) = self.detached_windows.get(&window_id) {
            if detached.window.is_minimized() {
                return;
            }
            let omnibox_pending = self.pending_omnibox_focus.contains_key(&window_id);
            if omnibox_pending {
                let _ = focus_webview_safe(&detached.chrome_ui);
                return;
            }
            if let Some(active) = detached.tabs.active_tab()
                && active.url != APP_NEWTAB_URL
                && let Some(wv) = active.webview.as_ref()
            {
                let _ = focus_webview_safe(wv);
            }
        }
    }

    pub fn handle_resize(&mut self, window_id: WindowId, _size: PhysicalSize<u32>) {
        self.reconcile_window_geometry(window_id);
    }

    pub fn handle_scale_factor_changed(
        &mut self,
        window_id: WindowId,
        _new_inner_size: PhysicalSize<u32>,
    ) {
        self.reconcile_window_geometry_with_log(window_id, true);
        self.schedule_reconcile_cycle(window_id);
    }

    pub fn handle_moved(&mut self, window_id: WindowId) {
        let (monitor_now, is_dragging) = if window_id == self.window.id() {
            (win32_monitor_handle(&self.window), self.dragging_for_dock)
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            (
                win32_monitor_handle(&detached.window),
                detached.dragging_for_dock || detached.tabs.len() == 1,
            )
        } else {
            return;
        };
        let monitor_changed = self
            .last_reconciled
            .get(&window_id)
            .map(|s| s.monitor != monitor_now)
            .unwrap_or(true);
        if monitor_changed {
            self.reconcile_window_geometry(window_id);
            self.schedule_reconcile_cycle(window_id);
        }
        if is_dragging {
            #[cfg(target_os = "windows")]
            if let Some((cx, cy)) = win32_cursor_pos() {
                let bar_hit = self.compute_dock_hit(window_id, cx, cy);
                if bar_hit.is_some() {
                    self.set_dock_tile_preview(None);
                    self.set_dock_preview(bar_hit);
                } else if self.settings.get().enable_tiling {
                    self.set_dock_preview(None);
                    let tile_hit = self.compute_window_tile_hit(window_id, cx, cy);
                    self.set_dock_tile_preview(tile_hit);
                } else {
                    self.set_dock_preview(None);
                    self.set_dock_tile_preview(None);
                }
            }
        }
    }

    pub fn recalculate_bounds(&mut self, _size: PhysicalSize<u32>) {
        let id = self.window.id();
        self.reconcile_window_geometry(id);
    }

    pub fn mark_clean_exit(&self) {
        let _ = self.storage.set_setting(SETTING_CLEAN_EXIT, "true");
    }

    pub fn save_session(&self) {
        let (urls, active_index, layout_json) = self.tabs.session_snapshot();
        if !urls.is_empty() {
            let _ = self.storage.save_session(&urls, active_index, &layout_json);
            let pinned = self.tabs.pinned_indices();
            let _ = self.storage.save_pinned_indices(&pinned);
        }
    }

    fn save_last_closed_session_from_open_tabs(&self) {
        let (urls, _, _) = self.tabs.session_snapshot();
        let http_urls: Vec<String> = urls
            .into_iter()
            .filter(|u| {
                let lower = u.trim().to_ascii_lowercase();
                lower.starts_with("http://") || lower.starts_with("https://")
            })
            .collect();
        if !http_urls.is_empty()
            && let Err(err) = self.storage.save_last_closed_session(&http_urls)
        {
            eprintln!("[NavIto] Failed to save last closed session: {err}");
        }
    }

    fn init_startup_session(&mut self, prev_clean_exit: bool) -> wry::Result<()> {
        let should_auto_restore = self.settings.get().startup_mode == "restore";
        if should_auto_restore {
            let restored = self.storage.load_session().ok().flatten();
            if let Some((urls, active_index, _layout_json)) = restored
                && !urls.is_empty()
            {
                let pinned_indices = self.storage.load_pinned_indices().unwrap_or_default();
                let target_idx = active_index.min(urls.len() - 1);
                let mut created_ids = Vec::with_capacity(urls.len());
                let mut active_tab_id: Option<TabId> = None;
                for (idx, url) in urls.into_iter().enumerate() {
                    if idx == target_idx {
                        match self.create_tab(&url) {
                            Ok(id) => {
                                active_tab_id = Some(id);
                                created_ids.push(id);
                            }
                            Err(err) => {
                                eprintln!("[NavIto] Error creating initial active tab: {err}");
                            }
                        }
                    } else {
                        let id = self.tabs.allocate_id();
                        self.tabs.insert_lazy_background(id, &url);
                        created_ids.push(id);
                    }
                }
                if !created_ids.is_empty() {
                    for idx in pinned_indices {
                        if let Some(&tab_id) = created_ids.get(idx) {
                            self.tabs.set_pinned(tab_id, true);
                        }
                    }
                    let target_id =
                        active_tab_id.unwrap_or(created_ids[target_idx.min(created_ids.len() - 1)]);
                    self.ensure_tab_webview_loaded(target_id);
                    self.resume_and_cancel_suspend(target_id);
                    let bounds = self.current_content_rect();
                    let _ = self.tabs.switch_to(target_id, bounds);
                    if self
                        .tabs
                        .get(target_id)
                        .and_then(|t| t.webview.as_ref())
                        .is_some()
                    {
                        return Ok(());
                    }
                }
            }
        }
        let first_id = self.create_tab(APP_NEWTAB_URL)?;
        self.resume_and_cancel_suspend(first_id);
        let bounds = self.current_content_rect();
        let _ = self.tabs.switch_to(first_id, bounds);
        if prev_clean_exit {
            return Ok(());
        }
        let restored = self.storage.load_session().ok().flatten();
        let Some((urls, active_index, _layout_json)) = restored else {
            return Ok(());
        };
        if !urls.iter().any(|u| !is_newtab_url(u)) {
            return Ok(());
        }
        let pinned_indices = self.storage.load_pinned_indices().unwrap_or_default();
        self.pending_session_restore = Some((urls, active_index, pinned_indices));
        Ok(())
    }

    fn restore_pending_session(&mut self) {
        let Some((urls, active_index, pinned_indices)) = self.pending_session_restore.take() else {
            return;
        };
        let initial_newtab_id = {
            let tabs: Vec<_> = self.tabs.all_tabs().collect();
            if tabs.len() == 1 && is_newtab_url(&tabs[0].url) {
                Some(tabs[0].id)
            } else {
                None
            }
        };

        let target_idx = active_index.min(urls.len() - 1);
        let mut created_ids = Vec::with_capacity(urls.len());
        for (idx, url) in urls.into_iter().enumerate() {
            if idx == target_idx {
                if let Ok(id) = self.create_tab(&url) {
                    created_ids.push(id);
                }
            } else {
                let id = self.tabs.allocate_id();
                self.tabs.insert_lazy_background(id, &url);
                created_ids.push(id);
            }
        }
        if created_ids.is_empty() {
            return;
        }
        for idx in pinned_indices {
            if let Some(&tab_id) = created_ids.get(idx) {
                self.tabs.set_pinned(tab_id, true);
            }
        }
        if let Some(old_id) = initial_newtab_id {
            let _ = self.tabs.close_tab(old_id, self.current_content_area());
        }
        let target_id = created_ids[active_index.min(created_ids.len() - 1)];
        self.ensure_tab_webview_loaded(target_id);
        let bounds = self.current_content_rect();
        let _ = self.tabs.switch_to(target_id, bounds);
        self.reconcile_window_geometry(self.window.id());
        self.broadcast_tabs();
        if let Some(active) = self.tabs.active_tab() {
            self.send_to_chrome(&HostEvent::UrlChanged {
                tab_id: active.id,
                url: active.url.clone(),
                title: active.title.clone(),
                is_transparent: active.is_transparent,
            });
            self.emit_adblock_stats(active.id, &active.url);
        }
        self.save_session();
    }

    fn set_video_fullscreen(&mut self, fullscreen: bool) {
        if self.is_fullscreen == fullscreen {
            return;
        }
        self.is_fullscreen = fullscreen;
        if fullscreen {
            self.was_maximized_before_fullscreen = self.window.is_maximized();
            if self.resource_monitor_open {
                self.resource_monitor_open = false;
                self.send_ui_signal("CloseResourceMonitor");
            }
            win32_clear_webview_region(&self.chrome_ui);
            self.set_panel_mode(PanelMode::Closed);
            let _ = self.chrome_ui.set_visible(false);
            hide_tile_overlay(&self.tile_overlay);
            let active_id = self.tabs.active_id();
            for tab in self.tabs.all_tabs() {
                if Some(tab.id) != active_id
                    && let Some(wv) = tab.webview.as_ref()
                {
                    let _ = wv.set_visible(false);
                }
            }
            #[cfg(target_os = "windows")]
            {
                use tao::platform::windows::WindowExtWindows;
                let hwnd = self.window.hwnd();
                FULLSCREEN_HWND.store(hwnd, Ordering::Relaxed);
                win32_set_fullscreen_dwm(hwnd, true);
            }
            self.window
                .set_fullscreen(Some(Fullscreen::Borderless(self.window.current_monitor())));
            #[cfg(target_os = "windows")]
            {
                use tao::platform::windows::WindowExtWindows;
                const SWP_NOSIZE: u32 = 0x0001;
                const SWP_NOMOVE: u32 = 0x0002;
                const SWP_NOZORDER: u32 = 0x0004;
                const SWP_FRAMECHANGED: u32 = 0x0020;
                unsafe extern "system" {
                    fn SetWindowPos(
                        hwnd: isize,
                        hwnd_insert_after: isize,
                        x: i32,
                        y: i32,
                        cx: i32,
                        cy: i32,
                        u_flags: u32,
                    ) -> i32;
                }
                let hwnd = self.window.hwnd();
                if hwnd != 0 {
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            0,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                        );
                    }
                }
            }
            self.recalculate_bounds(self.window.inner_size());
            self.reconcile_window_geometry(self.window.id());
            if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                move_webview_focus_programmatic(wv);
            }
            let _ = self.proxy.send_event(AppEvent::ScheduleRecalculateBounds {
                window_id: self.window.id(),
            });
        } else {
            #[cfg(target_os = "windows")]
            {
                use tao::platform::windows::WindowExtWindows;
                let hwnd = self.window.hwnd();
                FULLSCREEN_HWND.store(0, Ordering::Relaxed);
                win32_set_fullscreen_dwm(hwnd, false);
            }
            self.window.set_fullscreen(None);
            if std::mem::take(&mut self.was_maximized_before_fullscreen) {
                self.window.set_maximized(true);
            }
            #[cfg(target_os = "windows")]
            {
                use tao::platform::windows::WindowExtWindows;
                const SWP_NOSIZE: u32 = 0x0001;
                const SWP_NOMOVE: u32 = 0x0002;
                const SWP_NOZORDER: u32 = 0x0004;
                const SWP_FRAMECHANGED: u32 = 0x0020;
                unsafe extern "system" {
                    fn SetWindowPos(
                        hwnd: isize,
                        hwnd_insert_after: isize,
                        x: i32,
                        y: i32,
                        cx: i32,
                        cy: i32,
                        u_flags: u32,
                    ) -> i32;
                }
                let hwnd = self.window.hwnd();
                if hwnd != 0 {
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            0,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                        );
                    }
                }
            }
            let _ = self.chrome_ui.set_visible(true);
            self.recalculate_bounds(self.window.inner_size());
            self.reconcile_window_geometry(self.window.id());
            self.sync_tiled_panes_overlay(self.window.id());
            if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                move_webview_focus_programmatic(wv);
            }
            let _ = self.proxy.send_event(AppEvent::ScheduleRecalculateBounds {
                window_id: self.window.id(),
            });
        }
    }

    fn ensure_addons_panel(&mut self) -> Option<&WebView> {
        if self.addons_panel.is_none() {
            let (client_size, client_scale) = win32_client_size_and_scale(&self.window);
            let panel_proxy = self.proxy.clone();
            let panel_bg = Arc::clone(&self.custom_bg_path);
            let main_window_id = self.window.id();
            #[allow(unused_mut)]
            let mut panel_builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
                .with_bounds(addons_hub_rect_physical(client_size, client_scale))
                .with_visible(false)
                .with_transparent(true)
                .with_background_color(TRANSPARENT_BG)
                .with_custom_protocol(APP_SCHEME.to_string(), move |_, request| {
                    handle_app_protocol(request, &panel_bg)
                })
                .with_ipc_handler(move |request| {
                    let _ = panel_proxy.send_event(AppEvent::Ipc {
                        source: WebViewSource::AddonsPanel,
                        message: request.body().clone(),
                    });
                })
                .with_url(platform_load_url(APP_ADDONS_URL));

            #[cfg(target_os = "windows")]
            if let Some(ref args) = self.shared_browser_args {
                panel_builder = panel_builder.with_additional_browser_args(args.clone());
            }

            let panel = build_child_webview(
                panel_builder,
                &self.window,
                #[cfg(target_os = "linux")]
                &self.fixed_container,
            )
            .ok()?;
            apply_webview_surface_color(&panel, true);
            shortcuts::attach_accelerator_handler(&panel, main_window_id, self.proxy.clone());
            send_event_to_webview(&panel, &build_settings_updated_event(self.settings.get()));
            self.addons_panel = Some(panel);
        }
        self.addons_panel.as_ref()
    }

    fn position_addons_panel_physical(&self, size: PhysicalSize<u32>, scale: f64) {
        let Some(panel) = self.addons_panel.as_ref() else {
            return;
        };
        let extra_phys = (self.settings.bookmarks_bar_extra() * scale).round() as i32;
        let bounds = match self.panel_mode {
            PanelMode::Hub => {
                shift_rect_y_physical(addons_hub_rect_physical(size, scale), extra_phys)
            }
            PanelMode::Prompt => {
                shift_rect_y_physical(addons_prompt_rect_physical(size, scale), extra_phys)
            }
            PanelMode::Shield => {
                shift_rect_y_physical(addons_shield_rect_physical(size, scale), extra_phys)
            }
            PanelMode::Downloads => downloads_panel_rect_physical(
                size,
                scale,
                self.downloads_anchor,
                self.downloads_panel_height,
                self.settings.get().layout_mode,
                self.settings.bookmarks_bar_extra(),
            ),
            PanelMode::Closed => return,
        };
        let pos = bounds.position.to_physical::<i32>(1.0);
        let sz = bounds.size.to_physical::<u32>(1.0);
        apply_webview_bounds_sync(
            panel,
            PhysRect {
                x: pos.x,
                y: pos.y,
                width: sz.width,
                height: sz.height,
            },
        );
        apply_webview_surface_color(panel, true);
        sync_webview_position(panel);
    }

    fn should_suppress_blur_reopen(&mut self, target: PanelMode) -> bool {
        if self.panel_mode == PanelMode::Closed
            && let Some((prev, at)) = self.last_panel_blur_close.take()
            && prev == target
            && at.elapsed() < std::time::Duration::from_millis(300)
        {
            return true;
        }
        self.last_panel_blur_close = None;
        false
    }

    fn set_panel_mode(&mut self, mode: PanelMode) {
        self.panel_mode = mode;
        match mode {
            PanelMode::Closed => {
                if let Some(panel) = self.addons_panel.as_ref() {
                    let _ = panel.set_visible(false);
                }
            }
            PanelMode::Hub | PanelMode::Prompt | PanelMode::Shield | PanelMode::Downloads => {
                if self.ensure_addons_panel().is_none() {
                    return;
                }
                let (size, scale) = win32_client_size_and_scale(&self.window);
                self.position_addons_panel_physical(size, scale);
                if let Some(panel) = self.addons_panel.as_ref() {
                    let _ = panel.set_visible(true);
                    win32_bring_chrome_webview_to_top(panel);
                    let _ = panel.focus();
                }
            }
        }
        let event = HostEvent::PanelMode {
            mode: mode.as_str().to_string(),
        };
        self.send_to_chrome(&event);
        self.send_to_panel(&event);
    }

    fn send_addons_list(&self) {
        let addons = self.storage.list_addons().unwrap_or_default();
        self.send_to_panel(&HostEvent::AddonsList {
            addons,
            adblock_enabled: self.shields.is_global_enabled(),
            is_windows: cfg!(target_os = "windows"),
        });
    }

    fn emit_adblock_stats(&self, tab_id: TabId, url: &str) {
        let domain = adblock_engine::extract_domain(url);
        let global_enabled = self.shields.is_global_enabled();
        let site_enabled = self.shields.is_site_enabled(&domain);
        let blocked_count = self.shields.blocked_count(tab_id);
        let event = HostEvent::AdblockStatsUpdated {
            tab_id,
            domain,
            global_enabled,
            site_enabled,
            blocked_count,
        };
        self.send_to_chrome(&event);
        self.send_to_panel(&event);
        self.emit_zapper_stats(tab_id, url);
    }

    fn emit_zapper_stats(&self, tab_id: TabId, url: &str) {
        let host = storage::normalize_site_domain(url);
        let count = if host.is_empty() || is_internal_url(url) {
            0
        } else {
            self.storage.list_zapped_elements(&host).len()
        };
        let event = HostEvent::ZapperStatsUpdated {
            tab_id,
            host,
            count,
        };
        self.send_to_chrome(&event);
        self.send_to_panel(&event);
    }

    fn apply_zapped_elements_live_all_tabs(&self, host: &str) {
        let target_host = storage::normalize_site_domain(host);
        if target_host.is_empty() {
            return;
        }
        let selectors = self.storage.list_zapped_elements(&target_host);
        let js = build_zapper_apply_script(&selectors);
        for tab in self.tabs.all_tabs() {
            if storage::normalize_site_domain(&tab.url) == target_host
                && let Some(wv) = tab.webview.as_ref()
            {
                let _ = wv.evaluate_script(&js);
            }
        }
        for detached in self.detached_windows.values() {
            for tab in detached.tabs.all_tabs() {
                if storage::normalize_site_domain(&tab.url) == target_host
                    && let Some(wv) = tab.webview.as_ref()
                {
                    let _ = wv.evaluate_script(&js);
                }
            }
        }
    }

    fn start_element_zapper_for_window(&mut self, window_id: WindowId) {
        self.set_panel_mode(PanelMode::Closed);
        if window_id == self.window.id() {
            let Some((tab_id, url)) = self.tabs.active_tab().map(|t| (t.id, t.url.clone())) else {
                return;
            };
            let lower = url.trim().to_ascii_lowercase();
            if is_internal_url(&url)
                || (!lower.starts_with("http://") && !lower.starts_with("https://"))
            {
                return;
            }
            self.armed_zapper_tab = Some((window_id, tab_id));
            if let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
                let _ = wv.evaluate_script(ELEMENT_ZAPPER_JS);
                let _ = wv.focus();
            }
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            let Some((tab_id, url)) = detached.tabs.active_tab().map(|t| (t.id, t.url.clone()))
            else {
                return;
            };
            let lower = url.trim().to_ascii_lowercase();
            if is_internal_url(&url)
                || (!lower.starts_with("http://") && !lower.starts_with("https://"))
            {
                return;
            }
            self.armed_zapper_tab = Some((window_id, tab_id));
            if let Some(wv) = detached.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
                let _ = wv.evaluate_script(ELEMENT_ZAPPER_JS);
                let _ = wv.focus();
            }
        }
    }

    fn adblock_status_event(&self) -> HostEvent {
        HostEvent::AdblockStatusUpdated {
            enabled: self.shields.is_global_enabled(),
            mode: self.shields.mode().as_str().to_string(),
            updated_at: adblock_engine::last_updated_at(&self.storage),
            rules_count: self.shields.rules_count(),
        }
    }

    fn emit_detached_adblock_stats(&self, window_id: WindowId, tab_id: TabId, url: &str) {
        let Some(detached) = self.detached_windows.get(&window_id) else {
            return;
        };
        let domain = adblock_engine::extract_domain(url);
        let global_enabled = self.shields.is_global_enabled();
        let site_enabled = self.shields.is_site_enabled(&domain);
        let blocked_count = self.shields.blocked_count(tab_id);
        let event = HostEvent::AdblockStatsUpdated {
            tab_id,
            domain,
            global_enabled,
            site_enabled,
            blocked_count,
        };
        send_event_to_webview(&detached.chrome_ui, &event);
    }

    fn sync_all_tabs_adblock_hooks(&self) {
        for tab in self.tabs.all_tabs() {
            if let Some(wv) = tab.webview.as_ref() {
                adblock_engine::sync_youtube_script(wv, tab.id, &self.shields);
            }
        }
        for detached in self.detached_windows.values() {
            for tab in detached.tabs.all_tabs() {
                if let Some(wv) = tab.webview.as_ref() {
                    adblock_engine::sync_youtube_script(wv, tab.id, &self.shields);
                }
            }
        }
    }

    fn broadcast_adblock_status(&self) {
        let status = self.adblock_status_event();
        self.send_to_chrome(&status);
        self.send_to_settings(&status);
        for detached in self.detached_windows.values() {
            send_event_to_webview(&detached.chrome_ui, &status);
        }
    }

    fn emit_domain_knowledge_state(&self, url: &str) {
        let domain = storage::normalize_site_domain(url);
        if domain.is_empty() || is_internal_url(url) {
            self.send_to_chrome(&HostEvent::DomainNoteUpdated {
                domain: String::new(),
                content: String::new(),
                has_note: false,
            });
            self.send_to_chrome(&HostEvent::SiteScriptletsUpdated {
                config: crate::ipc::SiteScriptlets::default(),
            });
            return;
        }
        let content = self.storage.get_domain_note(&domain).unwrap_or_default();
        let has_note = !content.trim().is_empty();
        self.send_to_chrome(&HostEvent::DomainNoteUpdated {
            domain: domain.clone(),
            content,
            has_note,
        });
        let config = self.storage.get_site_scriptlets(&domain);
        self.send_to_chrome(&HostEvent::SiteScriptletsUpdated { config });
    }

    fn apply_site_scriptlets_to_webview(&self, wv: &WebView, url: &str) {
        if is_internal_url(url) {
            return;
        }
        let lower = url.trim().to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            return;
        }
        let domain = storage::normalize_site_domain(url);
        if domain.is_empty() {
            return;
        }
        let cfg = self.storage.get_site_scriptlets(&domain);
        if scriptlets::has_any_enabled(&cfg) {
            let js = scriptlets::build_live_apply_script(&cfg);
            let _ = wv.evaluate_script(&js);
        }
        let zapped = self.storage.list_zapped_elements(&domain);
        if !zapped.is_empty() {
            let js = build_zapper_apply_script(&zapped);
            let _ = wv.evaluate_script(&js);
        }
    }

    fn apply_site_scriptlets_live_all_tabs(&self, config: &crate::ipc::SiteScriptlets) {
        let target_domain = storage::normalize_site_domain(&config.domain);
        if target_domain.is_empty() {
            return;
        }
        let js = scriptlets::build_live_apply_script(config);
        for tab in self.tabs.all_tabs() {
            if storage::normalize_site_domain(&tab.url) == target_domain
                && let Some(wv) = tab.webview.as_ref()
            {
                let _ = wv.evaluate_script(&js);
            }
        }
        for detached in self.detached_windows.values() {
            for tab in detached.tabs.all_tabs() {
                if storage::normalize_site_domain(&tab.url) == target_domain
                    && let Some(wv) = tab.webview.as_ref()
                {
                    let _ = wv.evaluate_script(&js);
                }
            }
        }
    }

    fn send_to_detached_source(
        &self,
        window_id: WindowId,
        source: WebViewSource,
        event: &HostEvent,
    ) {
        let Some(detached) = self.detached_windows.get(&window_id) else {
            return;
        };
        match source {
            WebViewSource::ChromeUi | WebViewSource::AddonsPanel => {
                send_event_to_webview(&detached.chrome_ui, event);
            }
            WebViewSource::Tab(tab_id) => {
                if let Some(wv) = detached.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
                    send_event_to_webview(wv, event);
                }
            }
        }
    }

    fn broadcast_notes_event(&self, event: &HostEvent) {
        self.send_to_chrome(event);
        for detached in self.detached_windows.values() {
            send_event_to_webview(&detached.chrome_ui, event);
        }
    }

    fn spawn_list_notes(&self, select_name: Option<String>) {
        let configured = self.settings.get().notes_dir.clone();
        let legacy = self.storage.list_all_domain_notes().unwrap_or_default();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || match crate::notes_fs::resolve_notes_dir(configured.as_deref()) {
            Ok(dir) => {
                if let Err(err) = crate::notes_fs::migrate_legacy_domain_notes(&dir, &legacy) {
                    eprintln!("[notes] Legacy migration warning: {err}");
                }
                let (items, error) = match crate::notes_fs::list_notes(&dir) {
                    Ok(list) => (list, None),
                    Err(err) => (Vec::new(), Some(err)),
                };
                let _ = proxy.send_event(AppEvent::NotesListReady {
                    dir: dir.to_string_lossy().to_string(),
                    items,
                    select_name,
                    error,
                });
            }
            Err(err) => {
                let _ = proxy.send_event(AppEvent::NotesListReady {
                    dir: String::new(),
                    items: Vec::new(),
                    select_name: None,
                    error: Some(err),
                });
            }
        });
    }

    fn spawn_read_note(&self, name: String) {
        let configured = self.settings.get().notes_dir.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = crate::notes_fs::resolve_notes_dir(configured.as_deref())
                .and_then(|dir| crate::notes_fs::read_note(&dir, &name));
            let (content, error) = match result {
                Ok(text) => (text, None),
                Err(err) => (String::new(), Some(err)),
            };
            let _ = proxy.send_event(AppEvent::NoteFileLoaded {
                name,
                content,
                error,
            });
        });
    }

    fn spawn_save_note(&self, name: String, content: String) {
        let configured = self.settings.get().notes_dir.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = crate::notes_fs::resolve_notes_dir(configured.as_deref())
                .and_then(|dir| crate::notes_fs::write_note_atomic(&dir, &name, &content));
            let (ok, error) = match result {
                Ok(_) => (true, None),
                Err(err) => (false, Some(err)),
            };
            let _ = proxy.send_event(AppEvent::NoteFileSaved {
                name,
                ok,
                error,
                refresh_list: false,
            });
        });
    }

    fn spawn_create_note(&self, requested_name: Option<String>) {
        let configured = self.settings.get().notes_dir.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            match crate::notes_fs::resolve_notes_dir(configured.as_deref())
                .and_then(|dir| crate::notes_fs::create_note(&dir, requested_name.as_deref()))
            {
                Ok(summary) => {
                    let _ = proxy.send_event(AppEvent::NoteFileSaved {
                        name: summary.name,
                        ok: true,
                        error: None,
                        refresh_list: true,
                    });
                }
                Err(err) => {
                    let _ = proxy.send_event(AppEvent::NoteFileSaved {
                        name: requested_name.unwrap_or_default(),
                        ok: false,
                        error: Some(err),
                        refresh_list: false,
                    });
                }
            }
        });
    }

    fn spawn_rename_note(&self, old_name: String, new_name: String) {
        let configured = self.settings.get().notes_dir.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            match crate::notes_fs::resolve_notes_dir(configured.as_deref())
                .and_then(|dir| crate::notes_fs::rename_note(&dir, &old_name, &new_name))
            {
                Ok(summary) => {
                    let _ = proxy.send_event(AppEvent::NoteFileSaved {
                        name: summary.name,
                        ok: true,
                        error: None,
                        refresh_list: true,
                    });
                }
                Err(err) => {
                    let _ = proxy.send_event(AppEvent::NoteFileSaved {
                        name: old_name,
                        ok: false,
                        error: Some(err),
                        refresh_list: false,
                    });
                }
            }
        });
    }

    fn spawn_delete_note(&self, name: String) {
        let configured = self.settings.get().notes_dir.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let err = crate::notes_fs::resolve_notes_dir(configured.as_deref())
                .and_then(|dir| crate::notes_fs::delete_note(&dir, &name))
                .err();
            let _ = proxy.send_event(AppEvent::NoteFileDeleted { name, error: err });
        });
    }

    fn spawn_pick_notes_dir(&self) {
        let initial = self
            .settings
            .get()
            .notes_dir
            .as_deref()
            .map(PathBuf::from)
            .or_else(crate::notes_fs::default_notes_dir);
        let pick_proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(dir) = initial
                && dir.is_dir()
            {
                dialog = dialog.set_directory(dir);
            }
            if let Some(path) = dialog.pick_folder() {
                let _ = pick_proxy.send_event(AppEvent::NotesDirPicked {
                    path: path.to_string_lossy().to_string(),
                });
            }
        });
    }

    fn spawn_open_notes_dir(&self) {
        let configured = self.settings.get().notes_dir.clone();
        let custom_fm = self.settings.get().file_manager_path.clone();
        std::thread::spawn(move || {
            match crate::notes_fs::resolve_notes_dir(configured.as_deref()).and_then(|dir| {
                crate::notes_fs::open_notes_folder(&dir, custom_fm.as_deref())
            }) {
                Ok(()) => {}
                Err(err) => eprintln!("[notes] Failed to open notes folder: {err}"),
            }
        });
    }

    fn handle_domain_note_save(&mut self, domain: &str, content: &str) {
        let normalized = storage::normalize_site_domain(domain);
        if !security::is_valid_domain_key(&normalized) {
            return;
        }
        if content.len() > storage::MAX_DOMAIN_NOTE_BYTES {
            eprintln!("[notes] Rejected note for {normalized}: exceeds size limit");
            return;
        }
        match self.storage.save_domain_note(&normalized, content) {
            Ok(has_note) => {
                let evt = HostEvent::DomainNoteUpdated {
                    domain: normalized.clone(),
                    content: if has_note {
                        content.to_string()
                    } else {
                        String::new()
                    },
                    has_note,
                };
                if let Some(active) = self.tabs.active_tab()
                    && storage::normalize_site_domain(&active.url) == normalized
                {
                    self.send_to_chrome(&evt);
                }
                for detached in self.detached_windows.values() {
                    if let Some(active) = detached.tabs.active_tab()
                        && storage::normalize_site_domain(&active.url) == normalized
                    {
                        send_event_to_webview(&detached.chrome_ui, &evt);
                    }
                }
            }
            Err(err) => {
                eprintln!("[notes] Failed to save domain note for {normalized}: {err}");
            }
        }
    }

    fn handle_site_scriptlets_save(
        &mut self,
        mut config: crate::ipc::SiteScriptlets,
    ) -> Option<HostEvent> {
        let normalized = storage::normalize_site_domain(&config.domain);
        if !security::is_valid_domain_key(&normalized) {
            return None;
        }
        if config.custom_css.len() > storage::MAX_SCRIPTLET_CSS_BYTES {
            eprintln!("[scriptlets] Rejected custom CSS for {normalized}: exceeds 16 KB limit");
            return None;
        }
        config.domain = normalized;
        config.custom_css = scriptlets::sanitize_custom_css(&config.custom_css);
        if let Err(err) = self.storage.save_site_scriptlets(&config) {
            eprintln!("[scriptlets] Failed to save scriptlets: {err}");
            return None;
        }
        self.apply_site_scriptlets_live_all_tabs(&config);
        let evt = HostEvent::SiteScriptletsUpdated {
            config: config.clone(),
        };
        if let Some(active) = self.tabs.active_tab()
            && storage::normalize_site_domain(&active.url) == config.domain
        {
            self.send_to_chrome(&evt);
        }
        for detached in self.detached_windows.values() {
            if let Some(active) = detached.tabs.active_tab()
                && storage::normalize_site_domain(&active.url) == config.domain
            {
                send_event_to_webview(&detached.chrome_ui, &evt);
            }
        }
        Some(evt)
    }

    fn emit_detached_domain_knowledge_state(&self, window_id: WindowId, url: &str) {
        let Some(detached) = self.detached_windows.get(&window_id) else {
            return;
        };
        let domain = storage::normalize_site_domain(url);
        if domain.is_empty() || is_internal_url(url) {
            send_event_to_webview(
                &detached.chrome_ui,
                &HostEvent::DomainNoteUpdated {
                    domain: String::new(),
                    content: String::new(),
                    has_note: false,
                },
            );
            send_event_to_webview(
                &detached.chrome_ui,
                &HostEvent::SiteScriptletsUpdated {
                    config: crate::ipc::SiteScriptlets::default(),
                },
            );
            return;
        }
        let content = self.storage.get_domain_note(&domain).unwrap_or_default();
        let has_note = !content.trim().is_empty();
        send_event_to_webview(
            &detached.chrome_ui,
            &HostEvent::DomainNoteUpdated {
                domain: domain.clone(),
                content,
                has_note,
            },
        );
        let config = self.storage.get_site_scriptlets(&domain);
        send_event_to_webview(
            &detached.chrome_ui,
            &HostEvent::SiteScriptletsUpdated { config },
        );
    }

    fn current_content_area(&self) -> (f64, f64, f64, f64) {
        let (size, scale) = win32_client_size_and_scale(&self.window);
        let (cx, cy, cw, ch) = self.settings.content_area_physical(size, scale);
        if self.ai_drawer_open && !self.is_fullscreen {
            let desired_w = (360.0 * scale.max(0.1)).round().max(0.0);
            let max_drawer_w = (cw - 320.0).max(0.0);
            let drawer_w = desired_w.min(max_drawer_w);
            (cx, cy, (cw - drawer_w).max(0.0), ch)
        } else {
            (cx, cy, cw, ch)
        }
    }

    fn current_content_rect(&self) -> Rect {
        let (cx, cy, cw, ch) = self.current_content_area();
        Rect {
            position: wry::dpi::PhysicalPosition::new(cx.round() as i32, cy.round() as i32).into(),
            size: wry::dpi::PhysicalSize::new(
                cw.max(0.0).round() as u32,
                ch.max(0.0).round() as u32,
            )
            .into(),
        }
    }

    // --- Gestión de pestañas ---

    fn build_tab(&mut self, target_url: &str) -> wry::Result<(Tab, Rect)> {
        let id = self.tabs.allocate_id();
        let canonical = canonical_url(target_url);
        let transparent = is_transparent_url(&canonical);
        let backdrop_mode = self.settings.get().backdrop_mode;
        let bounds = self.current_content_rect();

        let ipc_proxy = self.proxy.clone();
        let nav_proxy = self.proxy.clone();
        let load_proxy = self.proxy.clone();
        let title_proxy = self.proxy.clone();
        let new_win_proxy = self.proxy.clone();
        #[cfg(target_os = "windows")]
        let parent_hwnd = {
            use tao::platform::windows::WindowExtWindows;
            self.window.hwnd()
        };
        #[cfg(not(target_os = "windows"))]
        let parent_hwnd: isize = 0;
        let dl_start_proxy = self.proxy.clone();
        let dl_done_proxy = self.proxy.clone();
        let dl_seq = Arc::clone(&self.download_seq);
        let dl_map_start = Arc::clone(&self.active_downloads);
        let dl_map_done = Arc::clone(&self.active_downloads);
        let tab_bg = Arc::clone(&self.custom_bg_path);
        let shields = self.shields.clone();
        let exceptions = self.security_exceptions.clone();
        let https_only = self.settings.get().https_only_mode;
        let dl_progress_proxy = self.proxy.clone();

        #[allow(unused_mut)]
        let mut builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(bounds)
            .with_transparent(true)
            .with_devtools(true)
            .with_hotkeys_zoom(true)
            .with_background_color(initial_tab_bg(transparent, backdrop_mode))
            .with_initialization_script(OPAQUE_EXTERNAL_BG_JS)
            .with_initialization_script(shortcuts::SHORTCUTS_JS)
            .with_initialization_script(PEEK_LINK_CLICK_JS)
            .with_initialization_script(adblock_engine::YOUTUBE_ADBLOCK_JS)
            .with_custom_protocol(APP_SCHEME.to_string(), move |_, request| {
                handle_app_protocol(request, &tab_bg)
            })
            .with_ipc_handler(move |request| {
                let _ = ipc_proxy.send_event(AppEvent::Ipc {
                    source: WebViewSource::Tab(id),
                    message: request.body().clone(),
                });
            })
            .with_navigation_handler(move |url| {
                if !security::is_allowed_navigation_scheme(&url) {
                    return false;
                }
                if let Some(kind) = addons::detect_addon_url(&url) {
                    addons::spawn_addon_download(url, kind, nav_proxy.clone());
                    return false;
                }
                if let Some(upgraded) = security::upgrade_to_https_if_needed(&url, https_only) {
                    let host = adblock_engine::extract_domain(&url);
                    if exceptions.is_host_allowed(&host, crate::ipc::UnsafeExceptionKind::Http) {
                        return true;
                    }
                    spawn_https_probe(id, url, upgraded, host, nav_proxy.clone());
                    return false;
                }
                if !is_internal_url(&url) && shields.should_block(&url, &url, "document", "GET") {
                    let blocked = format!(
                        "{APP_BLOCKED_URL}?url={}",
                        security::encode_blocked_url_query(&url)
                    );
                    let _ = nav_proxy.send_event(AppEvent::RedirectToUrl {
                        tab_id: id,
                        url: blocked,
                    });
                    return false;
                }
                true
            })
            .with_new_window_req_handler(move |url, features| {
                if let Some(kind) = addons::detect_addon_url(&url) {
                    addons::spawn_addon_download(url, kind, new_win_proxy.clone());
                    return NewWindowResponse::Deny;
                }
                if crate::popup::classify_new_window(
                    features.size.is_some(),
                    features.position.is_some(),
                    None,
                    None,
                ) == crate::popup::NewWindowKind::Popup
                {
                    return crate::popup::create_oauth_popup_response(
                        &url,
                        &features,
                        parent_hwnd,
                        new_win_proxy.clone(),
                    );
                }
                let _ = new_win_proxy.send_event(AppEvent::OpenUrlInTab { url, focus: true });
                NewWindowResponse::Deny
            })
            .with_download_started_handler(move |url, dest| {
                let resolved = downloads::resolve_download_destination(&url, dest);
                *dest = resolved.clone();
                let dl_id = dl_seq.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut map) = dl_map_start.lock() {
                    map.insert(url.clone(), dl_id);
                }
                let _ = dl_start_proxy.send_event(AppEvent::DownloadStarted {
                    id: dl_id,
                    url,
                    path: resolved.to_string_lossy().to_string(),
                });
                true
            })
            .with_download_completed_handler(move |url, path, success| {
                let dl_id = dl_map_done.lock().ok().and_then(|mut map| map.remove(&url));
                if let Some(id_val) = dl_id {
                    let _ = dl_done_proxy.send_event(AppEvent::DownloadCompleted {
                        id: id_val,
                        path: path.map(|p| p.to_string_lossy().to_string()),
                        success,
                    });
                }
            })
            .with_on_page_load_handler(move |event, url| match event {
                PageLoadEvent::Started => {
                    let _ = load_proxy.send_event(AppEvent::TabUrlChanged {
                        tab_id: id,
                        url,
                        finished: false,
                    });
                }
                PageLoadEvent::Finished => {
                    let _ = load_proxy.send_event(AppEvent::TabUrlChanged {
                        tab_id: id,
                        url,
                        finished: true,
                    });
                }
            })
            .with_document_title_changed_handler(move |title| {
                let _ = title_proxy.send_event(AppEvent::TabTitleChanged { tab_id: id, title });
            })
            .with_url(platform_load_url(&canonical));

        #[cfg(target_os = "windows")]
        if let Some(ref args) = self.shared_browser_args {
            builder = builder.with_additional_browser_args(args.clone());
        }

        let webview = build_child_webview(
            builder,
            &self.window,
            #[cfg(target_os = "linux")]
            &self.fixed_container,
        )?;

        attach_download_progress_handler(&webview, dl_progress_proxy);
        attach_spa_navigation_handlers(&webview, id, None, self.proxy.clone());
        attach_favicon_handler(&webview, id, None, self.proxy.clone());
        adblock_engine::attach_resource_blocker(
            &webview,
            id,
            self.shields.clone(),
            self.proxy.clone(),
        );
        adblock_engine::sync_youtube_script(&webview, id, &self.shields);
        attach_certificate_handler(
            &webview,
            id,
            self.security_exceptions.clone(),
            self.proxy.clone(),
        );
        self.permissions
            .attach_handler(&webview, self.proxy.clone());
        attach_tab_media_and_fullscreen(&webview, id, self.proxy.clone());
        attach_tab_focus_handler(&webview, self.window.id(), id, self.proxy.clone());
        attach_zoom_factor_handler(&webview, self.window.id(), id, self.proxy.clone());
        shortcuts::attach_accelerator_handler(&webview, self.window.id(), self.proxy.clone());
        apply_tab_surface(&webview, transparent);

        let title = if canonical == APP_NEWTAB_URL {
            "New Tab".to_string()
        } else if canonical == APP_SETTINGS_URL {
            "Settings".to_string()
        } else if canonical == APP_DOWNLOADS_URL {
            "Downloads".to_string()
        } else {
            canonical.clone()
        };

        let tab = Tab {
            id,
            title,
            url: canonical,
            favicon: String::new(),
            is_transparent: transparent,
            is_playing_audio: false,
            is_muted: false,
            pinned: false,
            hibernated: false,
            last_active_at: std::time::Instant::now(),
            zoom_factor: 1.0,
            webview: Some(webview),
        };

        Ok((tab, bounds))
    }

    fn ensure_tab_webview_loaded(&mut self, tab_id: TabId) {
        let target_url = match self.tabs.get(tab_id) {
            Some(tab) if tab.webview.is_none() => tab.url.clone(),
            _ => return,
        };
        let bounds = self.current_content_rect();
        if let Ok((new_tab, _)) = self.build_tab(&target_url)
            && let Some(wv) = new_tab.webview
        {
            self.tabs.set_tab_webview(tab_id, wv, bounds);
        }
    }

    fn create_tab(&mut self, target_url: &str) -> wry::Result<TabId> {
        let (tab, bounds) = self.build_tab(target_url)?;
        let id = self.tabs.insert_and_activate(tab, bounds);
        self.recalculate_bounds(self.window.inner_size());
        self.broadcast_tile_layout();
        Ok(id)
    }

    fn split_active_tab(&mut self, direction: SplitDir, target_url: &str) -> wry::Result<TabId> {
        let (tab, _) = self.build_tab(target_url)?;
        let area = self.current_content_area();
        Ok(self.tabs.split_active(tab, direction, area))
    }

    fn navigate_active(&mut self, raw_input: &str) {
        let resolved = self.search.resolve_input(raw_input);
        let Some(active_id) = self.tabs.active_id() else {
            let _ = self.create_tab(&resolved);
            self.broadcast_tabs();
            return;
        };

        let transparent = is_transparent_url(&resolved);
        if let Some(tab) = self.tabs.get(active_id)
            && let Some(wv) = tab.webview.as_ref()
        {
            apply_tab_surface(wv, transparent);
            let _ = wv.load_url(&platform_load_url(&resolved));
        }

        if let Some((url, title, is_transparent)) = self.tabs.update_url(active_id, &resolved) {
            self.send_to_chrome(&HostEvent::UrlChanged {
                tab_id: active_id,
                url,
                title,
                is_transparent,
            });
            self.broadcast_tabs();
        }
    }

    // --- Despacho de eventos IPC y ciclo de vida ---

    pub fn handle_event(
        &mut self,
        event: AppEvent,
        target: &EventLoopWindowTarget<AppEvent>,
    ) -> FlowAction {
        match event {
            AppEvent::PopupCreated {
                hwnd,
                parent_hwnd,
                url,
                title,
            } => {
                self.popups.insert(
                    hwnd,
                    crate::popup::PopupWindow::new(hwnd, parent_hwnd, url, title),
                );
                FlowAction::Continue
            }
            AppEvent::PopupUpdated { hwnd, url, title } => {
                if let Some(popup) = self.popups.get_mut(&hwnd) {
                    popup.update(url, title);
                }
                FlowAction::Continue
            }
            AppEvent::PopupCloseRequested { hwnd } => {
                let parent_hwnd = self.popups.remove(&hwnd).map(|p| p.parent_hwnd);
                crate::popup::close_popup_window(hwnd);
                if let Some(parent) = parent_hwnd {
                    crate::popup::restore_parent_focus(parent);
                }
                FlowAction::Continue
            }
            AppEvent::PopupClosed { hwnd } => {
                if let Some(popup) = self.popups.remove(&hwnd) {
                    crate::popup::restore_parent_focus(popup.parent_hwnd);
                }
                FlowAction::Continue
            }
            AppEvent::PeekCloseRequested { window_id } => {
                if window_id == self.window.id() {
                    self.close_peek(true);
                }
                FlowAction::Continue
            }
            AppEvent::ScreenshotCaptured { window_id, result } => {
                if window_id != self.window.id() && !self.detached_windows.contains_key(&window_id)
                {
                    return FlowAction::Continue;
                }
                match result {
                    Ok(captured) => {
                        let filename = crate::screenshot::suggested_png_filename(&captured.domain);
                        let width = captured.width;
                        let height = captured.height;
                        let data_url =
                            format!("data:image/png;base64,{}", encode_base64(&captured.png_bytes));
                        self.pending_screenshot = Some(PendingScreenshot {
                            window_id,
                            captured,
                            filename: filename.clone(),
                        });
                        self.send_screenshot_event(
                            window_id,
                            &HostEvent::ScreenshotPreviewReady {
                                data_url,
                                width,
                                height,
                                filename,
                            },
                        );
                    }
                    Err(message) => {
                        eprintln!("[NavIto] Screenshot capture failed: {message}");
                        self.send_screenshot_event(
                            window_id,
                            &HostEvent::ScreenshotActionResult {
                                action: "capture".to_string(),
                                ok: false,
                                message,
                            },
                        );
                    }
                }
                FlowAction::Continue
            }
            AppEvent::ScreenshotSaved { window_id, result } => {
                if window_id != self.window.id() && !self.detached_windows.contains_key(&window_id)
                {
                    return FlowAction::Continue;
                }
                match result {
                    Ok(path) => {
                        self.send_screenshot_event(
                            window_id,
                            &HostEvent::ScreenshotActionResult {
                                action: "save".to_string(),
                                ok: true,
                                message: path,
                            },
                        );
                    }
                    Err(message) => {
                        eprintln!("[NavIto] Screenshot save failed: {message}");
                        self.send_screenshot_event(
                            window_id,
                            &HostEvent::ScreenshotActionResult {
                                action: "save".to_string(),
                                ok: false,
                                message,
                            },
                        );
                    }
                }
                FlowAction::Continue
            }
            AppEvent::ScreenshotSaveCancelled { window_id } => {
                if window_id == self.window.id() || self.detached_windows.contains_key(&window_id) {
                    return FlowAction::Continue;
                }
                FlowAction::Continue
            }
            AppEvent::GoogleAuthOpenUrl { url } => {
                if security::is_valid_https_url(&url) {
                    if self.main_window_hidden {
                        self.window.set_visible(true);
                        self.main_window_hidden = false;
                    }
                    self.window.set_focus();
                    let _ = self.create_tab(&url);
                    self.broadcast_tabs();
                    self.save_session();
                }
                FlowAction::Continue
            }
            AppEvent::GoogleAuthCompleted { result } => {
                self.google_syncing = false;
                match result {
                    Ok(success) => {
                        let p = success.profile;
                        if let Some(avatar_path) = p.avatar_path.as_deref() {
                            if let Err(err) = self.storage.update_profile_avatar(avatar_path) {
                                eprintln!("[profile] failed to persist Google avatar path: {err}");
                            }
                            self.profile_avatar_version =
                                self.profile_avatar_version.wrapping_add(1);
                        }
                        if let Err(err) = self.storage.update_google_profile_status(
                            true,
                            p.email.as_deref(),
                            p.name.as_deref(),
                            p.is_pro,
                            p.storage_used_bytes,
                            p.storage_limit_bytes,
                        ) {
                            eprintln!("[profile] failed to update Google profile status: {err}");
                        }
                        self.google_last_error = None;
                        self.emit_profile_state();
                        let msg = if p.is_pro {
                            "Google connected (Pro plan detected).".to_string()
                        } else {
                            "Google connected.".to_string()
                        };
                        self.emit_google_sync_result(true, msg, p.is_pro);
                    }
                    Err(err) => {
                        eprintln!("[profile] Google OAuth error: {err}");
                        self.google_last_error = Some(err.clone());
                        self.emit_profile_state();
                        self.emit_google_sync_result(false, err, false);
                    }
                }
                FlowAction::Continue
            }
            AppEvent::HistoryContentCaptured {
                url,
                domain,
                title,
                body,
            } => {
                if self.settings.get().index_page_content_fts
                    && storage::is_indexable_history_url(&url)
                {
                    if let Some(tx) = self.fts_tx.as_ref() {
                        if let Err(err) = tx.try_send(FtsIndexJob {
                            url,
                            domain,
                            title,
                            body,
                        }) {
                            eprintln!("[fts] Failed to enqueue page content job: {err}");
                        }
                    } else if let Err(err) = self
                        .storage
                        .upsert_history_content(&url, &domain, &title, &body)
                    {
                        eprintln!("[fts] Failed to index page content: {err}");
                    }
                }
                FlowAction::Continue
            }
            AppEvent::GoogleSyncCompleted { result, silent } => {
                self.google_syncing = false;
                match result {
                    Ok(outcome) => {
                        let p = outcome.profile;
                        if let Some(avatar_path) = p.avatar_path.as_deref() {
                            if let Err(err) = self.storage.update_profile_avatar(avatar_path) {
                                eprintln!("[profile] failed to persist synced avatar path: {err}");
                            }
                            self.profile_avatar_version =
                                self.profile_avatar_version.wrapping_add(1);
                        }
                        if let Err(err) = self.storage.update_google_profile_status(
                            true,
                            p.email.as_deref(),
                            p.name.as_deref(),
                            p.is_pro,
                            p.storage_used_bytes,
                            p.storage_limit_bytes,
                        ) {
                            eprintln!("[profile] failed to update synced Google status: {err}");
                        }
                        match self.storage.merge_sync_snapshot(&outcome.merged_snapshot) {
                            Ok(stats) => {
                                if let Err(err) =
                                    self.storage.set_profile_last_sync(outcome.synced_at)
                                {
                                    eprintln!("[profile] failed to update last_sync_at: {err}");
                                }
                                self.google_last_error = None;
                                self.emit_profile_state();
                                self.emit_bookmarks();
                                self.emit_workspace_snapshots();
                                if !silent {
                                    let msg = format!(
                                        "Synced (+{} bookmarks, +{} workspaces, +{} accounts).",
                                        stats.bookmarks_added,
                                        stats.snapshots_added,
                                        stats.accounts_added
                                    );
                                    self.emit_google_sync_result(true, msg, p.is_pro);
                                }
                            }
                            Err(err) => {
                                let msg = format!("Failed to merge remote sync snapshot: {err}");
                                if silent {
                                    eprintln!("[profile] Auto-sync failed (silent): {msg}");
                                } else {
                                    eprintln!("[profile] {msg}");
                                }
                                self.google_last_error = Some(msg.clone());
                                self.emit_profile_state();
                                if !silent {
                                    self.emit_google_sync_result(false, msg, p.is_pro);
                                }
                            }
                        }
                    }
                    Err(err) => {
                        if silent {
                            eprintln!("[profile] Auto-sync failed (silent): {err}");
                        } else {
                            eprintln!("[profile] Google sync error: {err}");
                        }
                        self.google_last_error = Some(err.clone());
                        self.emit_profile_state();
                        if !silent {
                            self.emit_google_sync_result(false, err, false);
                        }
                    }
                }
                if self.sync_dirty {
                    self.schedule_auto_sync(AUTO_SYNC_DEBOUNCE);
                }
                FlowAction::Continue
            }
            AppEvent::AutoSyncTick { generation } => {
                if generation != self.sync_generation || !self.sync_dirty {
                    return FlowAction::Continue;
                }
                if self.google_syncing {
                    return FlowAction::Continue;
                }
                if !self.is_google_auto_sync_eligible() {
                    self.sync_dirty = false;
                    return FlowAction::Continue;
                }
                match self.storage.export_sync_snapshot(self.settings.get()) {
                    Ok(snapshot) => {
                        self.sync_dirty = false;
                        self.google_syncing = true;
                        self.emit_profile_state();
                        crate::google_sync::spawn_sync_flow(snapshot, self.proxy.clone(), true);
                    }
                    Err(err) => {
                        self.sync_dirty = false;
                        let msg = format!("Failed to export local snapshot: {err}");
                        eprintln!("[profile] Auto-sync failed (silent): {msg}");
                        self.google_last_error = Some(msg);
                        self.emit_profile_state();
                    }
                }
                FlowAction::Continue
            }
            AppEvent::PasswordsCsvSaved {
                source,
                window_id,
                result,
            } => {
                let event = match result {
                    Ok((exported, unreadable_skipped)) => HostEvent::PasswordsExported {
                        exported,
                        unreadable_skipped,
                        cancelled: false,
                        error: None,
                    },
                    Err(error) => HostEvent::PasswordsExported {
                        exported: 0,
                        unreadable_skipped: 0,
                        cancelled: false,
                        error: Some(error),
                    },
                };
                self.send_to_vault_origin(source, window_id, &event);
                FlowAction::Continue
            }
            AppEvent::PasswordsCsvSaveCancelled { source, window_id } => {
                let event = HostEvent::PasswordsExported {
                    exported: 0,
                    unreadable_skipped: 0,
                    cancelled: true,
                    error: None,
                };
                self.send_to_vault_origin(source, window_id, &event);
                FlowAction::Continue
            }
            AppEvent::BookmarksHtmlSaved { result } => {
                let event = match result {
                    Ok(count) => HostEvent::BookmarksExported {
                        count,
                        cancelled: false,
                        error: None,
                    },
                    Err(error) => HostEvent::BookmarksExported {
                        count: 0,
                        cancelled: false,
                        error: Some(error),
                    },
                };
                self.send_to_settings(&event);
                FlowAction::Continue
            }
            AppEvent::BookmarksHtmlSaveCancelled => {
                self.send_to_settings(&HostEvent::BookmarksExported {
                    count: 0,
                    cancelled: true,
                    error: None,
                });
                FlowAction::Continue
            }
            AppEvent::LocalAvatarPicked { result } => {
                match result {
                    Ok(path) => {
                        if let Err(err) = self.storage.update_profile_avatar(&path) {
                            eprintln!("[profile] failed to save local avatar path: {err}");
                            self.emit_google_sync_result(
                                false,
                                "Failed to save local avatar.".to_string(),
                                false,
                            );
                        } else {
                            self.profile_avatar_version =
                                self.profile_avatar_version.wrapping_add(1);
                            self.emit_profile_state();
                        }
                    }
                    Err(err) => {
                        if err != "cancelled" {
                            eprintln!("[profile] local avatar error: {err}");
                            self.emit_google_sync_result(false, err, false);
                        }
                    }
                }
                FlowAction::Continue
            }
            AppEvent::OsAuthResult {
                request_id,
                outcome,
            } => {
                let pending = match self.pending_vault_action.as_ref() {
                    Some((id, _)) if *id == request_id => {
                        self.pending_vault_action.take().map(|(_, action)| action)
                    }
                    _ => None,
                };
                match outcome {
                    auth::OsAuthOutcome::Verified => {
                        self.vault_auth.mark_unlocked();
                        self.emit_vault_auth_state();
                        if let Some(action) = pending {
                            self.execute_vault_action(action);
                        }
                    }
                    auth::OsAuthOutcome::Cancelled
                    | auth::OsAuthOutcome::Unavailable
                    | auth::OsAuthOutcome::Failed => {
                        self.emit_vault_auth_cancelled();
                    }
                }
                FlowAction::Continue
            }
            AppEvent::Ipc { source, message } => self.handle_ipc(source, &message, target),
            AppEvent::DetachedIpc {
                window_id,
                source,
                message,
            } => self.handle_detached_ipc(window_id, source, &message, target),
            AppEvent::DetachedReady { window_id } => {
                let settings_event = build_settings_updated_event(self.settings.get());
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    send_event_to_webview(&detached.chrome_ui, &settings_event);
                    send_event_to_webview(&detached.tile_overlay, &settings_event);
                    send_event_to_webview(&detached.chrome_ui, &self.last_update_status);
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &HostEvent::WindowModeChanged {
                            is_incognito: detached.is_incognito,
                            always_on_top: detached.is_always_on_top,
                        },
                    );
                    self.broadcast_detached_tabs(window_id);
                    if let Some(detached) = self.detached_windows.get(&window_id) {
                        send_event_to_webview(&detached.chrome_ui, &self.build_profile_state_event());
                    }
                    if let Some(active) = detached.tabs.active_tab() {
                        let active_id = active.id;
                        let active_url = active.url.clone();
                        send_event_to_webview(
                            &detached.chrome_ui,
                            &HostEvent::UrlChanged {
                                tab_id: active.id,
                                url: active.url.clone(),
                                title: active.title.clone(),
                                is_transparent: active.is_transparent,
                            },
                        );
                        self.emit_detached_adblock_stats(window_id, active_id, &active_url);
                    }
                }
                FlowAction::Continue
            }
            AppEvent::DetachedUrlChanged {
                window_id,
                tab_id,
                url,
                finished,
            } => {
                let mut transparency_changed = false;
                let mut scriptlet_to_apply: Option<(WindowId, TabId, String)> = None;
                let mut capture_target: Option<(String, String, String)> = None;
                let mut emit_knowledge_url: Option<String> = None;
                if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    let prev_transparent = detached.tabs.get(tab_id).map(|t| t.is_transparent);
                    if let Some((normalized, title, is_transparent)) =
                        detached.tabs.update_url(tab_id, &url)
                    {
                        transparency_changed = prev_transparent != Some(is_transparent);
                        if let Some(wv) = detached.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            apply_tab_surface(wv, is_transparent);
                        }
                        if !is_internal_url(&normalized) {
                            if !finished {
                                cancel_pending_fts_capture_for_tab(tab_id);
                            }
                            scriptlet_to_apply = Some((window_id, tab_id, normalized.clone()));
                        }
                        if finished && !is_internal_url(&normalized) && !detached.is_incognito {
                            let _ = self.storage.record_visit(&normalized, &title);
                            if storage::is_indexable_history_url(&normalized) {
                                capture_target = Some((
                                    normalized.clone(),
                                    storage::normalize_site_domain(&normalized),
                                    title.clone(),
                                ));
                            }
                        }
                        if finished
                            && is_unsafe_warning_url(&normalized)
                            && let Some(wv) =
                                detached.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            send_event_to_webview(
                                wv,
                                &build_settings_updated_event(self.settings.get()),
                            );
                        }
                        if detached.tabs.active_id() == Some(tab_id) {
                            emit_knowledge_url = Some(normalized.clone());
                            send_event_to_webview(
                                &detached.chrome_ui,
                                &HostEvent::UrlChanged {
                                    tab_id,
                                    url: normalized.clone(),
                                    title,
                                    is_transparent,
                                },
                            );
                        }
                        send_event_to_webview(
                            &detached.chrome_ui,
                            &HostEvent::TabLoadingChanged {
                                tab_id,
                                is_loading: !finished,
                            },
                        );
                        if finished
                            && let Some(tab) = detached.tabs.get(tab_id)
                            && tab.favicon.is_empty()
                            && let Some(origin) = crate::mcp::extract_origin(&normalized)
                        {
                            let fallback = format!("{origin}/favicon.ico");
                            if let Some(clean) = detached.tabs.update_favicon(tab_id, &fallback) {
                                send_event_to_webview(
                                    &detached.chrome_ui,
                                    &HostEvent::TabFaviconUpdated {
                                        tab_id,
                                        favicon: clean,
                                    },
                                );
                            }
                        }
                        if finished && self.pending_omnibox_focus.get(&window_id) == Some(&tab_id) {
                            self.pending_omnibox_focus.remove(&window_id);
                            if normalized == APP_NEWTAB_URL
                                && detached.tabs.active_id() == Some(tab_id)
                            {
                                let _ = detached.chrome_ui.focus();
                                let _ = detached.chrome_ui.evaluate_script(
                                    "window.__rustyNavReceive && window.__rustyNavReceive({type:\"FocusOmnibox\"});",
                                );
                            }
                        } else if normalized != APP_NEWTAB_URL
                            && self.pending_omnibox_focus.get(&window_id) == Some(&tab_id)
                        {
                            self.pending_omnibox_focus.remove(&window_id);
                        }
                        self.broadcast_detached_tabs(window_id);
                    }
                }
                if finished {
                    self.reveal_incognito_tab(window_id, tab_id);
                }
                if let Some((wid, tid, norm_url)) = scriptlet_to_apply
                    && let Some(wv) = self
                        .detached_windows
                        .get(&wid)
                        .and_then(|d| d.tabs.get(tid))
                        .and_then(|t| t.webview.as_ref())
                {
                    self.apply_site_scriptlets_to_webview(wv, &norm_url);
                }
                if let Some((cap_url, cap_domain, cap_title)) = capture_target
                    && self.settings.get().index_page_content_fts
                    && let Some(wv) = self
                        .detached_windows
                        .get(&window_id)
                        .and_then(|d| d.tabs.get(tab_id))
                        .and_then(|t| t.webview.as_ref())
                {
                    capture_history_content_webview(
                        wv,
                        tab_id,
                        cap_url,
                        cap_domain,
                        cap_title,
                        self.proxy.clone(),
                    );
                }
                if let Some(url_for_state) = emit_knowledge_url {
                    self.emit_detached_domain_knowledge_state(window_id, &url_for_state);
                    self.emit_detached_adblock_stats(window_id, tab_id, &url_for_state);
                }
                if transparency_changed {
                    self.reconcile_window_geometry(window_id);
                }
                FlowAction::Continue
            }
            AppEvent::DetachedTitleChanged {
                window_id,
                tab_id,
                title,
            } => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && detached.tabs.update_title(tab_id, &title).is_some()
                {
                    self.broadcast_detached_tabs(window_id);
                }
                FlowAction::Continue
            }
            AppEvent::DetachedTabUrlUpdated {
                window_id,
                tab_id,
                url,
                can_go_back,
                can_go_forward,
            } => {
                let mut transparency_changed = false;
                if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    let prev_transparent = detached.tabs.get(tab_id).map(|t| t.is_transparent);
                    if let Some((normalized, _, is_transparent)) =
                        detached.tabs.update_url(tab_id, &url)
                    {
                        transparency_changed = prev_transparent != Some(is_transparent);
                        if detached.tabs.active_id() == Some(tab_id) {
                            send_event_to_webview(
                                &detached.chrome_ui,
                                &HostEvent::TabUrlUpdated {
                                    tab_id,
                                    url: normalized,
                                    can_go_back,
                                    can_go_forward,
                                },
                            );
                        }
                        self.broadcast_detached_tabs(window_id);
                    }
                }
                if transparency_changed {
                    self.reconcile_window_geometry(window_id);
                }
                FlowAction::Continue
            }
            AppEvent::DetachedTabFaviconUpdated {
                window_id,
                tab_id,
                favicon,
            } => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && let Some(clean_favicon) = detached.tabs.update_favicon(tab_id, &favicon)
                {
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &HostEvent::TabFaviconUpdated {
                            tab_id,
                            favicon: clean_favicon,
                        },
                    );
                }
                FlowAction::Continue
            }
            AppEvent::DetachedOpenUrlInTab {
                window_id,
                url,
                focus,
            } => {
                let prev_id = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_id());
                if self.create_detached_tab(window_id, &url).is_some() {
                    if !focus
                        && let Some(previous) = prev_id
                        && let Some(detached) = self.detached_windows.get_mut(&window_id)
                    {
                        let (size, scale) = win32_client_size_and_scale(&detached.window);
                        let bounds = self
                            .settings
                            .window_rects_physical(size, scale)
                            .1
                            .to_wry_rect();
                        let _ = detached.tabs.switch_to(previous, bounds);
                    }
                    self.broadcast_detached_tabs(window_id);
                }
                FlowAction::Continue
            }
            AppEvent::ScheduleRecalculateBounds { window_id } => {
                self.reconcile_window_geometry(window_id);
                FlowAction::Continue
            }
            AppEvent::ReconcileLayout {
                window_id,
                attempt,
                dpi_event,
            } => {
                self.handle_reconcile_layout(window_id, attempt, dpi_event);
                FlowAction::Continue
            }
            AppEvent::ExternalOpen { url } => {
                self.open_external_url(url);
                FlowAction::Continue
            }
            AppEvent::ChromeReady => {
                let settings_event = build_settings_updated_event(self.settings.get());
                self.broadcast_tabs();
                self.send_to_chrome(&settings_event);
                send_event_to_webview(&self.tile_overlay, &settings_event);
                self.send_to_chrome(&HostEvent::WindowModeChanged {
                    is_incognito: false,
                    always_on_top: self.is_always_on_top,
                });
                self.send_to_chrome(&HostEvent::AdblockStateChanged {
                    enabled: self.shields.is_global_enabled(),
                });
                self.emit_bookmarks();
                self.send_to_chrome(&self.last_update_status);
                if let Some(peek) = self.peek.as_ref() {
                    let (backdrop, header) = peek
                        .last_logical_rects
                        .map(|(b, h)| (Some(b), Some(h)))
                        .unwrap_or((None, None));
                    self.send_to_chrome(&HostEvent::PeekStateChanged {
                        open: true,
                        url: peek.url.clone(),
                        domain: peek.domain.clone(),
                        title: peek.title.clone(),
                        backdrop,
                        header,
                    });
                }
                if let Some(active) = self.tabs.active_tab() {
                    self.send_to_chrome(&HostEvent::UrlChanged {
                        tab_id: active.id,
                        url: active.url.clone(),
                        title: active.title.clone(),
                        is_transparent: active.is_transparent,
                    });
                    self.emit_adblock_stats(active.id, &active.url);
                }
                if let Some((ref urls, _, _)) = self.pending_session_restore {
                    self.send_to_chrome(&HostEvent::SessionRestoreAvailable {
                        tab_count: urls.len(),
                    });
                }
                if !self.auto_sync_startup_scheduled {
                    self.auto_sync_startup_scheduled = true;
                    if self.is_google_auto_sync_eligible() {
                        self.sync_dirty = true;
                        self.schedule_auto_sync(AUTO_SYNC_STARTUP_DELAY);
                    }
                }
                FlowAction::Continue
            }
            AppEvent::TabUrlChanged {
                tab_id,
                url,
                finished,
            } => {
                let prev_transparent = self.tabs.get(tab_id).map(|t| t.is_transparent);
                if let Some((normalized, title, is_transparent)) =
                    self.tabs.update_url(tab_id, &url)
                {
                    if prev_transparent != Some(is_transparent) {
                        self.reconcile_window_geometry(self.window.id());
                    }
                    if let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
                        apply_tab_surface(wv, is_transparent);
                    }
                    if !finished && self.reader_mode_tabs.remove(&tab_id) {
                        self.reader_mode_tokens.remove(&tab_id);
                        self.send_to_chrome(&HostEvent::ReaderModeChanged {
                            tab_id,
                            active: false,
                        });
                    }
                    if !finished && !is_internal_url(&normalized) {
                        if self.mcp_server.revoke_panel_on_navigation(tab_id, &normalized) {
                            self.emit_mcp_panel_auth(self.tabs.active_id());
                        }
                        cancel_pending_fts_capture_for_tab(tab_id);
                        self.shields.reset_tab_count(tab_id);
                        if adblock_engine::is_drm_streaming_url(&normalized)
                            && self.tile_drag_target.is_none()
                        {
                            self.hide_tile_overlay_for_window(self.window.id());
                        }
                        if self.shields.should_inject_youtube_adblock(&normalized)
                            && let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            let _ = wv.evaluate_script(adblock_engine::YOUTUBE_ADBLOCK_JS);
                        }
                        if let Some(cosmetic_script) =
                            self.shields.build_cosmetic_script(&normalized)
                            && let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            let _ = wv.evaluate_script(&cosmetic_script);
                        }
                        if let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
                            self.apply_site_scriptlets_to_webview(wv, &normalized);
                        }
                    }
                    if finished && !is_internal_url(&normalized) {
                        let _ = self.storage.record_visit(&normalized, &title);
                        let domain = adblock_engine::extract_domain(&normalized);
                        if let Ok(Some(saved_zoom)) = self.storage.get_domain_zoom(&domain) {
                            let clamped = shortcuts::clamp_zoom_factor(saved_zoom);
                            self.tabs.set_zoom(tab_id, clamped);
                            if let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                            {
                                let _ = wv.zoom(clamped);
                            }
                        }
                        if let Some(cosmetic_script) =
                            self.shields.build_cosmetic_script(&normalized)
                            && let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            let _ = wv.evaluate_script(&cosmetic_script);
                        }
                        if let Some(script) = self
                            .addons
                            .build_injection_script(&normalized, &self.storage)
                            && let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            let _ = wv.evaluate_script(&script);
                        }
                        if let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script(passwords::LOGIN_DETECTOR_SCRIPT);
                            self.apply_site_scriptlets_to_webview(wv, &normalized);
                            if self.settings.get().index_page_content_fts
                                && storage::is_indexable_history_url(&normalized)
                            {
                                capture_history_content_webview(
                                    wv,
                                    tab_id,
                                    normalized.clone(),
                                    storage::normalize_site_domain(&normalized),
                                    title.clone(),
                                    self.proxy.clone(),
                                );
                            }
                        }
                        if is_settings_url(&normalized)
                            && let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            send_event_to_webview(wv, &self.last_update_status);
                        }
                        if is_downloads_url(&normalized)
                            && let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            send_event_to_webview(
                                wv,
                                &build_settings_updated_event(self.settings.get()),
                            );
                            send_event_to_webview(
                                wv,
                                &HostEvent::DownloadsList {
                                    items: self.downloads.all_sorted(),
                                },
                            );
                        }
                        if is_unsafe_warning_url(&normalized)
                            && let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref())
                        {
                            send_event_to_webview(
                                wv,
                                &build_settings_updated_event(self.settings.get()),
                            );
                        }
                        self.save_session();
                    }
                    self.send_to_chrome(&HostEvent::TabLoadingChanged {
                        tab_id,
                        is_loading: !finished,
                    });
                    if finished
                        && let Some(tab) = self.tabs.get(tab_id)
                        && tab.favicon.is_empty()
                        && let Some(origin) = crate::mcp::extract_origin(&normalized)
                    {
                        let fallback = format!("{origin}/favicon.ico");
                        if let Some(clean) = self.tabs.update_favicon(tab_id, &fallback) {
                            self.send_to_chrome(&HostEvent::TabFaviconUpdated {
                                tab_id,
                                favicon: clean,
                            });
                        }
                    }
                    if self.tabs.active_id() == Some(tab_id) {
                        self.send_to_chrome(&HostEvent::UrlChanged {
                            tab_id,
                            url: normalized.clone(),
                            title,
                            is_transparent,
                        });
                        self.send_to_chrome(&HostEvent::ReaderModeChanged {
                            tab_id,
                            active: self.reader_mode_tabs.contains(&tab_id),
                        });
                        self.emit_adblock_stats(tab_id, &normalized);
                        self.emit_bookmarks();
                        self.emit_domain_knowledge_state(&normalized);
                    }
                    let main_id = self.window.id();
                    if self.pending_omnibox_focus.get(&main_id) == Some(&tab_id) {
                        if normalized != APP_NEWTAB_URL {
                            self.pending_omnibox_focus.remove(&main_id);
                        } else if finished {
                            self.pending_omnibox_focus.remove(&main_id);
                            if self.tabs.active_id() == Some(tab_id) {
                                let _ = self.chrome_ui.focus();
                                self.send_ui_signal("FocusOmnibox");
                            }
                        }
                    }
                    self.broadcast_tabs();
                }
                FlowAction::Continue
            }
            AppEvent::TabTitleChanged { tab_id, title } => {
                if let Some(clean_title) = self.tabs.update_title(tab_id, &title) {
                    if let Some(tab) = self.tabs.get(tab_id)
                        && !is_internal_url(&tab.url)
                    {
                        let _ = self.storage.record_visit(&tab.url, &clean_title);
                    }
                    self.broadcast_tabs();
                }
                FlowAction::Continue
            }
            AppEvent::TabUrlUpdated {
                tab_id,
                url,
                can_go_back,
                can_go_forward,
            } => {
                let prev_url = self.tabs.get(tab_id).map(|t| t.url.clone());
                let prev_transparent = self.tabs.get(tab_id).map(|t| t.is_transparent);
                if let Some((normalized, _, is_transparent)) = self.tabs.update_url(tab_id, &url) {
                    if prev_transparent != Some(is_transparent) {
                        self.reconcile_window_geometry(self.window.id());
                    }
                    if let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
                        apply_tab_surface(wv, is_transparent);
                    }
                    let url_changed = prev_url.as_deref() != Some(normalized.as_str());
                    if self.tabs.active_id() == Some(tab_id) {
                        self.send_to_chrome(&HostEvent::TabUrlUpdated {
                            tab_id,
                            url: normalized.clone(),
                            can_go_back,
                            can_go_forward,
                        });
                        if url_changed {
                            self.emit_adblock_stats(tab_id, &normalized);
                            self.emit_bookmarks();
                            self.emit_domain_knowledge_state(&normalized);
                        }
                    }
                    if url_changed {
                        if self.mcp_server.revoke_panel_on_navigation(tab_id, &normalized) {
                            self.emit_mcp_panel_auth(self.tabs.active_id());
                        }
                        self.broadcast_tabs();
                    }
                }
                FlowAction::Continue
            }
            AppEvent::TabFaviconUpdated { tab_id, favicon } => {
                if let Some(clean_favicon) = self.tabs.update_favicon(tab_id, &favicon) {
                    self.send_to_chrome(&HostEvent::TabFaviconUpdated {
                        tab_id,
                        favicon: clean_favicon,
                    });
                }
                FlowAction::Continue
            }
            AppEvent::AddonFetched { addon, content } => {
                self.addons.stage_pending(addon.clone(), content);
                self.set_panel_mode(PanelMode::Prompt);
                let event = HostEvent::PromptInstallAddon { addon };
                self.send_to_chrome(&event);
                self.send_to_panel(&event);
                FlowAction::Continue
            }
            AppEvent::AddonError { source_url, error } => {
                let event = HostEvent::AddonError { source_url, error };
                self.send_to_chrome(&event);
                self.send_to_panel(&event);
                FlowAction::Continue
            }
            AppEvent::CrxInstalled { id, path } => {
                self.addons.register_crx(&id, &path, &self.storage);
                let event = HostEvent::CrxInstalled { id, path };
                self.send_to_chrome(&event);
                self.send_to_panel(&event);
                self.send_addons_list();
                FlowAction::Continue
            }
            AppEvent::ResourceBlocked {
                tab_id,
                domain,
                blocked_count,
            } => {
                let global_enabled = self.shields.is_global_enabled();
                let site_enabled = self.shields.is_site_enabled(&domain);
                let event = HostEvent::AdblockStatsUpdated {
                    tab_id,
                    domain,
                    global_enabled,
                    site_enabled,
                    blocked_count,
                };
                if self.tabs.active_id() == Some(tab_id) {
                    self.send_to_chrome(&event);
                }
                for detached in self.detached_windows.values() {
                    if detached.tabs.active_id() == Some(tab_id) {
                        send_event_to_webview(&detached.chrome_ui, &event);
                    }
                }
                self.send_to_panel(&event);
                FlowAction::Continue
            }
            AppEvent::AdblockListsUpdated {
                ok,
                rules_count,
                error,
            } => {
                if ok {
                    let now = adblock_engine::now_unix_secs();
                    if let Err(err) = self
                        .storage
                        .set_setting(adblock_engine::SETTING_ADBLOCK_UPDATED_AT, &now.to_string())
                    {
                        eprintln!("[NavIto] Failed to persist adblock update timestamp: {err}");
                    }
                }
                let event = HostEvent::AdblockListsUpdated {
                    ok,
                    rules_count,
                    error,
                };
                self.send_to_chrome(&event);
                self.send_to_panel(&event);
                self.send_to_settings(&event);
                self.broadcast_adblock_status();
                FlowAction::Continue
            }
            AppEvent::OpenUrlInTab { url, focus } => {
                if !focus {
                    let id = self.tabs.allocate_id();
                    self.tabs.insert_lazy_background(id, &url);
                    self.broadcast_tabs();
                    self.save_session();
                } else if let Ok(new_id) = self.create_tab(&url) {
                    if let Some(tab) = self.tabs.get(new_id) {
                        self.send_to_chrome(&HostEvent::UrlChanged {
                            tab_id: tab.id,
                            url: tab.url.clone(),
                            title: tab.title.clone(),
                            is_transparent: tab.is_transparent,
                        });
                        self.send_to_chrome(&HostEvent::ReaderModeChanged {
                            tab_id: tab.id,
                            active: self.reader_mode_tabs.contains(&tab.id),
                        });
                        self.emit_adblock_stats(tab.id, &tab.url);
                    }
                    self.broadcast_tabs();
                    self.save_session();
                }
                FlowAction::Continue
            }
            AppEvent::FullscreenChanged { fullscreen } => {
                self.set_video_fullscreen(fullscreen);
                FlowAction::Continue
            }
            AppEvent::TabZoomFactorChanged {
                window_id,
                tab_id,
                factor,
            } => {
                let clamped = security::validate_zoom_factor(factor);
                let percent = (clamped * 100.0).round() as u32;
                if window_id == self.window.id() {
                    if let Some(tab) = self.tabs.get(tab_id) {
                        let domain = adblock_engine::extract_domain(&tab.url);
                        let internal = is_internal_url(&tab.url);
                        let changed = (tab.zoom_factor - clamped).abs() > 0.001;
                        self.tabs.set_zoom(tab_id, clamped);
                        if changed && !internal {
                            let _ = self.storage.set_domain_zoom(&domain, clamped);
                        }
                        if self.tabs.active_id() == Some(tab_id) {
                            self.send_to_chrome(&HostEvent::ZoomChanged {
                                domain,
                                factor: clamped,
                                percent,
                            });
                        }
                    }
                } else if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && let Some(tab) = detached.tabs.get(tab_id)
                {
                    let domain = adblock_engine::extract_domain(&tab.url);
                    let internal = is_internal_url(&tab.url);
                    let changed = (tab.zoom_factor - clamped).abs() > 0.001;
                    detached.tabs.set_zoom(tab_id, clamped);
                    if changed && !internal && !detached.is_incognito {
                        let _ = self.storage.set_domain_zoom(&domain, clamped);
                    }
                    if detached.tabs.active_id() == Some(tab_id) {
                        send_event_to_webview(
                            &detached.chrome_ui,
                            &HostEvent::ZoomChanged {
                                domain,
                                factor: clamped,
                                percent,
                            },
                        );
                    }
                }
                FlowAction::Continue
            }
            AppEvent::IncognitoRevealTab { window_id, tab_id } => {
                self.reveal_incognito_tab(window_id, tab_id);
                FlowAction::Continue
            }
            AppEvent::DownloadStarted { id, url, path } => {
                let download = self.downloads.register_started(id, url, path);
                let _ = self.storage.upsert_download(&download);
                self.send_to_chrome(&HostEvent::DownloadUpdated { download });
                self.emit_downloads_list();
                FlowAction::Continue
            }
            AppEvent::DownloadProgress {
                url,
                received_bytes,
                total_bytes,
                state,
            } => {
                let dl_id = self
                    .active_downloads
                    .lock()
                    .ok()
                    .and_then(|map| map.get(&url).copied());
                let Some(id_val) = dl_id else {
                    return FlowAction::Continue;
                };
                let now = std::time::Instant::now();
                let is_terminal = state != crate::ipc::DownloadProgressState::InProgress;
                let reached_total = total_bytes
                    .map(|t| t > 0 && received_bytes >= t)
                    .unwrap_or(false);
                let should_emit = is_terminal
                    || reached_total
                    || match self.last_dl_progress_emit.get(&url) {
                        Some((_, prev_time)) => {
                            now.duration_since(*prev_time) >= std::time::Duration::from_millis(160)
                        }
                        None => true,
                    };
                if !should_emit {
                    return FlowAction::Continue;
                }
                if is_terminal {
                    self.last_dl_progress_emit.remove(&url);
                } else {
                    self.last_dl_progress_emit
                        .insert(url, (received_bytes, now));
                }
                let progress_event = HostEvent::DownloadProgress {
                    id: id_val,
                    received_bytes,
                    total_bytes: total_bytes.unwrap_or(0),
                    state,
                };
                self.send_to_chrome(&progress_event);
                self.send_to_panel(&progress_event);
                if let Some(download) =
                    self.downloads
                        .update_progress(id_val, received_bytes, total_bytes)
                {
                    let _ = self.storage.upsert_download(&download);
                    self.send_to_chrome(&HostEvent::DownloadUpdated { download });
                    self.emit_downloads_list();
                }
                FlowAction::Continue
            }
            AppEvent::DownloadCompleted { id, path, success } => {
                if let Some(download) = self.downloads.mark_completed(id, path, success) {
                    self.last_dl_progress_emit.remove(&download.url);
                    let _ = self.storage.upsert_download(&download);
                    let progress_event = HostEvent::DownloadProgress {
                        id: download.id,
                        received_bytes: download.received_bytes,
                        total_bytes: download.total_bytes.unwrap_or(download.received_bytes),
                        state: if success {
                            crate::ipc::DownloadProgressState::Completed
                        } else {
                            crate::ipc::DownloadProgressState::Interrupted
                        },
                    };
                    self.send_to_chrome(&progress_event);
                    self.send_to_panel(&progress_event);
                    self.send_to_chrome(&HostEvent::DownloadUpdated { download });
                    self.emit_downloads_list();
                }
                FlowAction::Continue
            }
            AppEvent::PermissionRequested {
                request_id,
                origin,
                kind,
            } => {
                self.send_to_chrome(&HostEvent::PromptPermission {
                    request_id,
                    origin,
                    kind,
                });
                FlowAction::Continue
            }
            AppEvent::TabAudioChanged {
                tab_id,
                is_playing,
                is_muted,
            } => {
                if self.tabs.set_audio_state(tab_id, is_playing, is_muted) {
                    self.broadcast_tabs();
                }
                FlowAction::Continue
            }
            AppEvent::TabFocused { window_id, tab_id } => {
                if matches!(self.panel_mode, PanelMode::Shield | PanelMode::Downloads)
                    && window_id == self.window.id()
                {
                    self.set_panel_mode(PanelMode::Closed);
                }
                if window_id == self.window.id() {
                    self.send_ui_signal("CloseMoreMenu");
                    if self.tabs.set_active_if_visible(tab_id) {
                        if let Some(active) = self.tabs.active_tab() {
                            self.send_to_chrome(&HostEvent::UrlChanged {
                                tab_id: active.id,
                                url: active.url.clone(),
                                title: active.title.clone(),
                                is_transparent: active.is_transparent,
                            });
                            self.send_to_chrome(&HostEvent::ReaderModeChanged {
                                tab_id: active.id,
                                active: self.reader_mode_tabs.contains(&active.id),
                            });
                            self.emit_adblock_stats(active.id, &active.url);
                        }
                        self.broadcast_tabs();
                        self.broadcast_tile_layout();
                    }
                } else if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    let _ = detached.chrome_ui.evaluate_script(
                        "window.__rustyNavReceive && window.__rustyNavReceive({type:\"CloseMoreMenu\"});",
                    );
                    if detached.tabs.set_active_if_visible(tab_id) {
                        if let Some(active) = detached.tabs.active_tab() {
                            send_event_to_webview(
                                &detached.chrome_ui,
                                &HostEvent::ReaderModeChanged {
                                    tab_id: active.id,
                                    active: self.reader_mode_tabs.contains(&active.id),
                                },
                            );
                        }
                        self.broadcast_detached_tabs(window_id);
                        self.emit_detached_active_url(window_id);
                        self.sync_tiled_panes_overlay(window_id);
                    }
                }
                FlowAction::Continue
            }
            AppEvent::SetSplitRatio {
                window_id,
                split_id,
                ratio,
                commit,
            } => {
                self.handle_split_ratio_event(window_id, split_id, ratio, commit);
                FlowAction::Continue
            }
            AppEvent::SplitDragGuide { window_id, rect } => {
                self.handle_split_drag_guide(window_id, rect);
                FlowAction::Continue
            }
            AppEvent::BackgroundFilePicked { path } => {
                let updated = self
                    .settings
                    .set_background_file(&self.storage, path.clone());
                if let Ok(mut bg_lock) = self.custom_bg_path.write() {
                    *bg_lock = Some(PathBuf::from(path));
                }
                #[cfg(target_os = "windows")]
                {
                    apply_window_background(&self.window, updated.backdrop_mode);
                    for detached in self.detached_windows.values() {
                        apply_window_background(&detached.window, updated.backdrop_mode);
                    }
                }
                self.apply_chrome_and_internal_surfaces(updated.backdrop_mode);
                self.broadcast_settings(&updated);
                FlowAction::Continue
            }
            AppEvent::FileManagerPicked { path } => {
                let updated = self
                    .settings
                    .set_file_manager_path(&self.storage, Some(path));
                self.broadcast_settings(&updated);
                FlowAction::Continue
            }
            AppEvent::NotesDirPicked { path } => {
                let updated = self.settings.set_notes_dir(&self.storage, Some(path));
                self.broadcast_settings(&updated);
                self.spawn_list_notes(None);
                FlowAction::Continue
            }
            AppEvent::NotesListReady {
                dir,
                items,
                select_name,
                error,
            } => {
                let evt = HostEvent::NotesListUpdated {
                    dir,
                    items,
                    select_name,
                    error,
                };
                self.broadcast_notes_event(&evt);
                FlowAction::Continue
            }
            AppEvent::NoteFileLoaded {
                name,
                content,
                error,
            } => {
                let evt = HostEvent::NoteContentUpdated {
                    name,
                    content,
                    error,
                };
                self.broadcast_notes_event(&evt);
                FlowAction::Continue
            }
            AppEvent::NoteFileSaved {
                name,
                ok,
                error,
                refresh_list,
            } => {
                let evt = HostEvent::NoteSaveStatus {
                    name: name.clone(),
                    ok,
                    error,
                };
                self.broadcast_notes_event(&evt);
                if refresh_list && ok {
                    self.spawn_list_notes(Some(name));
                }
                FlowAction::Continue
            }
            AppEvent::NoteFileDeleted { name, error } => {
                if let Some(err) = error {
                    self.broadcast_notes_event(&HostEvent::NoteSaveStatus {
                        name,
                        ok: false,
                        error: Some(err),
                    });
                } else {
                    self.spawn_list_notes(None);
                }
                FlowAction::Continue
            }
            AppEvent::BookmarksImportParsed { result } => {
                let event = match result {
                    Ok(parsed) => {
                        let batch: Vec<(String, String, String)> = parsed
                            .items
                            .into_iter()
                            .map(|b| (b.url, b.title, b.folder))
                            .collect();
                        match self.storage.add_bookmarks_batch(&batch) {
                            Ok((imported, skipped)) => {
                                if imported > 0 {
                                    self.emit_bookmarks();
                                    self.mark_sync_dirty();
                                }
                                HostEvent::ImportResult {
                                    kind: "bookmarks".to_string(),
                                    imported,
                                    skipped,
                                    invalid: parsed.invalid,
                                    error: None,
                                    cancelled: false,
                                }
                            }
                            Err(err) => HostEvent::ImportResult {
                                kind: "bookmarks".to_string(),
                                imported: 0,
                                skipped: 0,
                                invalid: parsed.invalid,
                                error: Some(err.to_string()),
                                cancelled: false,
                            },
                        }
                    }
                    Err(error) => HostEvent::ImportResult {
                        kind: "bookmarks".to_string(),
                        imported: 0,
                        skipped: 0,
                        invalid: 0,
                        error: Some(error),
                        cancelled: false,
                    },
                };
                self.send_to_settings(&event);
                FlowAction::Continue
            }
            AppEvent::PasswordsImportParsed { result } => {
                let mut should_refresh_list = false;
                let event = match result {
                    Ok(parsed) => match self
                        .passwords
                        .import_passwords(&mut self.storage, &parsed.items)
                    {
                        Ok((imported, skipped)) => {
                            should_refresh_list = imported > 0;
                            HostEvent::ImportResult {
                                kind: "passwords".to_string(),
                                imported,
                                skipped,
                                invalid: parsed.invalid,
                                error: None,
                                cancelled: false,
                            }
                        }
                        Err(error) => HostEvent::ImportResult {
                            kind: "passwords".to_string(),
                            imported: 0,
                            skipped: 0,
                            invalid: parsed.invalid,
                            error: Some(error),
                            cancelled: false,
                        },
                    },
                    Err(error) => HostEvent::ImportResult {
                        kind: "passwords".to_string(),
                        imported: 0,
                        skipped: 0,
                        invalid: 0,
                        error: Some(error),
                        cancelled: false,
                    },
                };
                self.send_to_settings(&event);
                if should_refresh_list {
                    match self.passwords.list_summaries(&self.storage) {
                        Ok(items) => {
                            self.send_to_settings(&HostEvent::PasswordsList { items });
                        }
                        Err(error) => {
                            eprintln!("[passwords] failed to refresh list after CSV import: {error}");
                        }
                    }
                }
                FlowAction::Continue
            }
            AppEvent::ImportCancelled { kind } => {
                self.send_to_settings(&HostEvent::ImportResult {
                    kind,
                    imported: 0,
                    skipped: 0,
                    invalid: 0,
                    error: None,
                    cancelled: true,
                });
                FlowAction::Continue
            }
            AppEvent::BrowsingDataCleared { ok, error } => {
                self.send_to_active_and_chrome(&HostEvent::BrowsingDataCleared { ok, error });
                FlowAction::Continue
            }
            AppEvent::ShortcutTriggered { window_id, action } => {
                if window_id == self.window.id() {
                    self.execute_shortcut_action(action, target)
                } else {
                    self.execute_detached_shortcut_action(window_id, action, target)
                }
            }
            AppEvent::WindowDragEnded { window_id } => {
                self.handle_window_drag_ended(window_id);
                FlowAction::Continue
            }
            AppEvent::BeginNativeDrag { window_id } => {
                self.handle_begin_native_drag(window_id);
                FlowAction::Continue
            }
            AppEvent::RedirectToUrl { tab_id, url } => {
                self.redirect_tab_url(tab_id, &url);
                FlowAction::Continue
            }
            AppEvent::HttpFallbackCheckResult {
                tab_id,
                original_url,
                upgraded_url,
                host,
                https_ok,
            } => {
                let next_url = if https_ok {
                    upgraded_url
                } else {
                    format!(
                        "{APP_UNSAFE_WARNING_URL}?reason=http&target={}&host={}",
                        security::encode_blocked_url_query(&original_url),
                        security::encode_blocked_url_query(&host)
                    )
                };
                self.redirect_tab_url(tab_id, &next_url);
                FlowAction::Continue
            }
            AppEvent::McpRequest { request, response } => {
                self.handle_mcp_request(request, response);
                FlowAction::Continue
            }
            AppEvent::LocalAiModels { ok, models, error } => {
                let event = HostEvent::LocalAiModelsResult { ok, models, error };
                self.send_to_chrome(&event);
                for tab in self.tabs.all_tabs() {
                    if is_settings_url(&tab.url)
                        && let Some(wv) = tab.webview.as_ref()
                    {
                        send_event_to_webview(wv, &event);
                    }
                }
                FlowAction::Continue
            }
            AppEvent::LocalAiReply {
                request_id,
                ok,
                reply,
                error,
            } => {
                self.send_to_chrome(&HostEvent::LocalAiReply {
                    request_id,
                    ok,
                    reply,
                    error,
                });
                FlowAction::Continue
            }
            AppEvent::LocalAiContextCaptured {
                request_id,
                prompt,
                context,
            } => {
                let cfg = self.settings.get();
                if cfg.ai_enabled {
                    crate::local_ai::spawn_chat(
                        request_id,
                        cfg.ai_provider.clone(),
                        cfg.ai_endpoint.clone(),
                        cfg.ai_model.clone(),
                        context,
                        prompt,
                        self.proxy.clone(),
                    );
                } else {
                    self.send_to_chrome(&HostEvent::LocalAiReply {
                        request_id,
                        ok: false,
                        reply: String::new(),
                        error: Some("Local AI is disabled in Settings".to_string()),
                    });
                }
                FlowAction::Continue
            }
            AppEvent::UpdateStatusChanged {
                state,
                current_version,
                latest_version,
                release_notes,
                error,
                staged_path,
                downloaded_bytes,
                total_bytes,
                percent,
                log_path,
            } => {
                if let Some(path) = staged_path {
                    self.staged_update_path = Some(path);
                } else if matches!(state.as_str(), "checking" | "up_to_date") {
                    self.staged_update_path = None;
                }
                let event = HostEvent::UpdateStatus {
                    state,
                    current_version,
                    latest_version,
                    release_notes,
                    error,
                    downloaded_bytes,
                    total_bytes,
                    percent,
                    log_path,
                };
                self.last_update_status = event.clone();
                self.emit_update_status(&event);
                FlowAction::Continue
            }
            AppEvent::ReaderModeResult { tab_id, active } => {
                if active {
                    self.reader_mode_tabs.insert(tab_id);
                } else {
                    self.reader_mode_tabs.remove(&tab_id);
                    self.reader_mode_tokens.remove(&tab_id);
                }
                if self.tabs.get(tab_id).is_some() {
                    self.send_to_chrome(&HostEvent::ReaderModeChanged { tab_id, active });
                } else {
                    for detached in self.detached_windows.values() {
                        if detached.tabs.get(tab_id).is_some() {
                            send_event_to_webview(
                                &detached.chrome_ui,
                                &HostEvent::ReaderModeChanged { tab_id, active },
                            );
                            break;
                        }
                    }
                }
                FlowAction::Continue
            }
            AppEvent::AutoHibernateTick => {
                let eco_mode = self.settings.get().eco_mode;
                let minutes = self.settings.get().auto_hibernate_minutes;
                let now = std::time::Instant::now();
                let active_id = self.tabs.active_id();
                let candidates = self.tabs.auto_hibernate_candidates(now, eco_mode, minutes);
                let mut suspended_any = false;
                for tab_id in candidates {
                    if active_id == Some(tab_id) {
                        continue;
                    }
                    if self.soft_suspend_tab(tab_id) {
                        suspended_any = true;
                    }
                }
                if suspended_any {
                    self.broadcast_tabs();
                }
                FlowAction::Continue
            }
        }
    }

    fn handle_ipc(
        &mut self,
        source: WebViewSource,
        raw: &str,
        target: &EventLoopWindowTarget<AppEvent>,
    ) -> FlowAction {
        if matches!(source, WebViewSource::ChromeUi)
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(raw)
            && value.get("type").and_then(|v| v.as_str()) == Some("CloseResourceMonitor")
        {
            if self.resource_monitor_open {
                self.resource_monitor_open = false;
                self.reconcile_window_geometry(self.window.id());
            }
            return FlowAction::Continue;
        }

        let Ok(command) = UiCommand::parse(raw) else {
            return FlowAction::Continue;
        };

        let source_tab_url = match source {
            WebViewSource::Tab(tab_id) => self.tabs.get(tab_id).map(|t| t.url.as_str()),
            _ => None,
        };
        if !security::is_command_allowed_from_origin(source, source_tab_url, &command) {
            return FlowAction::Continue;
        }

        match command {
            UiCommand::NewTab { url } => {
                let cleaned_opt = url.as_deref().map(str::trim).filter(|raw| !raw.is_empty());
                let target = cleaned_opt
                    .map(|raw_url| self.search.resolve_input(raw_url))
                    .unwrap_or_else(|| APP_NEWTAB_URL.to_string());
                let is_empty_newtab = cleaned_opt.is_none() || target == APP_NEWTAB_URL;
                let created_empty = match self.create_tab(&target) {
                    Ok(tab_id) if is_empty_newtab => Some(tab_id),
                    Ok(_) => None,
                    Err(err) => {
                        eprintln!("Failed to create new tab: {err}");
                        None
                    }
                };
                self.broadcast_tabs();
                if let Some(tab_id) = created_empty {
                    self.send_to_chrome(&HostEvent::UrlChanged {
                        tab_id,
                        url: APP_NEWTAB_URL.to_string(),
                        title: "New Tab".to_string(),
                        is_transparent: true,
                    });
                    let main_id = self.window.id();
                    self.pending_omnibox_focus.insert(main_id, tab_id);
                    let _ = self.chrome_ui.focus();
                    self.send_ui_signal("FocusOmnibox");
                }
                self.save_session();
            }
            UiCommand::SwitchTab { id } => {
                self.ensure_tab_webview_loaded(id);
                let bounds = self.current_content_rect();
                if self.tabs.switch_to(id, bounds).is_some() {
                    self.resume_and_cancel_suspend(id);
                    self.tabs.focus_active();
                    if let Some(tab) = self.tabs.get(id) {
                        self.send_to_chrome(&HostEvent::UrlChanged {
                            tab_id: tab.id,
                            url: tab.url.clone(),
                            title: tab.title.clone(),
                            is_transparent: tab.is_transparent,
                        });
                        self.send_to_chrome(&HostEvent::ReaderModeChanged {
                            tab_id: tab.id,
                            active: self.reader_mode_tabs.contains(&tab.id),
                        });
                        self.emit_adblock_stats(tab.id, &tab.url);
                        self.emit_bookmarks();
                        self.emit_domain_knowledge_state(&tab.url);
                        self.emit_mcp_panel_auth(Some(tab.id));
                    }
                    self.schedule_suspend_for_hidden_tabs();
                    self.broadcast_tabs();
                    self.broadcast_tile_layout();
                    if self.resource_monitor_open {
                        self.emit_resource_stats();
                    }
                    self.save_session();
                }
            }
            UiCommand::CloseTab { id } => {
                let area = self.current_content_area();
                if let Some(next_active) = self.tabs.close_tab(id, area) {
                    cancel_pending_fts_capture_for_tab(id);
                    self.shields.remove_tab_count(id);
                    self.mcp_server.revoke_panel(id);
                    self.reader_mode_tabs.remove(&id);
                    self.reader_mode_tokens.remove(&id);
                    if self.tabs.is_empty() {
                        return self.close_main_window();
                    }
                    if let Some(active_id) = next_active {
                        self.ensure_tab_webview_loaded(active_id);
                        self.resume_and_cancel_suspend(active_id);
                        let phys_area = PhysRect {
                            x: area.0.round() as i32,
                            y: area.1.round() as i32,
                            width: area.2.max(0.0).round() as u32,
                            height: area.3.max(0.0).round() as u32,
                        };
                        let visible_ids: Vec<TabId> = self
                            .tabs
                            .visible_tab_rects(phys_area)
                            .into_iter()
                            .map(|(tid, _)| tid)
                            .collect();
                        for vis_id in visible_ids {
                            if vis_id != active_id {
                                self.ensure_tab_webview_loaded(vis_id);
                                self.resume_and_cancel_suspend(vis_id);
                            }
                        }
                        self.tabs.focus_active();
                    }
                    if let Some(active) = self.tabs.active_tab() {
                        self.send_to_chrome(&HostEvent::UrlChanged {
                            tab_id: active.id,
                            url: active.url.clone(),
                            title: active.title.clone(),
                            is_transparent: active.is_transparent,
                        });
                        self.send_to_chrome(&HostEvent::ReaderModeChanged {
                            tab_id: active.id,
                            active: self.reader_mode_tabs.contains(&active.id),
                        });
                        self.emit_adblock_stats(active.id, &active.url);
                        self.emit_domain_knowledge_state(&active.url);
                    }
                    self.broadcast_tabs();
                    self.broadcast_tile_layout();
                    if self.resource_monitor_open {
                        self.emit_resource_stats();
                    }
                    self.save_session();
                }
            }
            UiCommand::Navigate { url } => {
                self.navigate_active(&url);
            }
            UiCommand::Back => {
                if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                    if let Err(err) = wv.go_back() {
                        eprintln!("[NavIto] Back navigation error: {err}");
                    }
                    move_webview_focus_programmatic(wv);
                }
            }
            UiCommand::Forward => {
                if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                    if let Err(err) = wv.go_forward() {
                        eprintln!("[NavIto] Forward navigation error: {err}");
                    }
                    move_webview_focus_programmatic(wv);
                }
            }
            UiCommand::Reload => {
                self.reload_active_tab(false);
            }
            UiCommand::HardReload => {
                self.reload_active_tab(true);
            }
            UiCommand::StopLoading => {
                if let Some(tab) = self.tabs.active_tab() {
                    if let Some(wv) = tab.webview.as_ref() {
                        stop_webview_loading(wv);
                    }
                    self.send_to_chrome(&HostEvent::TabLoadingChanged {
                        tab_id: tab.id,
                        is_loading: false,
                    });
                }
            }
            UiCommand::WindowMinimize => {
                self.window.set_minimized(true);
            }
            UiCommand::WindowMaximize => {
                let maximized = self.window.is_maximized();
                self.window.set_maximized(!maximized);
                self.handle_resize(self.window.id(), self.window.inner_size());
            }
            UiCommand::WindowClose => {
                self.save_session();
                return self.close_main_window();
            }
            UiCommand::NewIncognitoWindow => {
                self.open_incognito_window(target);
            }
            UiCommand::ToggleDevTools => {
                if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                    toggle_webview_devtools(wv);
                }
            }
            UiCommand::ToggleAlwaysOnTop => {
                self.is_always_on_top = !self.is_always_on_top;
                self.window.set_always_on_top(self.is_always_on_top);
                self.send_to_chrome(&HostEvent::WindowModeChanged {
                    is_incognito: false,
                    always_on_top: self.is_always_on_top,
                });
            }
            UiCommand::WindowDrag => {
                let _ = self.window.drag_window();
            }
            UiCommand::StartSingleTabDrag => {
                win32_release_capture();
                self.dragging_for_dock = true;
                let _ = self.proxy.send_event(AppEvent::BeginNativeDrag {
                    window_id: self.window.id(),
                });
            }
            UiCommand::SearchQuery { query } => {
                let results = self
                    .search
                    .query(&self.storage, &query, SEARCH_RESULT_LIMIT);
                let event = HostEvent::SearchResults { query, results };
                self.send_to_source(source, &event);
            }
            UiCommand::GetShortcuts => {
                let shortcuts = self.storage.get_shortcuts().unwrap_or_default();
                let event = HostEvent::ShortcutsLoaded { shortcuts };
                self.send_to_source(source, &event);
            }
            UiCommand::SaveShortcuts { shortcuts } => {
                let _ = self.storage.save_shortcuts(&shortcuts);
                let updated = self.storage.get_shortcuts().unwrap_or(shortcuts);
                let event = HostEvent::ShortcutsLoaded { shortcuts: updated };
                self.send_to_source(source, &event);
            }
            UiCommand::ConfirmInstallAddon { id } => {
                match self.addons.confirm_install(&id, &self.storage) {
                    Ok(addon) => {
                        let event = HostEvent::AddonInstalled { addon };
                        self.send_to_chrome(&event);
                        self.send_to_panel(&event);
                        self.send_addons_list();
                        self.set_panel_mode(PanelMode::Hub);
                    }
                    Err(error) => {
                        let event = HostEvent::AddonError {
                            source_url: id,
                            error,
                        };
                        self.send_to_chrome(&event);
                        self.send_to_panel(&event);
                        self.set_panel_mode(PanelMode::Closed);
                    }
                }
            }
            UiCommand::CancelInstallAddon { id } => {
                self.addons.cancel_pending(&id);
                self.set_panel_mode(PanelMode::Closed);
            }
            UiCommand::ToggleAdblock { enabled } => {
                let next_state = match enabled {
                    Some(val) => self.shields.set_global(&self.storage, val),
                    None => self.shields.toggle_global(&self.storage),
                };
                self.sync_all_tabs_adblock_hooks();
                let event = HostEvent::AdblockStateChanged {
                    enabled: next_state,
                };
                self.send_to_active_and_chrome(&event);
                self.send_to_panel(&event);
                self.send_to_source(source, &event);
                self.broadcast_adblock_status();
                if let Some(active) = self.tabs.active_tab() {
                    self.emit_adblock_stats(active.id, &active.url);
                }
            }
            UiCommand::ToggleAdblockGlobal => {
                let next_state = self.shields.toggle_global(&self.storage);
                self.sync_all_tabs_adblock_hooks();
                let event = HostEvent::AdblockStateChanged {
                    enabled: next_state,
                };
                self.send_to_active_and_chrome(&event);
                self.send_to_panel(&event);
                self.broadcast_adblock_status();
                if let Some(active) = self.tabs.active_tab() {
                    self.emit_adblock_stats(active.id, &active.url);
                    if !is_internal_url(&active.url)
                        && let Some(wv) = active.webview.as_ref()
                    {
                        let _ = wv.reload();
                    }
                }
            }
            UiCommand::ToggleAdblockSite { domain }
            | UiCommand::ToggleAdblockWhitelist { domain } => {
                let _ = self.shields.toggle_site(&self.storage, &domain);
                self.sync_all_tabs_adblock_hooks();
                if let Some(active) = self.tabs.active_tab() {
                    self.emit_adblock_stats(active.id, &active.url);
                    if !is_internal_url(&active.url)
                        && let Some(wv) = active.webview.as_ref()
                        && let Err(err) = wv.reload()
                    {
                        eprintln!("[NavIto] Reload after adblock toggle failed: {err}");
                    }
                }
            }
            UiCommand::SetAdblockMode { mode } => {
                let parsed = adblock_engine::AdblockMode::parse(&mode);
                self.shields.set_mode(&self.storage, parsed);
                self.broadcast_adblock_status();
                if let Some(active) = self.tabs.active_tab() {
                    self.emit_adblock_stats(active.id, &active.url);
                }
            }
            UiCommand::GetAdblockStatus { domain } => {
                let norm = adblock_engine::normalize_domain(&domain);
                let global_enabled = self.shields.is_global_enabled();
                let site_enabled = self.shields.is_site_enabled(&norm);
                let tab_id = self.tabs.active_id().unwrap_or(0);
                let blocked_count = self.shields.blocked_count(tab_id);
                self.send_to_source(
                    source,
                    &HostEvent::AdblockStatsUpdated {
                        tab_id,
                        domain: norm,
                        global_enabled,
                        site_enabled,
                        blocked_count,
                    },
                );
                self.send_to_source(source, &self.adblock_status_event());
                if let Some(active) = self.tabs.active_tab() {
                    self.emit_zapper_stats(active.id, &active.url);
                }
            }
            UiCommand::StartElementZapper => {
                self.start_element_zapper_for_window(self.window.id());
            }
            UiCommand::SaveZappedElement { selector } => {
                let main_id = self.window.id();
                let WebViewSource::Tab(tab_id) = source else {
                    return FlowAction::Continue;
                };
                if self.armed_zapper_tab != Some((main_id, tab_id)) {
                    return FlowAction::Continue;
                }
                self.armed_zapper_tab = None;
                let Some(url) = self.tabs.get(tab_id).map(|t| t.url.clone()) else {
                    return FlowAction::Continue;
                };
                let host = storage::normalize_site_domain(&url);
                if host.is_empty() || is_internal_url(&url) {
                    return FlowAction::Continue;
                }
                if self.storage.add_zapped_element(&host, &selector).is_ok() {
                    self.apply_zapped_elements_live_all_tabs(&host);
                    self.emit_zapper_stats(tab_id, &url);
                }
            }
            UiCommand::CancelElementZapper => {
                if let WebViewSource::Tab(tab_id) = source
                    && self.armed_zapper_tab == Some((self.window.id(), tab_id))
                {
                    self.armed_zapper_tab = None;
                }
            }
            UiCommand::UndoLastZappedElement { host } => {
                let target = if host.trim().is_empty() {
                    self.tabs
                        .active_tab()
                        .map(|t| storage::normalize_site_domain(&t.url))
                        .unwrap_or_default()
                } else {
                    storage::normalize_site_domain(&host)
                };
                if !target.is_empty() {
                    let _ = self.storage.undo_last_zapped_element(&target);
                    self.apply_zapped_elements_live_all_tabs(&target);
                    if let Some(active) = self.tabs.active_tab() {
                        self.emit_zapper_stats(active.id, &active.url);
                    }
                }
            }
            UiCommand::ClearZappedElements { host } => {
                let target = if host.trim().is_empty() {
                    self.tabs
                        .active_tab()
                        .map(|t| storage::normalize_site_domain(&t.url))
                        .unwrap_or_default()
                } else {
                    storage::normalize_site_domain(&host)
                };
                if !target.is_empty() {
                    let _ = self.storage.clear_zapped_elements(&target);
                    self.apply_zapped_elements_live_all_tabs(&target);
                    if let Some(active) = self.tabs.active_tab() {
                        self.emit_zapper_stats(active.id, &active.url);
                    }
                }
            }
            UiCommand::CopyCleanUrl => {
                self.copy_active_clean_url();
            }
            UiCommand::UpdateAdblockLists => {
                self.shields.spawn_list_update(self.proxy.clone());
            }
            UiCommand::OpenDownloadedFile { id } => {
                if let Some(info) = self.downloads.get(id) {
                    if security::is_dangerous_download(&info.name) {
                        let name = info.name.clone();
                        self.send_to_chrome(&HostEvent::DownloadSecurityWarning { id, name });
                    } else {
                        let _ = self.downloads.open_file(id);
                    }
                }
            }
            UiCommand::ConfirmOpenDownloadedFile { id } => {
                let _ = self.downloads.open_file(id);
            }
            UiCommand::ShowDownloadInFolder { id } => {
                let custom = self.settings.get().file_manager_path.as_deref();
                let _ = self.downloads.show_in_folder(id, custom);
            }
            UiCommand::StartDownloadDrag { download_id } => {
                match self.downloads.completed_file_path(download_id) {
                    Ok(path) => {
                        win32_release_capture();
                        if let Err(err) = downloads::start_file_drag(&path) {
                            eprintln!(
                                "[NavIto] Drag-and-drop failed for download {download_id}: {err}"
                            );
                        }
                    }
                    Err(err) => {
                        eprintln!("[NavIto] Cannot drag download {download_id}: {err}");
                    }
                }
            }
            UiCommand::ToggleDownloadsPanel {
                anchor_x: _,
                anchor_right,
                anchor_bottom,
            } => {
                if let (Some(right), Some(bottom)) = (anchor_right, anchor_bottom) {
                    self.downloads_anchor = Some((right, bottom));
                }
                if self.should_suppress_blur_reopen(PanelMode::Downloads) {
                    return FlowAction::Continue;
                }
                if self.panel_mode == PanelMode::Downloads {
                    self.set_panel_mode(PanelMode::Closed);
                } else {
                    self.set_panel_mode(PanelMode::Downloads);
                    self.send_to_panel(&build_settings_updated_event(self.settings.get()));
                    self.emit_downloads_list();
                }
            }
            UiCommand::SetDownloadsPanelHeight { height } => {
                let clamped = if height.is_finite() {
                    height.clamp(148.0, 420.0)
                } else {
                    196.0
                };
                if (self.downloads_panel_height - clamped).abs() >= 1.0 {
                    self.downloads_panel_height = clamped;
                    if self.panel_mode == PanelMode::Downloads {
                        let (size, scale) = win32_client_size_and_scale(&self.window);
                        self.position_addons_panel_physical(size, scale);
                    }
                }
            }
            UiCommand::OpenDownloadsPage => {
                self.set_panel_mode(PanelMode::Closed);
                let existing_id = self
                    .tabs
                    .all_tabs()
                    .find(|t| is_downloads_url(&t.url))
                    .map(|t| t.id);
                if let Some(tab_id) = existing_id {
                    self.activate_tab_with_focus(tab_id);
                } else if self.create_tab(APP_DOWNLOADS_URL).is_ok() {
                    self.broadcast_tabs();
                    self.save_session();
                }
                self.emit_downloads_list();
            }
            UiCommand::GetDownloads => {
                self.send_to_source(
                    source,
                    &HostEvent::DownloadsList {
                        items: self.downloads.all_sorted(),
                    },
                );
            }
            UiCommand::ClearDownloads => {
                self.downloads.clear_all(&self.storage);
                self.emit_downloads_list();
            }
            UiCommand::OpenDownloadsFolder => {
                let custom = self.settings.get().file_manager_path.as_deref();
                let _ = self.downloads.open_downloads_folder(custom);
            }
            UiCommand::UiReady { surface } => {
                let kind = surface.as_deref().unwrap_or("chrome");
                self.send_to_source(source, &build_settings_updated_event(self.settings.get()));
                self.send_to_source(source, &self.last_update_status);
                if kind == "downloads" {
                    self.send_to_source(
                        source,
                        &HostEvent::DownloadsList {
                            items: self.downloads.all_sorted(),
                        },
                    );
                }
                if kind == "panel" {
                    self.send_to_panel(&HostEvent::PanelMode {
                        mode: self.panel_mode.as_str().to_string(),
                    });
                    if let Some(active) = self.tabs.active_tab() {
                        self.emit_adblock_stats(active.id, &active.url);
                        self.emit_domain_knowledge_state(&active.url);
                    }
                    self.send_addons_list();
                    self.emit_downloads_list();
                }
                if kind == "chrome" {
                    self.emit_downloads_list();
                    self.emit_workspace_snapshots();
                    self.emit_profile_state();
                }
                if kind == "settings" {
                    self.emit_profile_state();
                    self.emit_vault_auth_state();
                    if let Some(section) = self.pending_settings_section.take() {
                        self.send_to_source(source, &HostEvent::OpenSettingsSection { section });
                    }
                }
            }
            UiCommand::RespondPermission {
                request_id,
                allow,
                remember,
            } => {
                self.permissions
                    .respond(request_id, allow, remember, &self.storage);
            }
            UiCommand::SetZoom { delta } => {
                if let Some(active) = self.tabs.active_tab() {
                    let active_id = active.id;
                    let domain = adblock_engine::extract_domain(&active.url);
                    let internal = is_internal_url(&active.url);
                    let next = security::validate_zoom_factor(active.zoom_factor + delta);
                    if let Some(wv) = active.webview.as_ref() {
                        let _ = wv.zoom(next);
                    }
                    self.tabs.set_zoom(active_id, next);
                    if !internal {
                        let _ = self.storage.set_domain_zoom(&domain, next);
                    }
                    self.send_to_chrome(&HostEvent::ZoomChanged {
                        domain,
                        factor: next,
                        percent: (next * 100.0).round() as u32,
                    });
                }
            }
            UiCommand::ResetZoom => {
                if let Some(active) = self.tabs.active_tab() {
                    let active_id = active.id;
                    let domain = adblock_engine::extract_domain(&active.url);
                    let internal = is_internal_url(&active.url);
                    if let Some(wv) = active.webview.as_ref() {
                        let _ = wv.zoom(1.0);
                    }
                    self.tabs.set_zoom(active_id, 1.0);
                    if !internal {
                        let _ = self.storage.set_domain_zoom(&domain, 1.0);
                    }
                    self.send_to_chrome(&HostEvent::ZoomChanged {
                        domain,
                        factor: 1.0,
                        percent: 100,
                    });
                }
            }
            UiCommand::FindInPage { query, forward } => {
                if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref())
                    && let Ok(q_json) = serde_json::to_string(&query)
                {
                    let backwards = if forward { "false" } else { "true" };
                    let script = format!(
                        "window.find && window.find({q_json}, false, {backwards}, true, false, true, false);"
                    );
                    let _ = wv.evaluate_script(&script);
                }
            }
            UiCommand::ClearFind => {
                if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                    let _ = wv.evaluate_script(
                        "window.getSelection && window.getSelection().removeAllRanges();",
                    );
                }
            }
            UiCommand::ToggleTabMute { tab_id } => {
                if let Some(tab) = self.tabs.get(tab_id)
                    && let Some(wv) = tab.webview.as_ref()
                {
                    toggle_tab_mute_platform(wv, tab.is_muted);
                }
            }
            UiCommand::OpenSettings => {
                let _ = self.create_tab(APP_SETTINGS_URL);
                self.broadcast_tabs();
                self.save_session();
            }
            UiCommand::GetSettings => {
                let event = build_settings_updated_event(self.settings.get());
                self.send_to_source(source, &event);
                self.send_to_source(
                    source,
                    &HostEvent::AdblockStateChanged {
                        enabled: self.shields.is_global_enabled(),
                    },
                );
                self.send_to_source(source, &self.last_update_status);
            }
            UiCommand::UpdateSettings { settings } => {
                let mut next = settings;
                next.require_os_auth_for_passwords =
                    self.settings.get().require_os_auth_for_passwords;
                let updated = self.settings.update(&self.storage, next);
                self.search
                    .set_engine(&updated.search_engine, &updated.custom_search_url);
                if let Ok(mut bg_lock) = self.custom_bg_path.write() {
                    let raw = updated.newtab_bg_value.trim();
                    *bg_lock = if raw.is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(raw))
                    };
                }
                self.apply_backdrop_mode_live(updated.backdrop_mode);
                self.tabs.set_tile_gap(updated.tiling_gap_px as f64);
                for detached in self.detached_windows.values_mut() {
                    detached.tabs.set_tile_gap(updated.tiling_gap_px as f64);
                }
                self.shields
                    .set_block_local_scan(updated.block_local_network_scan);
                self.sync_all_tabs_adblock_hooks();
                self.sync_mcp_server();
                let main_id = self.window.id();
                self.reconcile_window_geometry(main_id);
                let detached_ids: Vec<WindowId> = self.detached_windows.keys().copied().collect();
                for win_id in detached_ids {
                    self.reconcile_window_geometry(win_id);
                }
                self.broadcast_settings(&updated);
                self.mark_sync_dirty();
            }
            UiCommand::SetBackdropMode { mode } => {
                let updated = self.settings.set_backdrop_mode(&self.storage, mode);
                self.apply_backdrop_mode_live(updated.backdrop_mode);
                let main_id = self.window.id();
                self.reconcile_window_geometry(main_id);
                let detached_ids: Vec<WindowId> = self.detached_windows.keys().copied().collect();
                for win_id in detached_ids {
                    self.reconcile_window_geometry(win_id);
                }
                self.broadcast_settings(&updated);
                self.mark_sync_dirty();
            }
            UiCommand::PickBackgroundFile => {
                let pick_proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter(
                            "Backgrounds",
                            &["png", "jpg", "jpeg", "webp", "mp4", "webm"],
                        )
                        .pick_file()
                    {
                        let _ = pick_proxy.send_event(AppEvent::BackgroundFilePicked {
                            path: path.to_string_lossy().to_string(),
                        });
                    }
                });
            }
            UiCommand::PickFileManager => {
                let pick_proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let picked = rfd::FileDialog::new()
                        .add_filter("Executable", &["exe"])
                        .pick_file();
                    #[cfg(not(target_os = "windows"))]
                    let picked = rfd::FileDialog::new().pick_file();
                    if let Some(path) = picked {
                        let _ = pick_proxy.send_event(AppEvent::FileManagerPicked {
                            path: path.to_string_lossy().to_string(),
                        });
                    }
                });
            }
            UiCommand::GetHistory { query, limit } => {
                let items = self
                    .storage
                    .get_history(query.as_deref(), limit)
                    .unwrap_or_default();
                self.send_to_source(source, &HostEvent::HistoryList { items });
            }
            UiCommand::DeleteHistoryItem { id } => {
                let _ = self.storage.delete_history_item(id);
                let items = self.storage.get_history(None, 100).unwrap_or_default();
                self.send_to_source(source, &HostEvent::HistoryList { items });
            }
            UiCommand::ClearHistory { range } => {
                let _ = self.storage.clear_history(range);
                let items = self.storage.get_history(None, 100).unwrap_or_default();
                self.send_to_source(source, &HostEvent::HistoryList { items });
            }
            UiCommand::SearchHistoryFts { query, limit } => {
                let capped = limit.unwrap_or(20).clamp(1, 50);
                let items = match self.storage.search_history_content_fts(&query, capped) {
                    Ok(hits) => hits,
                    Err(err) => {
                        eprintln!("[fts] Search error: {err}");
                        Vec::new()
                    }
                };
                self.send_to_source(source, &HostEvent::HistoryFtsResults { query, items });
            }
            UiCommand::GetDomainNote { domain } => {
                let normalized = storage::normalize_site_domain(&domain);
                if security::is_valid_domain_key(&normalized) {
                    let content = self
                        .storage
                        .get_domain_note(&normalized)
                        .unwrap_or_default();
                    let has_note = !content.trim().is_empty();
                    self.send_to_source(
                        source,
                        &HostEvent::DomainNoteUpdated {
                            domain: normalized,
                            content,
                            has_note,
                        },
                    );
                } else {
                    self.send_to_source(
                        source,
                        &HostEvent::DomainNoteUpdated {
                            domain: String::new(),
                            content: String::new(),
                            has_note: false,
                        },
                    );
                }
            }
            UiCommand::SaveDomainNote { domain, content } => {
                self.handle_domain_note_save(&domain, &content);
            }
            UiCommand::ListNotes => {
                self.spawn_list_notes(None);
            }
            UiCommand::ReadNoteFile { name } => {
                self.spawn_read_note(name);
            }
            UiCommand::SaveNoteFile { name, content } => {
                self.spawn_save_note(name, content);
            }
            UiCommand::CreateNoteFile { name } => {
                self.spawn_create_note(name);
            }
            UiCommand::RenameNoteFile { old_name, new_name } => {
                self.spawn_rename_note(old_name, new_name);
            }
            UiCommand::DeleteNoteFile { name } => {
                self.spawn_delete_note(name);
            }
            UiCommand::PickNotesDir => {
                self.spawn_pick_notes_dir();
            }
            UiCommand::OpenNotesDir => {
                self.spawn_open_notes_dir();
            }
            UiCommand::GetSiteScriptlets { domain } => {
                let normalized = storage::normalize_site_domain(&domain);
                let config = if security::is_valid_domain_key(&normalized) {
                    self.storage.get_site_scriptlets(&normalized)
                } else {
                    crate::ipc::SiteScriptlets::default()
                };
                self.send_to_source(source, &HostEvent::SiteScriptletsUpdated { config });
            }
            UiCommand::SaveSiteScriptlets { config } => {
                let _ = self.handle_site_scriptlets_save(config);
            }
            UiCommand::ClearBrowsingData {
                cache,
                cookies,
                history,
            } => {
                if history {
                    let _ = self.storage.clear_history(crate::ipc::ClearRange::AllTime);
                }
                if cache || cookies {
                    if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                        clear_webview_browsing_data(
                            wv,
                            cache,
                            cookies,
                            history,
                            self.proxy.clone(),
                        );
                    } else {
                        self.send_to_source(
                            source,
                            &HostEvent::BrowsingDataCleared {
                                ok: true,
                                error: None,
                            },
                        );
                    }
                } else {
                    self.send_to_source(
                        source,
                        &HostEvent::BrowsingDataCleared {
                            ok: true,
                            error: None,
                        },
                    );
                }
            }
            UiCommand::ListPasswords => match self.passwords.list_summaries(&self.storage) {
                Ok(items) => {
                    self.send_to_source(source, &HostEvent::PasswordsList { items });
                }
                Err(error) => {
                    self.send_to_source(source, &HostEvent::PasswordError { error });
                }
            },
            UiCommand::RevealPassword { id } => {
                let hwnd = self.window_hwnd_for(self.window.id());
                self.gate_vault_action(PendingVaultAction::RevealPassword { source, id }, hwnd);
            }
            UiCommand::SavePassword {
                origin,
                username,
                password,
            } => {
                match self
                    .passwords
                    .save_password(&self.storage, &origin, &username, &password)
                {
                    Ok(()) => {
                        match self.passwords.list_summaries(&self.storage) {
                            Ok(items) => {
                                let event = HostEvent::PasswordsList { items };
                                self.send_to_source(source, &event);
                                self.send_to_settings(&event);
                            }
                            Err(error) => {
                                eprintln!("[passwords] failed to list credentials after save: {error}");
                                self.send_to_source(source, &HostEvent::PasswordError { error });
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("[passwords] failed to save credential: {error}");
                        self.send_to_source(source, &HostEvent::PasswordError { error });
                    }
                }
            }
            UiCommand::DeletePassword { id } => {
                if let Err(error) = self.passwords.delete_password(&self.storage, id) {
                    eprintln!("[passwords] failed to delete credential id={id}: {error}");
                    self.send_to_source(source, &HostEvent::PasswordError { error });
                } else {
                    match self.passwords.list_summaries(&self.storage) {
                        Ok(items) => {
                            let event = HostEvent::PasswordsList { items };
                            self.send_to_source(source, &event);
                            self.send_to_settings(&event);
                        }
                        Err(error) => {
                            eprintln!("[passwords] failed to list credentials after delete: {error}");
                            self.send_to_source(source, &HostEvent::PasswordError { error });
                        }
                    }
                }
            }
            UiCommand::UpdatePassword {
                id,
                origin,
                username,
                password,
            } => {
                let hwnd = self.window_hwnd_for(self.window.id());
                self.gate_vault_action(
                    PendingVaultAction::UpdatePassword {
                        source,
                        window_id: None,
                        id,
                        origin,
                        username,
                        password,
                    },
                    hwnd,
                );
            }
            UiCommand::ExportPasswordsCsv => {
                let hwnd = self.window_hwnd_for(self.window.id());
                self.gate_vault_action(
                    PendingVaultAction::ExportPasswordsCsv {
                        source,
                        window_id: None,
                    },
                    hwnd,
                );
            }
            UiCommand::CleanPasswordVault => {
                let hwnd = self.window_hwnd_for(self.window.id());
                self.gate_vault_action(
                    PendingVaultAction::CleanPasswordVault {
                        source,
                        window_id: None,
                    },
                    hwnd,
                );
            }
            UiCommand::AutofillPassword { origin, username } => {
                let window_id = self.window.id();
                let hwnd = self.window_hwnd_for(window_id);
                self.gate_vault_action(
                    PendingVaultAction::AutofillPassword {
                        window_id,
                        origin,
                        username,
                    },
                    hwnd,
                );
            }
            UiCommand::GetVaultAuthState => {
                self.emit_vault_auth_state();
            }
            UiCommand::LockVaultNow => {
                self.vault_auth.lock_now();
                self.emit_vault_auth_state();
            }
            UiCommand::SetRequireOsAuth { enabled } => {
                if enabled {
                    let mut next = self.settings.get().clone();
                    next.require_os_auth_for_passwords = true;
                    let updated = self.settings.update(&self.storage, next);
                self.search
                    .set_engine(&updated.search_engine, &updated.custom_search_url);
                    self.broadcast_settings(&updated);
                } else {
                    let hwnd = self.window_hwnd_for(self.window.id());
                    self.gate_vault_action(PendingVaultAction::DisableOsAuth, hwnd);
                }
            }
            UiCommand::SetGmValue {
                addon_id,
                key,
                value,
            } => {
                let _ = self.storage.set_gm_value(&addon_id, &key, &value);
            }
            UiCommand::InstallCrx { id } => {
                addons::spawn_crx_install(id, self.proxy.clone());
            }
            UiCommand::ToggleAddonsPanel => {
                if self.should_suppress_blur_reopen(PanelMode::Hub) {
                    return FlowAction::Continue;
                }
                if self.panel_mode == PanelMode::Hub {
                    self.set_panel_mode(PanelMode::Closed);
                } else {
                    self.send_addons_list();
                    self.set_panel_mode(PanelMode::Hub);
                }
            }
            UiCommand::ToggleShieldsPanel => {
                if self.should_suppress_blur_reopen(PanelMode::Shield) {
                    return FlowAction::Continue;
                }
                if self.panel_mode == PanelMode::Shield {
                    self.set_panel_mode(PanelMode::Closed);
                } else {
                    if let Some(active) = self.tabs.active_tab() {
                        self.emit_adblock_stats(active.id, &active.url);
                        self.emit_domain_knowledge_state(&active.url);
                    }
                    self.set_panel_mode(PanelMode::Shield);
                }
            }
            UiCommand::CloseAddonsPanel { blur } => {
                if blur && self.panel_mode != PanelMode::Closed {
                    self.last_panel_blur_close = Some((self.panel_mode, std::time::Instant::now()));
                } else if !blur {
                    self.last_panel_blur_close = None;
                }
                self.set_panel_mode(PanelMode::Closed);
            }
            UiCommand::GetAddons => {
                self.send_addons_list();
            }
            UiCommand::ToggleAddon { id, enabled } => {
                let _ = self.storage.set_addon_enabled(&id, enabled);
                self.send_addons_list();
            }
            UiCommand::DeleteAddon { id } => {
                if let Err(error) = self.addons.delete_addon(&id, &self.storage) {
                    self.send_to_panel(&HostEvent::AddonError {
                        source_url: id,
                        error,
                    });
                }
                self.send_addons_list();
            }
            UiCommand::ReopenClosedTab => {
                return self
                    .execute_shortcut_action(shortcuts::ShortcutAction::ReopenClosedTab, target);
            }
            UiCommand::Shortcut { action, index } => {
                if let Some(act) = map_ipc_shortcut(&action, index) {
                    return self.execute_shortcut_action(act, target);
                }
            }
            UiCommand::SplitTab { direction } => {
                let _ = self.split_active_tab(direction, APP_NEWTAB_URL);
                self.broadcast_tabs();
                self.broadcast_tile_layout();
                self.save_session();
            }
            UiCommand::ExitSplit => {
                let area = self.current_content_area();
                self.tabs.exit_split(area);
                self.broadcast_tile_layout();
                self.save_session();
            }
            UiCommand::SetSplitRatio { split_id, ratio } => {
                let area = self.current_content_area();
                if self.tabs.set_split_ratio(split_id, ratio, area) {
                    self.sync_dividers_for_window(self.window.id());
                    self.broadcast_tile_layout();
                    self.save_session();
                }
            }
            UiCommand::ReorderTab { tab_id, new_index } => {
                if self.tabs.reorder_tab(tab_id, new_index) {
                    self.broadcast_tabs();
                    self.save_session();
                }
            }
            UiCommand::UntileTab { tab_id } => {
                self.ensure_tab_webview_loaded(tab_id);
                self.resume_and_cancel_suspend(tab_id);
                let area = self.current_content_area();
                if self.tabs.untile_tab(tab_id, area) {
                    self.resume_and_cancel_suspend(tab_id);
                    self.tabs.focus_active();
                    if let Some(active) = self.tabs.active_tab() {
                        self.send_to_chrome(&HostEvent::UrlChanged {
                            tab_id: active.id,
                            url: active.url.clone(),
                            title: active.title.clone(),
                            is_transparent: active.is_transparent,
                        });
                        self.emit_adblock_stats(active.id, &active.url);
                        self.emit_domain_knowledge_state(&active.url);
                    }
                    self.schedule_suspend_for_hidden_tabs();
                    self.broadcast_tabs();
                    self.broadcast_tile_layout();
                    if self.resource_monitor_open {
                        self.emit_resource_stats();
                    }
                    self.save_session();
                }
            }
            UiCommand::DetachTab {
                tab_id,
                screen_x: _,
                screen_y: _,
            } => {
                if self.settings.get().enable_tab_detach {
                    win32_release_capture();
                    self.detach_tab_from_main(tab_id, target, true);
                }
            }
            UiCommand::MoveTabToNewWindow { tab_id } => {
                self.detach_tab_from_main(tab_id, target, false);
            }
            UiCommand::TileAttachTab { tab_id, zone } => {
                if self.settings.get().enable_tiling {
                    let area = self.current_content_area();
                    if self.tabs.attach_tab_to_zone(tab_id, zone, area) {
                        self.broadcast_tabs();
                        self.broadcast_tile_layout();
                        self.save_session();
                    }
                }
            }
            UiCommand::TabDragMove {
                tab_id,
                screen_x,
                screen_y,
            } => {
                self.handle_tab_drag_move(self.window.id(), tab_id, screen_x, screen_y, target);
            }
            UiCommand::TabDragEnd {
                tab_id,
                screen_x,
                screen_y,
            } => {
                self.handle_tab_drag_end(self.window.id(), tab_id, screen_x, screen_y, target);
            }
            UiCommand::SwapTiledPanes {
                source_tab_id,
                target_tab_id,
            } => {
                self.handle_swap_tiled_panes(self.window.id(), source_tab_id, target_tab_id);
            }
            UiCommand::PaneDragMove {
                tab_id,
                screen_x,
                screen_y,
            } => {
                self.handle_pane_drag_move(self.window.id(), tab_id, screen_x, screen_y, target);
            }
            UiCommand::PaneDragEnd {
                tab_id,
                screen_x,
                screen_y,
            } => {
                self.handle_pane_drag_end(self.window.id(), tab_id, screen_x, screen_y, target);
            }
            UiCommand::PaneDragCancel { tab_id } => {
                self.handle_pane_drag_cancel(self.window.id(), tab_id);
            }
            UiCommand::TileGrid2x2 => {
                if self.settings.get().enable_tiling {
                    let area = self.current_content_area();
                    if self.tabs.build_grid_2x2(area) {
                        self.broadcast_tabs();
                        self.broadcast_tile_layout();
                        self.save_session();
                    }
                }
            }
            UiCommand::TogglePinTab { tab_id } => {
                if self.tabs.toggle_pin(tab_id) {
                    self.broadcast_tabs();
                    self.save_session();
                }
            }
            UiCommand::ToggleBookmarksBar => {
                self.toggle_bookmarks_bar();
            }
            UiCommand::ToggleVerticalTabsCollapsed => {
                self.toggle_vertical_tabs_collapsed();
            }
            UiCommand::ToggleBookmarkCurrent => {
                if let Some(tab) = self.tabs.active_tab() {
                    let url = tab.url.clone();
                    let title = tab.title.clone();
                    if !is_internal_url(&url) {
                        if self.storage.is_bookmarked(&url).unwrap_or(false) {
                            let _ = self.storage.remove_bookmark(&url);
                        } else {
                            let _ = self.storage.add_bookmark(&url, &title, "barra");
                        }
                        self.emit_bookmarks();
                        self.mark_sync_dirty();
                    }
                }
            }
            UiCommand::GetBookmarks => {
                self.emit_bookmarks();
            }
            UiCommand::ImportChromeBookmarks => {
                let count = bookmarks::import_chrome_bookmarks(&self.storage).unwrap_or(0);
                self.emit_bookmarks();
                if count > 0 {
                    self.mark_sync_dirty();
                }
                self.send_to_source(source, &HostEvent::BookmarksImported { count });
                self.send_to_chrome(&HostEvent::BookmarksImported { count });
            }
            UiCommand::ImportBookmarksHtml => {
                self.start_import_bookmarks_html();
            }
            UiCommand::ExportBookmarksHtml => {
                self.start_export_bookmarks_html();
            }
            UiCommand::ImportPasswordsCsv => {
                self.start_import_passwords_csv();
            }
            UiCommand::OmniboxAutocomplete { prefix } => {
                let completion = self.search.inline_autocomplete(&self.storage, &prefix);
                self.send_to_source(
                    source,
                    &HostEvent::InlineAutocomplete { prefix, completion },
                );
            }
            UiCommand::OpenResourceMonitor => {
                self.toggle_resource_monitor();
            }
            UiCommand::GetResourceStats => {
                self.emit_resource_stats();
            }
            UiCommand::ToggleEcoMode => {
                let mut next = self.settings.get().clone();
                next.eco_mode = !next.eco_mode;
                let updated = self.settings.update(&self.storage, next);
                self.search
                    .set_engine(&updated.search_engine, &updated.custom_search_url);
                if updated.eco_mode {
                    let targets = self.tabs.hibernate_eligible_ids();
                    let mut suspended_any = false;
                    for tab_id in targets {
                        if self.soft_suspend_tab(tab_id) {
                            suspended_any = true;
                        }
                    }
                    if suspended_any {
                        self.broadcast_tabs();
                    }
                }
                self.broadcast_settings(&updated);
                self.emit_resource_stats();
            }
            UiCommand::TerminateProcess { pid } => {
                let job_handle = self.job_handle();
                match self
                    .resource_monitor
                    .terminate_process_in_job(job_handle, pid)
                {
                    Ok(()) => {
                        self.emit_resource_stats();
                    }
                    Err(err) => {
                        eprintln!("[NavIto] TerminateProcess({pid}) rejected: {err}");
                        self.send_to_chrome(&HostEvent::ProcessTerminateError { pid, error: err });
                    }
                }
            }
            UiCommand::HibernateTab { tab_id } => {
                if self.tabs.hibernate_tab(tab_id) {
                    self.broadcast_tabs();
                    self.emit_resource_stats();
                }
            }
            UiCommand::HibernateAllInactive => {
                if self.tabs.hibernate_all_inactive() > 0 {
                    self.broadcast_tabs();
                }
                self.emit_resource_stats();
            }
            UiCommand::AllowUnsafeHost {
                host,
                target_url,
                kind,
                remember,
            } => {
                self.security_exceptions
                    .allow_host(&self.storage, &host, kind, remember);
                if security::is_allowed_navigation_scheme(&target_url)
                    && let WebViewSource::Tab(tab_id) = source
                {
                    self.redirect_tab_url(tab_id, &target_url);
                }
                let items = self.security_exceptions.list_persistent(&self.storage);
                self.send_to_active_and_chrome(&HostEvent::SecurityExceptionsUpdated { items });
            }
            UiCommand::ListSecurityExceptions => {
                let items = self.security_exceptions.list_persistent(&self.storage);
                self.send_to_source(source, &HostEvent::SecurityExceptionsUpdated { items });
            }
            UiCommand::RevokeSecurityException { host } => {
                self.security_exceptions.revoke_host(&self.storage, &host);
                let items = self.security_exceptions.list_persistent(&self.storage);
                self.send_to_source(source, &HostEvent::SecurityExceptionsUpdated { items });
            }
            UiCommand::RunDisplayAudit => {
                let main_id = self.window.id();
                self.reconcile_window_geometry(main_id);
                let report = self.run_and_log_display_audit(main_id, "manual");
                let detached_ids: Vec<WindowId> = self.detached_windows.keys().copied().collect();
                for win_id in detached_ids {
                    self.reconcile_window_geometry(win_id);
                    let _ = self.run_and_log_display_audit(win_id, "manual_detached");
                }
                let summary = display_audit::format_summary(&report);
                let issues = report
                    .issues
                    .iter()
                    .map(|i| format!("[{}] {}", i.code, i.message))
                    .collect();
                let log_path = if cfg!(debug_assertions) {
                    display_audit::audit_log_path()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let details = serde_json::to_string_pretty(&report).unwrap_or_default();
                self.send_to_source(
                    source,
                    &HostEvent::DisplayAuditReport {
                        summary,
                        passed: report.passed,
                        log_path,
                        issues,
                        details,
                    },
                );
            }
            UiCommand::GetMcpStatus => {
                self.send_mcp_status(source);
            }
            UiCommand::RegenerateMcpToken => {
                self.mcp_token = mcp::regenerate_token(&self.storage);
                self.mcp_server.revoke_all_panels();
                self.sync_mcp_server();
                self.send_mcp_status(source);
                self.emit_mcp_panel_auth(self.tabs.active_id());
            }
            UiCommand::SetMcpEnabled { enabled } => {
                let mut next = self.settings.get().clone();
                next.mcp_enabled = enabled;
                if !enabled {
                    self.mcp_server.revoke_all_panels();
                }
                let updated = self.settings.update(&self.storage, next);
                self.search
                    .set_engine(&updated.search_engine, &updated.custom_search_url);
                self.sync_mcp_server();
                self.broadcast_settings(&updated);
                self.send_mcp_status(source);
                self.emit_mcp_panel_auth(self.tabs.active_id());
            }
            UiCommand::ToggleMcpPanelAuth => {
                self.toggle_active_panel_mcp_auth();
            }
            UiCommand::SetLocalAiDrawerOpen { open } => {
                if self.ai_drawer_open != open {
                    self.ai_drawer_open = open;
                    self.reconcile_window_geometry(self.window.id());
                    self.broadcast_tile_layout();
                }
            }
            UiCommand::LocalAiListModels { provider, endpoint } => {
                crate::local_ai::spawn_list_models(provider, endpoint, self.proxy.clone());
            }
            UiCommand::LocalAiChat {
                request_id,
                prompt,
                include_page_context,
                include_selection,
            } => {
                self.handle_local_ai_chat(
                    request_id,
                    prompt,
                    include_page_context,
                    include_selection,
                );
            }
            UiCommand::CheckForUpdates => {
                updater::spawn_update_check(self.proxy.clone(), true);
            }
            UiCommand::ApplyUpdateAndRestart => {
                let staged = self
                    .staged_update_path
                    .clone()
                    .or_else(updater::find_staged_update);
                let Some(staged) = staged else {
                    let event = HostEvent::UpdateStatus {
                        state: "error".to_string(),
                        current_version: updater::CURRENT_VERSION.to_string(),
                        latest_version: None,
                        release_notes: None,
                        error: Some(
                            "No downloaded update was found in ~/.navito/updates/".to_string(),
                        ),
                        downloaded_bytes: None,
                        total_bytes: None,
                        percent: None,
                        log_path: updater::updater_log_path_string(),
                    };
                    self.last_update_status = event.clone();
                    self.emit_update_status(&event);
                    return FlowAction::Continue;
                };
                self.staged_update_path = Some(staged.clone());
                let applying_event = HostEvent::UpdateStatus {
                    state: "applying".to_string(),
                    current_version: updater::CURRENT_VERSION.to_string(),
                    latest_version: match &self.last_update_status {
                        HostEvent::UpdateStatus { latest_version, .. } => latest_version.clone(),
                        _ => None,
                    },
                    release_notes: None,
                    error: None,
                    downloaded_bytes: None,
                    total_bytes: None,
                    percent: Some(100),
                    log_path: updater::updater_log_path_string(),
                };
                self.last_update_status = applying_event.clone();
                self.emit_update_status(&applying_event);
                self.save_session();
                match updater::apply_staged_update_and_restart(&staged) {
                    Ok(true) => {
                        self.mark_clean_exit();
                        std::process::exit(0);
                    }
                    Ok(false) => {}
                    Err(err) => {
                        let event = HostEvent::UpdateStatus {
                            state: "error".to_string(),
                            current_version: updater::CURRENT_VERSION.to_string(),
                            latest_version: None,
                            release_notes: None,
                            error: Some(err),
                            downloaded_bytes: None,
                            total_bytes: None,
                            percent: None,
                            log_path: updater::updater_log_path_string(),
                        };
                        self.last_update_status = event.clone();
                        self.emit_update_status(&event);
                    }
                }
            }
            UiCommand::RestorePreviousSession => {
                self.restore_pending_session();
            }
            UiCommand::DismissSessionRestore => {
                self.pending_session_restore = None;
            }
            UiCommand::CompleteOnboarding {
                language,
                transparent_mode,
                theme_accent,
                startup_mode,
            } => {
                let mut next = self.settings.get().clone();
                next.language = language;
                next.onboarding_completed = true;
                next.transparent_mode = transparent_mode;
                next.backdrop_mode = if transparent_mode {
                    BackdropMode::FrostedAcrylic
                } else {
                    BackdropMode::Solid
                };
                next.theme_accent = theme_accent.clone();
                next.accent_color = theme_accent;
                next.newtab_bg_type = if transparent_mode {
                    BackgroundMode::Acrylic
                } else {
                    BackgroundMode::Solid
                };
                next.startup_mode = startup_mode;
                let updated = self.settings.update(&self.storage, next);
                self.search
                    .set_engine(&updated.search_engine, &updated.custom_search_url);
                self.apply_backdrop_mode_live(updated.backdrop_mode);
                self.broadcast_settings(&updated);
            }
            UiCommand::OpenDefaultBrowserSettings => {
                if let Err(err) = crate::os_integration::register_current_user() {
                    eprintln!("[NavIto] HKCU registration warning: {err}");
                }
                crate::os_integration::open_default_apps_settings();
            }
            UiCommand::OpenWindowsTransparencySettings => {
                open_windows_transparency_settings();
            }
            UiCommand::SetChromeOverlayRects { rects } => {
                let sanitized = sanitize_overlay_rects(rects);
                if sanitized != self.chrome_overlay_rects {
                    self.chrome_overlay_rects = sanitized;
                    self.reconcile_window_geometry(self.window.id());
                }
            }
            UiCommand::ToggleReaderMode => {
                let Some(active) = self.tabs.active_tab() else {
                    return FlowAction::Continue;
                };
                let tab_id = active.id;
                let url_lower = active.url.trim().to_ascii_lowercase();
                let is_http = url_lower.starts_with("http://") || url_lower.starts_with("https://");
                if is_internal_url(&active.url) || !is_http {
                    return FlowAction::Continue;
                }
                if let Some(wv) = active.webview.as_ref() {
                    let token = mcp::generate_token();
                    self.reader_mode_tokens.insert(tab_id, token.clone());
                    #[cfg(target_os = "windows")]
                    {
                        toggle_reader_mode_webview(wv, tab_id, &token, self.proxy.clone());
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        let script = build_reader_mode_toggle_js(&token);
                        let _ = wv.evaluate_script(&script);
                        let now_active = if self.reader_mode_tabs.contains(&tab_id) {
                            self.reader_mode_tabs.remove(&tab_id);
                            self.reader_mode_tokens.remove(&tab_id);
                            false
                        } else {
                            self.reader_mode_tabs.insert(tab_id);
                            true
                        };
                        self.send_to_chrome(&HostEvent::ReaderModeChanged {
                            tab_id,
                            active: now_active,
                        });
                    }
                }
            }
            UiCommand::ExitReaderMode { token } => {
                if let WebViewSource::Tab(tab_id) = source
                    && security::should_accept_reader_exit(
                        self.reader_mode_tokens.get(&tab_id).map(String::as_str),
                        &token,
                        self.tabs.active_id() == Some(tab_id),
                    )
                {
                    self.reader_mode_tabs.remove(&tab_id);
                    self.reader_mode_tokens.remove(&tab_id);
                    self.send_to_chrome(&HostEvent::ReaderModeChanged {
                        tab_id,
                        active: false,
                    });
                }
            }
            UiCommand::NewWindow => {
                let pos = self.compute_detached_position(&self.window, false);
                if let Some(win_id) = self.spawn_detached_window(APP_NEWTAB_URL, pos, target, false)
                    && let Some(detached) = self.detached_windows.get(&win_id)
                {
                    detached.window.set_visible(true);
                    detached.window.set_focus();
                }
            }
            UiCommand::ListWorkspaceSnapshots => {
                self.emit_workspace_snapshots();
            }
            UiCommand::SaveWorkspaceSnapshot { name } => {
                let result = (|| -> Result<(), String> {
                    let (snapshot, tab_count) = self.tabs.capture_workspace_snapshot()?;
                    let fallback_idx = self
                        .storage
                        .list_workspace_snapshots()
                        .map(|items| items.len() + 1)
                        .unwrap_or(1);
                    let safe_name =
                        security::sanitize_snapshot_name(name.as_deref(), fallback_idx);
                    let layout_json = serde_json::to_string(&snapshot)
                        .map_err(|e| format!("Failed to serialize snapshot: {e}"))?;
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    let nonce = mcp::generate_token();
                    let short: String = nonce.chars().take(8).collect();
                    let id = format!("ws-{ts}-{short}");
                    self.storage
                        .save_workspace_snapshot(&id, &safe_name, &layout_json, tab_count)
                        .map_err(|e| format!("Failed to save snapshot: {e}"))?;
                    Ok(())
                })();
                match result {
                    Ok(()) => {
                        self.emit_workspace_snapshots();
                        self.mark_sync_dirty();
                    }
                    Err(error) => {
                        eprintln!("[NavIto] Save workspace snapshot error: {error}");
                        self.send_to_chrome(&HostEvent::WorkspaceSnapshotError { error });
                    }
                }
            }
            UiCommand::RestoreWorkspaceSnapshot { id } => {
                if let Err(error) = self.restore_workspace_snapshot(&id) {
                    eprintln!("[NavIto] Restore workspace snapshot error ({id}): {error}");
                    self.send_to_chrome(&HostEvent::WorkspaceSnapshotError { error });
                }
            }
            UiCommand::DeleteWorkspaceSnapshot { id } => {
                match self.storage.delete_workspace_snapshot(&id) {
                    Ok(_) => {
                        self.emit_workspace_snapshots();
                        self.mark_sync_dirty();
                    }
                    Err(err) => {
                        let error = format!("Failed to delete snapshot: {err}");
                        eprintln!("[NavIto] {error}");
                        self.send_to_chrome(&HostEvent::WorkspaceSnapshotError { error });
                    }
                }
            }
            UiCommand::FocusActiveTab => {
                self.tabs.focus_active();
            }
            UiCommand::OpenPeek { url } => {
                self.open_peek(&url);
            }
            UiCommand::ClosePeek => {
                self.close_peek(true);
            }
            UiCommand::PromotePeekToTab => {
                if let Some(url) = self.close_peek(false)
                    && security::is_allowed_peek_url(&url)
                    && self.create_tab(&url).is_ok()
                {
                    self.broadcast_tabs();
                    self.save_session();
                }
            }
            UiCommand::PromotePeekToSplit => {
                if let Some(url) = self.close_peek(false)
                    && security::is_allowed_peek_url(&url)
                    && self.split_active_tab(SplitDir::Horizontal, &url).is_ok()
                {
                    self.reconcile_window_geometry(self.window.id());
                    self.broadcast_tabs();
                    self.broadcast_tile_layout();
                    self.save_session();
                }
            }
            UiCommand::CopyPeekCleanUrl => {
                self.copy_peek_clean_url();
            }
            UiCommand::CaptureScreenshot => {
                self.trigger_screenshot_for_window(self.window.id());
            }
            UiCommand::CopyPendingScreenshot => {
                self.copy_pending_screenshot_for_window(self.window.id());
            }
            UiCommand::SavePendingScreenshot => {
                self.save_pending_screenshot_for_window(self.window.id());
            }
            UiCommand::DismissPendingScreenshot => {
                self.dismiss_pending_screenshot_for_window(self.window.id());
            }
            UiCommand::GetProfileState => {
                self.send_to_source(source, &self.build_profile_state_event());
            }
            UiCommand::UpdateProfile {
                display_name,
                primary_email,
                ring_mode,
            } => {
                self.handle_update_profile(&display_name, &primary_email, &ring_mode);
            }
            UiCommand::PickLocalAvatar => {
                self.handle_pick_local_avatar();
            }
            UiCommand::UpsertLinkedAccount { account } => {
                self.handle_upsert_linked_account(account);
            }
            UiCommand::DeleteLinkedAccount { id } => {
                self.handle_delete_linked_account(&id);
            }
            UiCommand::OpenLinkedAccount { id } => {
                self.handle_open_linked_account(&id);
            }
            UiCommand::SaveGoogleOAuthConfig {
                client_id,
                client_secret,
            } => {
                self.handle_save_google_oauth_config(&client_id, &client_secret);
            }
            UiCommand::SignInGoogle => {
                self.handle_sign_in_google();
            }
            UiCommand::SignOutGoogle => {
                self.handle_sign_out_google();
            }
            UiCommand::SyncNowGoogle => {
                self.handle_sync_now_google();
            }
            UiCommand::OpenSettingsSection { section } => {
                self.handle_open_settings_section(&section);
            }
        }

        FlowAction::Continue
    }

    // --- Ejecución centralizada de atajos y foco ---

    fn close_main_window(&mut self) -> FlowAction {
        self.peek = None;
        self.pending_screenshot = None;
        if self.resource_monitor_open {
            self.resource_monitor_open = false;
            win32_clear_webview_region(&self.chrome_ui);
            self.send_ui_signal("CloseResourceMonitor");
        }
        if self.detached_windows.is_empty() {
            cancel_all_pending_fts_captures();
            self.save_last_closed_session_from_open_tabs();
            self.close_all_popups();
            return FlowAction::Exit;
        }
        self.close_popups_for_main_window();
        self.window.set_visible(false);
        self.main_window_hidden = true;
        if let Some(detached) = self.detached_windows.values().next() {
            detached.window.set_focus();
        }
        FlowAction::Continue
    }

    pub fn handle_host_key_pressed(
        &mut self,
        window_id: WindowId,
        key: tao::keyboard::KeyCode,
        target: &EventLoopWindowTarget<AppEvent>,
    ) {
        use tao::keyboard::KeyCode;

        #[cfg(target_os = "windows")]
        let (ctrl, shift) = {
            unsafe extern "system" {
                fn GetKeyState(n_virt_key: i32) -> i16;
            }
            unsafe {
                (
                    (GetKeyState(0x11) as u16 & 0x8000) != 0,
                    (GetKeyState(0x10) as u16 & 0x8000) != 0,
                )
            }
        };
        #[cfg(not(target_os = "windows"))]
        let (ctrl, shift) = (false, false);

        let action = match key {
            KeyCode::F12 => Some(shortcuts::ShortcutAction::ToggleDevTools),
            KeyCode::KeyT if ctrl && shift => Some(shortcuts::ShortcutAction::ReopenClosedTab),
            KeyCode::KeyT if ctrl => Some(shortcuts::ShortcutAction::NewTab),
            KeyCode::KeyW if ctrl => Some(shortcuts::ShortcutAction::CloseActiveTab),
            KeyCode::KeyL if ctrl => Some(shortcuts::ShortcutAction::FocusOmnibox),
            _ => None,
        };
        let Some(action) = action else {
            return;
        };
        if window_id == self.window.id() {
            let _ = self.execute_shortcut_action(action, target);
        } else {
            let _ = self.execute_detached_shortcut_action(window_id, action, target);
        }
    }

    fn execute_shortcut_action(
        &mut self,
        action: shortcuts::ShortcutAction,
        target: &EventLoopWindowTarget<AppEvent>,
    ) -> FlowAction {
        let now = std::time::Instant::now();
        if let Some((last_action, last_at)) = self.last_shortcut_at
            && last_action == action
            && now.duration_since(last_at) < std::time::Duration::from_millis(60)
        {
            return FlowAction::Continue;
        }
        self.last_shortcut_at = Some((action, now));

        match action {
            shortcuts::ShortcutAction::NewTab => {
                let created_id = match self.create_tab(APP_NEWTAB_URL) {
                    Ok(tab_id) => Some(tab_id),
                    Err(err) => {
                        eprintln!("Failed to create new tab: {err}");
                        None
                    }
                };
                self.broadcast_tabs();
                if let Some(tab_id) = created_id {
                    self.send_to_chrome(&HostEvent::UrlChanged {
                        tab_id,
                        url: APP_NEWTAB_URL.to_string(),
                        title: "New Tab".to_string(),
                        is_transparent: true,
                    });
                    let main_id = self.window.id();
                    self.pending_omnibox_focus.insert(main_id, tab_id);
                    let _ = self.chrome_ui.focus();
                    self.send_ui_signal("FocusOmnibox");
                }
                self.save_session();
            }
            shortcuts::ShortcutAction::CloseActiveTab => {
                if let Some(active_id) = self.tabs.active_id() {
                    if self.tabs.is_tab_pinned(active_id) {
                        return FlowAction::Continue;
                    }
                    let area = self.current_content_area();
                    if self.tabs.close_tab(active_id, area).is_some() {
                        cancel_pending_fts_capture_for_tab(active_id);
                        self.shields.remove_tab_count(active_id);
                        if self.tabs.is_empty() {
                            return self.close_main_window();
                        }
                        let phys_area = PhysRect {
                            x: area.0.round() as i32,
                            y: area.1.round() as i32,
                            width: area.2.max(0.0).round() as u32,
                            height: area.3.max(0.0).round() as u32,
                        };
                        let visible_ids: Vec<TabId> = self
                            .tabs
                            .visible_tab_rects(phys_area)
                            .into_iter()
                            .map(|(tid, _)| tid)
                            .collect();
                        for vis_id in visible_ids {
                            self.ensure_tab_webview_loaded(vis_id);
                            self.resume_and_cancel_suspend(vis_id);
                        }
                        self.tabs.focus_active();
                        if let Some(active) = self.tabs.active_tab() {
                            self.send_to_chrome(&HostEvent::UrlChanged {
                                tab_id: active.id,
                                url: active.url.clone(),
                                title: active.title.clone(),
                                is_transparent: active.is_transparent,
                            });
                            self.emit_adblock_stats(active.id, &active.url);
                        }
                        self.broadcast_tile_layout();
                        self.broadcast_tabs();
                        self.broadcast_tile_layout();
                        self.save_session();
                    }
                }
            }
            shortcuts::ShortcutAction::ReopenClosedTab => {
                if let Some(entry) = self.tabs.pop_closed_tab() {
                    let _ = self.create_tab(&entry.url);
                    self.tabs.focus_active();
                    self.broadcast_tabs();
                    self.save_session();
                } else if let Ok(urls) = self.storage.take_last_closed_session()
                    && !urls.is_empty()
                {
                    let initial_newtab_id = {
                        let mut iter = self.tabs.all_tabs();
                        match (iter.next(), iter.next()) {
                            (Some(only), None) if is_newtab_url(&only.url) => Some(only.id),
                            _ => None,
                        }
                    };
                    let mut opened_any = false;
                    for url in urls {
                        if self.create_tab(&url).is_ok() {
                            opened_any = true;
                        }
                    }
                    if opened_any {
                        if let Some(old_id) = initial_newtab_id {
                            let area = self.current_content_area();
                            let _ = self.tabs.close_tab(old_id, area);
                            cancel_pending_fts_capture_for_tab(old_id);
                            self.shields.remove_tab_count(old_id);
                        }
                        self.tabs.focus_active();
                        if let Some(active) = self.tabs.active_tab() {
                            self.send_to_chrome(&HostEvent::UrlChanged {
                                tab_id: active.id,
                                url: active.url.clone(),
                                title: active.title.clone(),
                                is_transparent: active.is_transparent,
                            });
                            self.emit_adblock_stats(active.id, &active.url);
                        }
                        self.broadcast_tabs();
                        self.broadcast_tile_layout();
                        self.save_session();
                        self.reconcile_window_geometry(self.window.id());
                    }
                }
            }
            shortcuts::ShortcutAction::NextTab => {
                if let Some(target_id) = self.tabs.cycle_tab_id(1) {
                    self.activate_tab_with_focus(target_id);
                }
            }
            shortcuts::ShortcutAction::PrevTab => {
                if let Some(target_id) = self.tabs.cycle_tab_id(-1) {
                    self.activate_tab_with_focus(target_id);
                }
            }
            shortcuts::ShortcutAction::SwitchTabIndex(index) => {
                if let Some(target_id) = self.tabs.tab_id_at_index(index) {
                    self.activate_tab_with_focus(target_id);
                }
            }
            shortcuts::ShortcutAction::FocusOmnibox => {
                let _ = self.chrome_ui.focus();
                self.send_ui_signal("FocusOmnibox");
            }
            shortcuts::ShortcutAction::OpenFind => {
                let _ = self.chrome_ui.focus();
                self.send_ui_signal("OpenFind");
            }
            shortcuts::ShortcutAction::OpenCommandPalette => {
                let _ = self.chrome_ui.focus();
                self.send_ui_signal("OpenCommandPalette");
            }
            shortcuts::ShortcutAction::Reload => {
                self.reload_active_tab(false);
            }
            shortcuts::ShortcutAction::HardReload => {
                self.reload_active_tab(true);
            }
            shortcuts::ShortcutAction::StopLoading => {
                if let Some(tab) = self.tabs.active_tab() {
                    if let Some(wv) = tab.webview.as_ref() {
                        stop_webview_loading(wv);
                    }
                    self.send_to_chrome(&HostEvent::TabLoadingChanged {
                        tab_id: tab.id,
                        is_loading: false,
                    });
                }
            }
            shortcuts::ShortcutAction::Back => {
                if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                    if let Err(err) = wv.go_back() {
                        eprintln!("[NavIto] Back navigation error: {err}");
                    }
                    move_webview_focus_programmatic(wv);
                }
            }
            shortcuts::ShortcutAction::Forward => {
                if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                    if let Err(err) = wv.go_forward() {
                        eprintln!("[NavIto] Forward navigation error: {err}");
                    }
                    move_webview_focus_programmatic(wv);
                }
            }
            shortcuts::ShortcutAction::ZoomIn => {
                self.apply_active_zoom_delta(0.1);
            }
            shortcuts::ShortcutAction::ZoomOut => {
                self.apply_active_zoom_delta(-0.1);
            }
            shortcuts::ShortcutAction::ResetZoom => {
                if let Some(active) = self.tabs.active_tab() {
                    let active_id = active.id;
                    let domain = adblock_engine::extract_domain(&active.url);
                    let internal = is_internal_url(&active.url);
                    if let Some(wv) = active.webview.as_ref() {
                        let _ = wv.zoom(1.0);
                    }
                    self.tabs.set_zoom(active_id, 1.0);
                    if !internal {
                        let _ = self.storage.set_domain_zoom(&domain, 1.0);
                    }
                    self.send_to_chrome(&HostEvent::ZoomChanged {
                        domain,
                        factor: 1.0,
                        percent: 100,
                    });
                }
            }
            shortcuts::ShortcutAction::ExitFullscreen => {
                if self.is_fullscreen {
                    self.set_video_fullscreen(false);
                }
            }
            shortcuts::ShortcutAction::NewIncognitoWindow => {
                self.open_incognito_window(target);
            }
            shortcuts::ShortcutAction::ToggleDevTools => {
                if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                    toggle_webview_devtools(wv);
                }
            }
            shortcuts::ShortcutAction::ToggleAlwaysOnTop => {
                self.is_always_on_top = !self.is_always_on_top;
                self.window.set_always_on_top(self.is_always_on_top);
                self.send_to_chrome(&HostEvent::WindowModeChanged {
                    is_incognito: false,
                    always_on_top: self.is_always_on_top,
                });
            }
            shortcuts::ShortcutAction::ToggleBookmarksBar => {
                self.toggle_bookmarks_bar();
            }
            shortcuts::ShortcutAction::OpenResourceMonitor => {
                self.toggle_resource_monitor();
            }
            shortcuts::ShortcutAction::CopyCleanUrl => {
                self.copy_active_clean_url();
            }
            shortcuts::ShortcutAction::CaptureScreenshot => {
                self.trigger_screenshot_for_window(self.window.id());
            }
            shortcuts::ShortcutAction::ToggleStickyNotes => {
                self.send_to_chrome(&HostEvent::ToggleStickyNotes);
            }
            shortcuts::ShortcutAction::ToggleSiteControl => {
                self.send_to_chrome(&HostEvent::ToggleSiteControl);
            }
            shortcuts::ShortcutAction::ToggleMcpPanel => {
                self.toggle_active_panel_mcp_auth();
            }
            shortcuts::ShortcutAction::ToggleLocalAi => {
                self.ai_drawer_open = !self.ai_drawer_open;
                self.reconcile_window_geometry(self.window.id());
                self.broadcast_tile_layout();
                self.send_to_chrome(&HostEvent::ToggleLocalAiDrawer);
            }
        }
        FlowAction::Continue
    }

    fn open_peek(&mut self, raw_url: &str) {
        if !security::is_allowed_peek_url(raw_url) || self.is_fullscreen {
            return;
        }
        let _ = self.close_peek(false);
        let url = raw_url.trim().to_string();
        let domain = adblock_engine::extract_domain(&url);
        let title = if domain.is_empty() {
            url.clone()
        } else {
            domain.clone()
        };
        let (snap, _size, scale) = self.snapshot_for_window(&self.window, self.is_fullscreen);
        let layout = compute_peek_layout(snap.content, scale);
        let backdrop_logical = phys_to_logical_overlay_rect(layout.backdrop, scale);
        let header_logical = phys_to_logical_overlay_rect(layout.header, scale);
        let bounds = layout.webview.to_wry_rect();
        let window_id = self.window.id();
        let ipc_proxy = self.proxy.clone();

        #[allow(unused_mut)]
        let mut builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(bounds)
            .with_transparent(false)
            .with_background_color((15, 17, 23, 255))
            .with_devtools(false)
            .with_initialization_script(PEEK_ESCAPE_JS)
            .with_initialization_script(adblock_engine::YOUTUBE_ADBLOCK_JS)
            .with_ipc_handler(move |request| {
                if let Ok(UiCommand::ClosePeek) = UiCommand::parse(request.body()) {
                    let _ = ipc_proxy.send_event(AppEvent::PeekCloseRequested { window_id });
                }
            })
            .with_navigation_handler(|nav_url| security::is_allowed_peek_url(&nav_url))
            .with_url(&url);

        #[cfg(target_os = "windows")]
        if let Some(ref args) = self.shared_browser_args {
            builder = builder.with_additional_browser_args(args.clone());
        }

        let webview = match build_child_webview(
            builder,
            &self.window,
            #[cfg(target_os = "linux")]
            &self.fixed_container,
        ) {
            Ok(wv) => wv,
            Err(err) => {
                eprintln!("[NavIto] Failed to create Peek webview: {err}");
                return;
            }
        };

        self.peek = Some(PeekState {
            webview,
            url: url.clone(),
            domain: domain.clone(),
            title: title.clone(),
            last_logical_rects: Some((backdrop_logical, header_logical)),
        });
        self.send_to_chrome(&HostEvent::PeekStateChanged {
            open: true,
            url,
            domain,
            title,
            backdrop: Some(backdrop_logical),
            header: Some(header_logical),
        });
        self.reconcile_window_geometry(window_id);
        if let Some(peek) = self.peek.as_ref() {
            move_webview_focus_programmatic(&peek.webview);
        }
    }

    fn close_peek(&mut self, restore_focus: bool) -> Option<String> {
        let state = self.peek.take()?;
        let url = state.url;
        drop(state.webview);
        self.send_to_chrome(&HostEvent::PeekStateChanged {
            open: false,
            url: String::new(),
            domain: String::new(),
            title: String::new(),
            backdrop: None,
            header: None,
        });
        self.reconcile_window_geometry(self.window.id());
        if restore_focus {
            self.tabs.focus_active();
            if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                move_webview_focus_programmatic(wv);
            }
        }
        Some(url)
    }

    fn copy_peek_clean_url(&self) {
        let Some(peek) = self.peek.as_ref() else {
            return;
        };
        let clean = security::strip_tracking_params(&peek.url);
        match copy_text_to_clipboard(&clean) {
            Ok(()) => {
                self.send_to_chrome(&HostEvent::CleanUrlCopied { url: clean });
            }
            Err(err) => {
                eprintln!("[NavIto] Clipboard copy failed: {err}");
            }
        }
    }

    fn send_screenshot_event(&self, window_id: WindowId, event: &HostEvent) {
        if window_id == self.window.id() {
            self.send_to_chrome(event);
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            send_event_to_webview(&detached.chrome_ui, event);
        }
    }

    fn clear_pending_screenshot_for_window(&mut self, window_id: WindowId) {
        if self
            .pending_screenshot
            .as_ref()
            .is_some_and(|p| p.window_id == window_id)
        {
            self.pending_screenshot = None;
        }
    }

    fn copy_pending_screenshot_for_window(&self, window_id: WindowId) {
        let result = match self
            .pending_screenshot
            .as_ref()
            .filter(|p| p.window_id == window_id)
        {
            Some(pending) => crate::screenshot::copy_png_to_clipboard(&pending.captured.png_bytes),
            None => Err("No screenshot available".to_string()),
        };
        match result {
            Ok(()) => {
                self.send_screenshot_event(
                    window_id,
                    &HostEvent::ScreenshotActionResult {
                        action: "copy".to_string(),
                        ok: true,
                        message: String::new(),
                    },
                );
            }
            Err(message) => {
                eprintln!("[NavIto] Screenshot clipboard copy failed: {message}");
                self.send_screenshot_event(
                    window_id,
                    &HostEvent::ScreenshotActionResult {
                        action: "copy".to_string(),
                        ok: false,
                        message,
                    },
                );
            }
        }
    }

    fn save_pending_screenshot_for_window(&self, window_id: WindowId) {
        let Some(pending) = self
            .pending_screenshot
            .as_ref()
            .filter(|p| p.window_id == window_id)
        else {
            self.send_screenshot_event(
                window_id,
                &HostEvent::ScreenshotActionResult {
                    action: "save".to_string(),
                    ok: false,
                    message: "No screenshot available".to_string(),
                },
            );
            return;
        };
        let png_bytes = pending.captured.png_bytes.clone();
        let filename = pending.filename.clone();
        let dir = crate::screenshot::default_screenshots_dir();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new()
                .add_filter("PNG Image", &["png"])
                .set_file_name(&filename);
            if std::fs::create_dir_all(&dir).is_ok() {
                dialog = dialog.set_directory(&dir);
            }
            let Some(mut path) = dialog.save_file() else {
                let _ = proxy.send_event(AppEvent::ScreenshotSaveCancelled { window_id });
                return;
            };
            if path.extension().is_none() {
                path.set_extension("png");
            }
            let result = crate::screenshot::save_png_bytes(&path, &png_bytes)
                .map(|()| path.display().to_string());
            let _ = proxy.send_event(AppEvent::ScreenshotSaved { window_id, result });
        });
    }

    fn dismiss_pending_screenshot_for_window(&mut self, window_id: WindowId) {
        self.clear_pending_screenshot_for_window(window_id);
    }

    fn trigger_screenshot_for_window(&self, window_id: WindowId) {
        let target_tab = if window_id == self.window.id() {
            self.tabs
                .active_tab()
                .and_then(|t| t.webview.as_ref().map(|wv| (wv, t.url.clone())))
        } else {
            self.detached_windows
                .get(&window_id)
                .and_then(|d| d.tabs.active_tab())
                .and_then(|t| t.webview.as_ref().map(|wv| (wv, t.url.clone())))
        };
        let Some((webview, tab_url)) = target_tab else {
            self.send_screenshot_event(
                window_id,
                &HostEvent::ScreenshotActionResult {
                    action: "capture".to_string(),
                    ok: false,
                    message: "No active page to capture".to_string(),
                },
            );
            return;
        };
        let domain = {
            let extracted = adblock_engine::extract_domain(&tab_url);
            if extracted.is_empty() {
                "page".to_string()
            } else {
                extracted
            }
        };
        if let Err(message) =
            crate::screenshot::capture_webview_png(webview, window_id, domain, self.proxy.clone())
        {
            eprintln!("[NavIto] Screenshot capture failed: {message}");
            self.send_screenshot_event(
                window_id,
                &HostEvent::ScreenshotActionResult {
                    action: "capture".to_string(),
                    ok: false,
                    message,
                },
            );
        }
    }

    fn copy_active_clean_url(&self) {
        let Some(active) = self.tabs.active_tab() else {
            return;
        };
        let clean = security::strip_tracking_params(&active.url);
        match copy_text_to_clipboard(&clean) {
            Ok(()) => {
                self.send_to_chrome(&HostEvent::CleanUrlCopied { url: clean });
            }
            Err(err) => {
                eprintln!("[NavIto] Clipboard copy failed: {err}");
            }
        }
    }

    fn sync_mcp_server(&mut self) {
        let cfg = self.settings.get();
        if let Err(err) = self.mcp_server.sync(
            cfg.mcp_enabled,
            cfg.mcp_port,
            cfg.mcp_allow_interactions,
            self.mcp_token.clone(),
            self.proxy.clone(),
        ) {
            self.send_to_active_and_chrome(&HostEvent::PasswordError { error: err });
        }
    }

    fn send_mcp_status(&self, source: WebViewSource) {
        let cfg = self.settings.get();
        self.send_to_source(
            source,
            &HostEvent::McpStatusUpdated {
                enabled: cfg.mcp_enabled,
                allow_interactions: cfg.mcp_allow_interactions,
                port: cfg.mcp_port,
                token: self.mcp_token.clone(),
            },
        );
    }

    fn emit_mcp_panel_auth(&self, tab_id: Option<TabId>) {
        let authorized = tab_id
            .and_then(|id| self.tabs.get(id))
            .is_some_and(|tab| self.mcp_server.is_panel_authorized(tab.id, &tab.url, false));
        self.send_to_chrome(&HostEvent::McpPanelAuthChanged {
            tab_id,
            authorized,
            count: self.mcp_server.authorized_count(),
            is_incognito: false,
            error: None,
        });
    }

    fn toggle_active_panel_mcp_auth(&mut self) {
        if !self.settings.get().mcp_enabled {
            self.send_to_chrome(&HostEvent::McpPanelAuthChanged {
                tab_id: self.tabs.active_id(),
                authorized: false,
                count: self.mcp_server.authorized_count(),
                is_incognito: false,
                error: Some("Enable local MCP server in Settings -> Security first".to_string()),
            });
            return;
        }
        let Some(active) = self.tabs.active_tab() else {
            return;
        };
        let tab_id = active.id;
        let url = active.url.clone();
        match self.mcp_server.toggle_panel_auth(tab_id, &url, false) {
            Ok(authorized) => {
                self.send_to_chrome(&HostEvent::McpPanelAuthChanged {
                    tab_id: Some(tab_id),
                    authorized,
                    count: self.mcp_server.authorized_count(),
                    is_incognito: false,
                    error: None,
                });
            }
            Err(err) => {
                self.send_to_chrome(&HostEvent::McpPanelAuthChanged {
                    tab_id: Some(tab_id),
                    authorized: false,
                    count: self.mcp_server.authorized_count(),
                    is_incognito: false,
                    error: Some(err),
                });
            }
        }
    }

    fn handle_local_ai_chat(
        &self,
        request_id: u64,
        prompt: String,
        include_page_context: bool,
        include_selection: bool,
    ) {
        let cfg = self.settings.get();
        if !cfg.ai_enabled {
            self.send_to_chrome(&HostEvent::LocalAiReply {
                request_id,
                ok: false,
                reply: String::new(),
                error: Some("Enable Local AI in Settings -> Local AI first".to_string()),
            });
            return;
        }
        let trimmed_prompt = prompt.trim();
        if trimmed_prompt.is_empty() {
            return;
        }
        let wants_context = include_page_context || include_selection;
        if wants_context
            && let Some(active) = self.tabs.active_tab()
            && !is_internal_url(&active.url)
            && let Some(wv) = active.webview.as_ref()
        {
            let script = crate::local_ai::extract_ai_context_script(
                include_page_context,
                include_selection,
                crate::local_ai::MAX_CONTEXT_CHARS,
            );
            execute_script_for_local_ai(
                wv,
                &script,
                request_id,
                trimmed_prompt.to_string(),
                self.proxy.clone(),
            );
            return;
        }
        crate::local_ai::spawn_chat(
            request_id,
            cfg.ai_provider.clone(),
            cfg.ai_endpoint.clone(),
            cfg.ai_model.clone(),
            String::new(),
            trimmed_prompt.to_string(),
            self.proxy.clone(),
        );
    }

    fn handle_mcp_request(
        &mut self,
        request: McpCommand,
        response: std::sync::mpsc::Sender<McpReply>,
    ) {
        if !self.settings.get().mcp_enabled {
            let _ = response.send(McpReply::Err("MCP server is disabled".to_string()));
            return;
        }
        match request {
            McpCommand::ListAuthorizedPanels => {
                let tabs = mcp::filter_mcp_tabs(self.tabs.all_tabs().filter_map(|t| {
                    if self.mcp_server.is_panel_authorized(t.id, &t.url, false) {
                        Some((t.id, t.title.clone(), t.url.clone(), false))
                    } else {
                        None
                    }
                }));
                let _ = response.send(McpReply::Ok(serde_json::json!({ "panels": tabs })));
            }
            McpCommand::ListTabs => {
                let tabs = mcp::filter_mcp_tabs(self.tabs.all_tabs().filter_map(|t| {
                    if self.mcp_server.is_panel_authorized(t.id, &t.url, false) {
                        Some((t.id, t.title.clone(), t.url.clone(), false))
                    } else {
                        None
                    }
                }));
                let _ = response.send(McpReply::Ok(serde_json::json!({ "tabs": tabs })));
            }
            McpCommand::OpenTab { url } => {
                let Ok(valid_url) = mcp::validate_mcp_web_url(&url) else {
                    let _ = response.send(McpReply::Err(
                        "Solo se permiten URLs con esquema http:// o https://".to_string(),
                    ));
                    return;
                };
                let target_url = security::upgrade_to_https_if_needed(
                    &valid_url,
                    self.settings.get().https_only_mode,
                )
                .unwrap_or(valid_url);
                match self.create_tab(&target_url) {
                    Ok(tab_id) => {
                        let _ = response.send(McpReply::Ok(
                            serde_json::json!({ "tab_id": tab_id, "url": target_url }),
                        ));
                    }
                    Err(err) => {
                        let _ = response.send(McpReply::Err(format!("Failed to open tab: {err}")));
                    }
                }
            }
            McpCommand::Navigate { tab_id, url } => {
                let Ok(valid_url) = mcp::validate_mcp_web_url(&url) else {
                    let _ = response.send(McpReply::Err(
                        "Only http:// or https:// URLs are allowed".to_string(),
                    ));
                    return;
                };
                let Some(tab) = self.tabs.get(tab_id) else {
                    let _ = response.send(McpReply::Err("Tab not found".to_string()));
                    return;
                };
                if !mcp::is_tab_accessible_to_mcp(&tab.url, false) {
                    let _ = response.send(McpReply::Err(
                        "Controlling internal or incognito tabs is not allowed".to_string(),
                    ));
                    return;
                }
                let target_url = security::upgrade_to_https_if_needed(
                    &valid_url,
                    self.settings.get().https_only_mode,
                )
                .unwrap_or(valid_url);
                self.redirect_tab_url(tab_id, &target_url);
                let _ = response.send(McpReply::Ok(
                    serde_json::json!({ "tab_id": tab_id, "url": target_url }),
                ));
            }
            McpCommand::GetPageContent { tab_id, max_chars } => {
                let Some(tab) = self.tabs.get(tab_id) else {
                    let _ = response.send(McpReply::Err("Tab not found".to_string()));
                    return;
                };
                if !self.mcp_server.is_panel_authorized(tab_id, &tab.url, false) {
                    let _ = response.send(McpReply::Err(
                        "Panel is not authorized for MCP (press Alt+A on the panel to authorize)"
                            .to_string(),
                    ));
                    return;
                }
                let Some(wv) = tab.webview.as_ref() else {
                    let _ = response.send(McpReply::Err("Tab is hibernated".to_string()));
                    return;
                };
                let script = mcp::extract_content_script(max_chars);
                execute_script_for_mcp(wv, &script, response);
            }
            McpCommand::GetPanelSelection { tab_id, max_chars } => {
                let Some(tab) = self.tabs.get(tab_id) else {
                    let _ = response.send(McpReply::Err("Tab not found".to_string()));
                    return;
                };
                if !self.mcp_server.is_panel_authorized(tab_id, &tab.url, false) {
                    let _ = response.send(McpReply::Err(
                        "Panel is not authorized for MCP (press Alt+A on the panel to authorize)"
                            .to_string(),
                    ));
                    return;
                }
                let Some(wv) = tab.webview.as_ref() else {
                    let _ = response.send(McpReply::Err("Tab is hibernated".to_string()));
                    return;
                };
                let script = mcp::extract_selection_script(max_chars);
                execute_script_for_mcp(wv, &script, response);
            }
            McpCommand::Click { tab_id, selector } => {
                if !self.settings.get().mcp_allow_interactions {
                    let _ = response.send(McpReply::Err("Read-only mode is active".to_string()));
                    return;
                }
                let Some(tab) = self.tabs.get(tab_id) else {
                    let _ = response.send(McpReply::Err("Tab not found".to_string()));
                    return;
                };
                if !self.mcp_server.is_panel_authorized(tab_id, &tab.url, false) {
                    let _ = response.send(McpReply::Err(
                        "Panel is not authorized for MCP".to_string(),
                    ));
                    return;
                }
                let Some(wv) = tab.webview.as_ref() else {
                    let _ = response.send(McpReply::Err("Tab is hibernated".to_string()));
                    return;
                };
                let script = mcp::click_element_script(&selector);
                execute_script_for_mcp(wv, &script, response);
            }
            McpCommand::Type {
                tab_id,
                selector,
                text,
            } => {
                if !self.settings.get().mcp_allow_interactions {
                    let _ = response.send(McpReply::Err("Read-only mode is active".to_string()));
                    return;
                }
                let Some(tab) = self.tabs.get(tab_id) else {
                    let _ = response.send(McpReply::Err("Tab not found".to_string()));
                    return;
                };
                if !self.mcp_server.is_panel_authorized(tab_id, &tab.url, false) {
                    let _ = response.send(McpReply::Err(
                        "Panel is not authorized for MCP".to_string(),
                    ));
                    return;
                }
                let Some(wv) = tab.webview.as_ref() else {
                    let _ = response.send(McpReply::Err("Tab is hibernated".to_string()));
                    return;
                };
                let script = mcp::type_element_script(&selector, &text);
                execute_script_for_mcp(wv, &script, response);
            }
            McpCommand::CloseTab { tab_id } => {
                let Some(tab) = self.tabs.get(tab_id) else {
                    let _ = response.send(McpReply::Err("Tab not found".to_string()));
                    return;
                };
                if tab.pinned {
                    let _ = response.send(McpReply::Err(
                        "Pinned tabs cannot be closed via MCP".to_string(),
                    ));
                    return;
                }
                if !self.mcp_server.is_panel_authorized(tab_id, &tab.url, false) {
                    let _ = response.send(McpReply::Err(
                        "Panel is not authorized for MCP".to_string(),
                    ));
                    return;
                }
                let area = self.current_content_area();
                let closed = self.tabs.close_tab(tab_id, area).is_some();
                if closed {
                    self.mcp_server.revoke_panel(tab_id);
                    cancel_pending_fts_capture_for_tab(tab_id);
                    self.shields.remove_tab_count(tab_id);
                    if self.tabs.is_empty() {
                        let _ = self.create_tab(APP_NEWTAB_URL);
                    }
                    self.broadcast_tile_layout();
                    self.broadcast_tabs();
                    self.save_session();
                }
                let _ = response.send(McpReply::Ok(
                    serde_json::json!({ "closed": closed, "tab_id": tab_id }),
                ));
            }
        }
    }

    fn redirect_tab_url(&self, tab_id: TabId, url: &str) {
        let load = platform_load_url(url);
        if let Some(tab) = self.tabs.get(tab_id) {
            if let Some(wv) = tab.webview.as_ref() {
                let _ = wv.load_url(&load);
            }
            return;
        }
        for detached in self.detached_windows.values() {
            if let Some(tab) = detached.tabs.get(tab_id) {
                if let Some(wv) = tab.webview.as_ref() {
                    let _ = wv.load_url(&load);
                }
                return;
            }
        }
    }

    fn reload_active_tab(&self, ignore_cache: bool) {
        let Some(tab) = self.tabs.active_tab() else {
            return;
        };
        let Some(wv) = tab.webview.as_ref() else {
            return;
        };
        if is_internal_url(&tab.url) {
            let _ = wv.load_url(&platform_load_url(&tab.url));
            return;
        }
        if ignore_cache {
            hard_reload_webview(wv);
        } else {
            let _ = wv.reload();
        }
    }

    fn apply_active_zoom_delta(&mut self, delta: f64) {
        if let Some(active) = self.tabs.active_tab() {
            let active_id = active.id;
            let domain = adblock_engine::extract_domain(&active.url);
            let internal = is_internal_url(&active.url);
            let next = security::validate_zoom_factor(active.zoom_factor + delta);
            if let Some(wv) = active.webview.as_ref() {
                let _ = wv.zoom(next);
            }
            self.tabs.set_zoom(active_id, next);
            if !internal {
                let _ = self.storage.set_domain_zoom(&domain, next);
            }
            self.send_to_chrome(&HostEvent::ZoomChanged {
                domain,
                factor: next,
                percent: (next * 100.0).round() as u32,
            });
        }
    }

    fn toggle_resource_monitor(&mut self) {
        self.resource_monitor_open = !self.resource_monitor_open;
        self.reconcile_window_geometry(self.window.id());
        if self.resource_monitor_open {
            self.emit_resource_stats();
            self.send_to_chrome(&HostEvent::OpenResourceMonitor);
        } else {
            self.send_ui_signal("CloseResourceMonitor");
        }
    }

    fn activate_tab_with_focus(&mut self, target_id: TabId) {
        self.ensure_tab_webview_loaded(target_id);
        let bounds = self.current_content_rect();
        if self.tabs.switch_to(target_id, bounds).is_some() {
            self.resume_and_cancel_suspend(target_id);
            self.tabs.focus_active();
            if let Some(tab) = self.tabs.get(target_id) {
                self.send_to_chrome(&HostEvent::UrlChanged {
                    tab_id: tab.id,
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    is_transparent: tab.is_transparent,
                });
                self.emit_adblock_stats(tab.id, &tab.url);
                self.emit_bookmarks();
            }
            self.schedule_suspend_for_hidden_tabs();
            self.broadcast_tabs();
            self.broadcast_tile_layout();
            if self.resource_monitor_open {
                self.emit_resource_stats();
            }
            self.save_session();
        }
    }

    fn toggle_bookmarks_bar(&mut self) {
        let mut next = self.settings.get().clone();
        next.show_bookmarks_bar = !next.show_bookmarks_bar;
        let updated = self.settings.update(&self.storage, next);
        self.broadcast_settings(&updated);
        let main_id = self.window.id();
        self.reconcile_window_geometry(main_id);
        let detached_ids: Vec<WindowId> = self.detached_windows.keys().copied().collect();
        for win_id in detached_ids {
            self.reconcile_window_geometry(win_id);
        }
        self.emit_bookmarks();
    }

    fn toggle_vertical_tabs_collapsed(&mut self) {
        let mut next = self.settings.get().clone();
        next.sidebar_collapsed = !next.sidebar_collapsed;
        next.vertical_tabs_collapsed = next.sidebar_collapsed;
        let updated = self.settings.update(&self.storage, next);
        self.broadcast_settings(&updated);
        let main_id = self.window.id();
        self.reconcile_window_geometry(main_id);
        let detached_ids: Vec<WindowId> = self.detached_windows.keys().copied().collect();
        for win_id in detached_ids {
            self.reconcile_window_geometry(win_id);
        }
    }

    fn emit_bookmarks(&self) {
        let items = self.storage.list_bookmarks(40).unwrap_or_default();
        let is_current_bookmarked = self
            .tabs
            .active_tab()
            .filter(|t| !is_internal_url(&t.url))
            .map(|t| self.storage.is_bookmarked(&t.url).unwrap_or(false))
            .unwrap_or(false);
        self.send_to_chrome(&HostEvent::BookmarksUpdated {
            items,
            is_current_bookmarked,
        });
    }

    fn job_handle(&self) -> Option<isize> {
        self.job_guard
            .as_ref()
            .map(crate::ProcessJobGuard::raw_handle)
            .filter(|&h| h != 0 && h != -1)
    }

    fn emit_resource_stats(&mut self) {
        let job_handle = self.job_handle();
        let snapshot = self.resource_monitor.collect_snapshot(job_handle);
        let (tabs, active_count, hibernated_count) = self.tabs.resource_stats();
        let settings = self.settings.get();
        self.send_to_chrome(&HostEvent::ResourceStatsUpdated {
            tabs,
            active_count,
            hibernated_count,
            processes: snapshot.processes,
            total_ram_mb: snapshot.total_ram_mb,
            process_count: snapshot.process_count,
            eco_mode: settings.eco_mode,
            auto_hibernate_minutes: settings.auto_hibernate_minutes,
        });
    }

    fn send_ui_signal(&self, event_type: &str) {
        let script = format!(
            "window.__rustyNavReceive && window.__rustyNavReceive({{type:\"{event_type}\"}});"
        );
        let _ = self.chrome_ui.evaluate_script(&script);
    }

    // --- Emisión de eventos hacia WebViews ---

    fn broadcast_tabs(&self) {
        let (tabs, active_id) = self.tabs.snapshot();
        self.send_to_chrome(&HostEvent::TabsUpdated { tabs, active_id });
    }

    fn emit_workspace_snapshots(&self) {
        match self.storage.list_workspace_snapshots() {
            Ok(items) => {
                self.send_to_chrome(&HostEvent::WorkspaceSnapshotsUpdated { items });
            }
            Err(err) => {
                let error = format!("Failed to load workspace snapshots: {err}");
                eprintln!("[NavIto] {error}");
                self.send_to_chrome(&HostEvent::WorkspaceSnapshotError { error });
            }
        }
    }

    fn restore_workspace_snapshot(&mut self, id: &str) -> Result<(), String> {
        let Some((_name, layout_json)) = self
            .storage
            .get_workspace_snapshot(id)
            .map_err(|e| format!("Failed to read snapshot: {e}"))?
        else {
            return Err("Workspace snapshot not found".to_string());
        };
        let mut snapshot: crate::tabs::WorkspaceSnapshotNode =
            serde_json::from_str(&layout_json)
                .map_err(|e| format!("Invalid snapshot layout: {e}"))?;
        crate::tabs::normalize_snapshot_ratios(&mut snapshot);
        crate::tabs::validate_snapshot_node(&snapshot)?;

        fn collect_leaves<'a>(
            node: &'a crate::tabs::WorkspaceSnapshotNode,
            out: &mut Vec<(&'a str, &'a str)>,
        ) {
            match node {
                crate::tabs::WorkspaceSnapshotNode::Leaf { url, title } => {
                    out.push((url.as_str(), title.as_str()));
                }
                crate::tabs::WorkspaceSnapshotNode::Split { first, second, .. } => {
                    collect_leaves(first, out);
                    collect_leaves(second, out);
                }
            }
        }

        let mut leaf_specs = Vec::new();
        collect_leaves(&snapshot, &mut leaf_specs);
        let mut built_tabs = Vec::with_capacity(leaf_specs.len());
        for (url, title) in leaf_specs {
            let (mut tab, _bounds) = self
                .build_tab(url)
                .map_err(|e| format!("Failed to create pane tab: {e}"))?;
            if !title.trim().is_empty() && !tab.is_transparent {
                tab.title = title.trim().to_string();
            }
            built_tabs.push(tab);
        }

        let mut iter = built_tabs.into_iter();
        fn build_tree(
            node: &crate::tabs::WorkspaceSnapshotNode,
            tabs: &mut TabManager,
            iter: &mut std::vec::IntoIter<Tab>,
            first_tab_id: &mut Option<TabId>,
        ) -> Result<crate::tabs::TileNode, String> {
            match node {
                crate::tabs::WorkspaceSnapshotNode::Leaf { .. } => {
                    let tab = iter
                        .next()
                        .ok_or_else(|| "Snapshot tab count mismatch".to_string())?;
                    let tab_id = tabs.insert_tab_for_restore(tab);
                    if first_tab_id.is_none() {
                        *first_tab_id = Some(tab_id);
                    }
                    Ok(crate::tabs::TileNode::leaf(tab_id))
                }
                crate::tabs::WorkspaceSnapshotNode::Split {
                    direction,
                    ratio,
                    first,
                    second,
                } => {
                    let first_node = build_tree(first, tabs, iter, first_tab_id)?;
                    let second_node = build_tree(second, tabs, iter, first_tab_id)?;
                    Ok(crate::tabs::TileNode::Split {
                        id: tabs.allocate_split_id(),
                        direction: *direction,
                        ratio: crate::tabs::clamp_split_ratio(*ratio),
                        first: Box::new(first_node),
                        second: Box::new(second_node),
                    })
                }
            }
        }

        let mut first_tab_id = None;
        let root = build_tree(&snapshot, &mut self.tabs, &mut iter, &mut first_tab_id)?;
        let active_id =
            first_tab_id.ok_or_else(|| "Snapshot contained no panes".to_string())?;

        let area = self.current_content_area();
        self.tabs.replace_tile_root(root, active_id, area);
        self.reconcile_window_geometry(self.window.id());
        if let Some(active) = self.tabs.active_tab() {
            self.send_to_chrome(&HostEvent::UrlChanged {
                tab_id: active.id,
                url: active.url.clone(),
                title: active.title.clone(),
                is_transparent: active.is_transparent,
            });
            self.emit_adblock_stats(active.id, &active.url);
        }
        self.schedule_suspend_for_hidden_tabs();
        self.broadcast_tabs();
        self.broadcast_tile_layout();
        if self.resource_monitor_open {
            self.emit_resource_stats();
        }
        self.save_session();
        Ok(())
    }

    fn sync_dividers_for_window(&mut self, window_id: WindowId) {
        if window_id == self.window.id() {
            let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, self.ai_drawer_open);
            let divs = if self.is_fullscreen {
                Vec::new()
            } else {
                self.tabs.compute_dividers(content)
            };
            self.main_split_handles
                .sync(&self.window, &divs, &self.proxy);
            win32_bring_chrome_webview_to_top(&self.chrome_ui);
            if let Ok(mut guard) = self.main_split_dividers.lock() {
                *guard = divs;
            }
        } else if let Some(detached) = self.detached_windows.get_mut(&window_id) {
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, detached.ai_drawer_open);
            let divs = detached.tabs.compute_dividers(content);
            detached
                .split_handles
                .sync(&detached.window, &divs, &self.proxy);
            win32_bring_chrome_webview_to_top(&detached.chrome_ui);
            if let Ok(mut guard) = detached.split_dividers.lock() {
                *guard = divs;
            }
        }
    }

    fn handle_split_ratio_event(
        &mut self,
        window_id: WindowId,
        split_id: u64,
        ratio: f32,
        commit: bool,
    ) {
        if window_id == self.window.id() {
            let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, self.ai_drawer_open);
            let area = (
                content.x as f64,
                content.y as f64,
                content.width as f64,
                content.height as f64,
            );
            if self.tabs.set_split_ratio(split_id, ratio, area) {
                let divs = self.tabs.compute_dividers(content);
                if !commit && let Some(d) = divs.iter().find(|item| item.split_id == split_id) {
                    show_tile_overlay(
                        &self.tile_overlay,
                        &self.chrome_ui,
                        content,
                        d.hit_rect,
                        "",
                        scale,
                    );
                }
                self.main_split_handles
                    .sync(&self.window, &divs, &self.proxy);
                win32_bring_chrome_webview_to_top(&self.chrome_ui);
                if let Ok(mut guard) = self.main_split_dividers.lock() {
                    *guard = divs;
                }
                if commit {
                    self.broadcast_tile_layout();
                    self.save_session();
                }
            }
        } else if let Some(detached) = self.detached_windows.get_mut(&window_id) {
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, detached.ai_drawer_open);
            let area = (
                content.x as f64,
                content.y as f64,
                content.width as f64,
                content.height as f64,
            );
            if detached.tabs.set_split_ratio(split_id, ratio, area) {
                let divs = detached.tabs.compute_dividers(content);
                if !commit && let Some(d) = divs.iter().find(|item| item.split_id == split_id) {
                    show_tile_overlay(
                        &detached.tile_overlay,
                        &detached.chrome_ui,
                        content,
                        d.hit_rect,
                        "",
                        scale,
                    );
                }
                detached
                    .split_handles
                    .sync(&detached.window, &divs, &self.proxy);
                win32_bring_chrome_webview_to_top(&detached.chrome_ui);
                if let Ok(mut guard) = detached.split_dividers.lock() {
                    *guard = divs;
                }
                if commit {
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &HostEvent::TileLayoutUpdated {
                            root: detached.tabs.tile_layout_json(),
                            active_id: detached.tabs.active_id(),
                        },
                    );
                }
            }
        }
    }

    fn handle_split_drag_guide(&mut self, window_id: WindowId, rect: Option<PhysRect>) {
        if window_id == self.window.id() {
            if let Some(div_rect) = rect {
                let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
                let (_, raw_content) = self.settings.window_rects_physical(size, scale);
                let content = effective_content_rect(raw_content, scale, self.ai_drawer_open);
                show_tile_overlay(
                    &self.tile_overlay,
                    &self.chrome_ui,
                    content,
                    div_rect,
                    "",
                    scale,
                );
            } else {
                hide_tile_overlay(&self.tile_overlay);
                self.sync_dividers_for_window(window_id);
                self.broadcast_tile_layout();
                self.save_session();
            }
        } else if let Some(div_rect) = rect {
            if let Some(detached) = self.detached_windows.get(&window_id) {
                let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
                let (_, raw_content) = self.settings.window_rects_physical(size, scale);
                let content = effective_content_rect(raw_content, scale, detached.ai_drawer_open);
                show_tile_overlay(
                    &detached.tile_overlay,
                    &detached.chrome_ui,
                    content,
                    div_rect,
                    "",
                    scale,
                );
            }
        } else if self.detached_windows.contains_key(&window_id) {
            if let Some(detached) = self.detached_windows.get(&window_id) {
                hide_tile_overlay(&detached.tile_overlay);
            }
            self.sync_dividers_for_window(window_id);
            if let Some(detached) = self.detached_windows.get(&window_id) {
                send_event_to_webview(
                    &detached.chrome_ui,
                    &HostEvent::TileLayoutUpdated {
                        root: detached.tabs.tile_layout_json(),
                        active_id: detached.tabs.active_id(),
                    },
                );
            }
        }
    }

    fn broadcast_tile_layout(&mut self) {
        self.sync_dividers_for_window(self.window.id());
        self.sync_tiled_panes_overlay(self.window.id());
        let event = HostEvent::TileLayoutUpdated {
            root: self.tabs.tile_layout_json(),
            active_id: self.tabs.active_id(),
        };
        self.send_to_chrome(&event);
    }

    fn soft_suspend_tab(&mut self, tab_id: TabId) -> bool {
        if !self.tabs.can_hibernate(tab_id) {
            return false;
        }
        if let Some(tab) = self.tabs.get(tab_id)
            && let Some(wv) = tab.webview.as_ref()
        {
            try_suspend_webview(wv);
        }
        self.tabs.mark_soft_hibernated(tab_id)
    }

    fn resume_and_cancel_suspend(&mut self, tab_id: TabId) {
        let _ = self.tabs.clear_hibernated(tab_id);
        if let Some(tab) = self.tabs.get(tab_id)
            && let Some(wv) = tab.webview.as_ref()
        {
            resume_webview(wv);
        }
    }

    fn schedule_suspend_for_hidden_tabs(&mut self) {
        #[cfg(target_os = "windows")]
        {
            if !self.auto_hibernate_ticker_started {
                self.auto_hibernate_ticker_started = true;
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(std::time::Duration::from_secs(30));
                        if proxy.send_event(AppEvent::AutoHibernateTick).is_err() {
                            break;
                        }
                    }
                });
            }
        }
    }

    fn sync_tiled_panes_overlay(&self, window_id: WindowId) {
        if window_id == self.window.id() {
            if self.is_fullscreen {
                win32_clear_webview_region(&self.tile_overlay);
                send_event_to_webview(
                    &self.tile_overlay,
                    &HostEvent::TiledPanesLayout { panes: Vec::new() },
                );
                win32_set_webview_visible_no_activate(&self.tile_overlay, false);
                return;
            }
            let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, self.ai_drawer_open);
            let raw_panes = self.tabs.raw_visible_pane_rects(content);
            if raw_panes.len() <= 1 {
                win32_clear_webview_region(&self.tile_overlay);
                send_event_to_webview(
                    &self.tile_overlay,
                    &HostEvent::TiledPanesLayout { panes: Vec::new() },
                );
                win32_set_webview_visible_no_activate(&self.tile_overlay, false);
                return;
            }
            let s = if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            };
            let header_px = self.tabs.tile_header_px(raw_panes.len()).round() as i32;
            let active_id = self.tabs.active_id();
            let mut region_rects = Vec::with_capacity(raw_panes.len());
            let mut pane_infos = Vec::with_capacity(raw_panes.len());
            for (tab_id, rect) in raw_panes {
                region_rects.push(rect);
                if let Some(tab) = self.tabs.get(tab_id) {
                    pane_infos.push(crate::ipc::TiledPaneInfo {
                        tab_id,
                        x: (rect.x - content.x) as f64 / s,
                        y: (rect.y - content.y) as f64 / s,
                        width: rect.width as f64 / s,
                        height: rect.height as f64 / s,
                        header_height: crate::tabs::TILE_HEADER_HEIGHT,
                        title: crate::tabs::strip_navito_prefix(&tab.title),
                        domain: short_domain_for_pane(&tab.url),
                        is_active: active_id == Some(tab_id),
                    });
                }
            }
            apply_webview_bounds_with_scale(&self.tile_overlay, content, s);
            apply_tab_surface(&self.tile_overlay, true);
            win32_set_tiled_overlay_region(&self.tile_overlay, &region_rects, content, header_px);
            win32_set_webview_visible_no_activate(&self.tile_overlay, true);
            win32_bring_chrome_webview_to_top(&self.tile_overlay);
            win32_bring_chrome_webview_to_top(&self.chrome_ui);
            send_event_to_webview(
                &self.tile_overlay,
                &build_settings_updated_event(self.settings.get()),
            );
            send_event_to_webview(
                &self.tile_overlay,
                &HostEvent::TiledPanesLayout { panes: pane_infos },
            );
            return;
        }
        let Some(detached) = self.detached_windows.get(&window_id) else {
            return;
        };
        let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
        let (_, raw_content) = self.settings.window_rects_physical(size, scale);
        let content = effective_content_rect(raw_content, scale, detached.ai_drawer_open);
        let raw_panes = detached.tabs.raw_visible_pane_rects(content);
        if raw_panes.len() <= 1 {
            win32_clear_webview_region(&detached.tile_overlay);
            send_event_to_webview(
                &detached.tile_overlay,
                &HostEvent::TiledPanesLayout { panes: Vec::new() },
            );
            win32_set_webview_visible_no_activate(&detached.tile_overlay, false);
            return;
        }
        let s = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let header_px = detached.tabs.tile_header_px(raw_panes.len()).round() as i32;
        let active_id = detached.tabs.active_id();
        let mut region_rects = Vec::with_capacity(raw_panes.len());
        let mut pane_infos = Vec::with_capacity(raw_panes.len());
        for (tab_id, rect) in raw_panes {
            region_rects.push(rect);
            if let Some(tab) = detached.tabs.get(tab_id) {
                pane_infos.push(crate::ipc::TiledPaneInfo {
                    tab_id,
                    x: (rect.x - content.x) as f64 / s,
                    y: (rect.y - content.y) as f64 / s,
                    width: rect.width as f64 / s,
                    height: rect.height as f64 / s,
                    header_height: crate::tabs::TILE_HEADER_HEIGHT,
                    title: crate::tabs::strip_navito_prefix(&tab.title),
                    domain: short_domain_for_pane(&tab.url),
                    is_active: active_id == Some(tab_id),
                });
            }
        }
        apply_webview_bounds_with_scale(&detached.tile_overlay, content, s);
        apply_tab_surface(&detached.tile_overlay, true);
        win32_set_tiled_overlay_region(&detached.tile_overlay, &region_rects, content, header_px);
        win32_set_webview_visible_no_activate(&detached.tile_overlay, true);
        win32_bring_chrome_webview_to_top(&detached.tile_overlay);
        win32_bring_chrome_webview_to_top(&detached.chrome_ui);
        send_event_to_webview(
            &detached.tile_overlay,
            &build_settings_updated_event(self.settings.get()),
        );
        send_event_to_webview(
            &detached.tile_overlay,
            &HostEvent::TiledPanesLayout { panes: pane_infos },
        );
    }

    fn send_to_chrome(&self, event: &HostEvent) {
        if let Ok(script) = event.to_script() {
            let _ = self.chrome_ui.evaluate_script(&script);
        }
    }

    fn send_to_panel(&self, event: &HostEvent) {
        if let Some(panel) = self.addons_panel.as_ref()
            && let Ok(script) = event.to_script()
        {
            let _ = panel.evaluate_script(&script);
        }
    }

    fn send_to_active_and_chrome(&self, event: &HostEvent) {
        self.send_to_chrome(event);
        if let Some(active) = self.tabs.active_tab()
            && let Ok(script) = event.to_script()
            && let Some(wv) = active.webview.as_ref()
        {
            let _ = wv.evaluate_script(&script);
        }
    }

    fn emit_update_status(&self, event: &HostEvent) {
        self.send_to_chrome(event);
        let Ok(script) = event.to_script() else {
            return;
        };
        for tab in self.tabs.all_tabs() {
            let is_active = self.tabs.active_id() == Some(tab.id);
            let is_settings = is_settings_url(&tab.url);
            if (is_active || is_settings)
                && let Some(wv) = tab.webview.as_ref()
            {
                let _ = wv.evaluate_script(&script);
            }
        }
        for detached in self.detached_windows.values() {
            send_event_to_webview(&detached.chrome_ui, event);
            for tab in detached.tabs.all_tabs() {
                if is_settings_url(&tab.url)
                    && let Some(wv) = tab.webview.as_ref()
                {
                    let _ = wv.evaluate_script(&script);
                }
            }
        }
    }

    fn emit_downloads_list(&self) {
        let event = HostEvent::DownloadsList {
            items: self.downloads.all_sorted(),
        };
        self.send_to_panel(&event);
        let Ok(script) = event.to_script() else {
            return;
        };
        for tab in self.tabs.all_tabs() {
            if is_downloads_url(&tab.url)
                && let Some(wv) = tab.webview.as_ref()
            {
                let _ = wv.evaluate_script(&script);
            }
        }
    }

    fn apply_backdrop_mode_live(&self, mode: BackdropMode) {
        BACKDROP_IS_TRANSPARENT.store(mode != BackdropMode::Solid, Ordering::Relaxed);
        #[cfg(target_os = "windows")]
        {
            apply_window_background(&self.window, mode);
            for detached in self.detached_windows.values() {
                apply_window_background(&detached.window, mode);
            }
        }
        self.apply_chrome_and_internal_surfaces(mode);
    }

    fn apply_chrome_and_internal_surfaces(&self, mode: BackdropMode) {
        let use_transparent = mode != BackdropMode::Solid;
        BACKDROP_IS_TRANSPARENT.store(use_transparent, Ordering::Relaxed);
        apply_webview_surface_color(&self.chrome_ui, use_transparent);
        apply_webview_surface_color(&self.tile_overlay, true);
        if let Some(panel) = self.addons_panel.as_ref() {
            apply_webview_surface_color(panel, true);
        }
        for tab in self.tabs.all_tabs() {
            if let Some(wv) = tab.webview.as_ref() {
                apply_webview_surface_color(wv, tab.is_transparent && use_transparent);
            }
        }
        for detached in self.detached_windows.values() {
            apply_webview_surface_color(&detached.chrome_ui, use_transparent);
            apply_webview_surface_color(&detached.tile_overlay, true);
            for tab in detached.tabs.all_tabs() {
                if let Some(wv) = tab.webview.as_ref() {
                    apply_webview_surface_color(wv, tab.is_transparent && use_transparent);
                }
            }
        }
    }

    fn send_to_settings(&self, event: &HostEvent) {
        if let Ok(script) = event.to_script() {
            for tab in self.tabs.all_tabs() {
                if is_settings_url(&tab.url)
                    && let Some(wv) = tab.webview.as_ref()
                {
                    let _ = wv.evaluate_script(&script);
                }
            }
            for detached in self.detached_windows.values() {
                for tab in detached.tabs.all_tabs() {
                    if is_settings_url(&tab.url)
                        && let Some(wv) = tab.webview.as_ref()
                    {
                        let _ = wv.evaluate_script(&script);
                    }
                }
            }
        }
    }

    fn broadcast_settings(&self, settings: &crate::ipc::BrowserSettings) {
        let event = build_settings_updated_event(settings);
        self.send_to_chrome(&event);
        self.send_to_panel(&event);
        send_event_to_webview(&self.tile_overlay, &event);
        if let Ok(script) = event.to_script() {
            let active_id = self.tabs.active_id();
            for tab in self.tabs.all_tabs() {
                if (active_id == Some(tab.id) || is_internal_url(&tab.url))
                    && let Some(wv) = tab.webview.as_ref()
                {
                    let _ = wv.evaluate_script(&script);
                }
            }
            for detached in self.detached_windows.values() {
                let _ = detached.chrome_ui.evaluate_script(&script);
                let _ = detached.tile_overlay.evaluate_script(&script);
                let d_active = detached.tabs.active_id();
                for tab in detached.tabs.all_tabs() {
                    if (d_active == Some(tab.id) || is_internal_url(&tab.url))
                        && let Some(wv) = tab.webview.as_ref()
                    {
                        let _ = wv.evaluate_script(&script);
                    }
                }
            }
        }
    }

    pub fn open_external_url(&mut self, url: Option<String>) {
        if self.main_window_hidden {
            self.window.set_visible(true);
            self.main_window_hidden = false;
        }
        self.window.set_minimized(false);
        self.window.set_focus();
        if let Some(target_url) = url {
            let resolved = self.search.resolve_input(&target_url);
            if let Ok(new_id) = self.create_tab(&resolved) {
                self.tabs.focus_active();
                if let Some(tab) = self.tabs.get(new_id) {
                    self.send_to_chrome(&HostEvent::UrlChanged {
                        tab_id: tab.id,
                        url: tab.url.clone(),
                        title: tab.title.clone(),
                        is_transparent: tab.is_transparent,
                    });
                    self.emit_adblock_stats(tab.id, &tab.url);
                }
                self.broadcast_tabs();
                self.broadcast_tile_layout();
                self.save_session();
            }
        }
    }

    fn open_incognito_window(&mut self, target: &EventLoopWindowTarget<AppEvent>) {
        let pos = self.compute_detached_position(&self.window, false);
        if let Some(win_id) = self.spawn_detached_window(APP_NEWTAB_URL, pos, target, true)
            && let Some(detached) = self.detached_windows.get(&win_id)
        {
            detached.window.set_visible(true);
            detached.window.set_focus();
        }
    }

    // --- Ventanas desacopladas multimonitor ---

    fn compute_detached_position(
        &self,
        source_window: &Window,
        use_cursor: bool,
    ) -> PhysicalPosition<i32> {
        if use_cursor {
            #[cfg(target_os = "windows")]
            if let Some((cx, cy)) = win32_cursor_pos() {
                return PhysicalPosition::new(cx - 160, cy - 24);
            }
        }
        if let Ok(origin) = source_window.outer_position() {
            PhysicalPosition::new(origin.x + 48, origin.y + 48)
        } else {
            PhysicalPosition::new(140, 100)
        }
    }

    fn detach_tab_from_main(
        &mut self,
        tab_id: TabId,
        target: &EventLoopWindowTarget<AppEvent>,
        start_drag: bool,
    ) {
        let Some(tab_url) = self.tabs.get(tab_id).map(|t| t.url.clone()) else {
            return;
        };
        let pos = self.compute_detached_position(&self.window, start_drag);
        let Some(new_win_id) = self.spawn_detached_window(&tab_url, pos, target, false) else {
            return;
        };

        let area = self.current_content_area();
        if self.tabs.close_tab(tab_id, area).is_some() {
            cancel_pending_fts_capture_for_tab(tab_id);
            self.shields.remove_tab_count(tab_id);
            if self.tabs.is_empty() && self.create_tab(APP_NEWTAB_URL).is_err() {
                let _ = self.close_main_window();
            } else {
                self.tabs.focus_active();
                if let Some(active) = self.tabs.active_tab() {
                    self.send_to_chrome(&HostEvent::UrlChanged {
                        tab_id: active.id,
                        url: active.url.clone(),
                        title: active.title.clone(),
                        is_transparent: active.is_transparent,
                    });
                    self.emit_adblock_stats(active.id, &active.url);
                }
                self.broadcast_tabs();
                self.broadcast_tile_layout();
                self.save_session();
            }
        }

        if let Some(detached) = self.detached_windows.get_mut(&new_win_id) {
            if start_drag {
                detached.dragging_for_dock = true;
            }
            detached.window.set_visible(true);
            detached.window.set_focus();
            if start_drag {
                let _ = self.proxy.send_event(AppEvent::BeginNativeDrag {
                    window_id: new_win_id,
                });
            }
        }
    }

    fn detach_tab_from_detached(
        &mut self,
        source_win_id: WindowId,
        tab_id: TabId,
        target: &EventLoopWindowTarget<AppEvent>,
        start_drag: bool,
    ) {
        let (tab_url, pos, is_incognito) = {
            let Some(source) = self.detached_windows.get(&source_win_id) else {
                return;
            };
            let Some(url) = source.tabs.get(tab_id).map(|t| t.url.clone()) else {
                return;
            };
            let pos = self.compute_detached_position(&source.window, start_drag);
            (url, pos, source.is_incognito)
        };

        let Some(new_win_id) = self.spawn_detached_window(&tab_url, pos, target, is_incognito)
        else {
            return;
        };

        let should_remove_source =
            if let Some(source) = self.detached_windows.get_mut(&source_win_id) {
                let (size, scale) = win32_client_size_and_scale(&source.window);
                let area = self.settings.content_area_physical(size, scale);
                let _ = source.tabs.close_tab(tab_id, area);
                cancel_pending_fts_capture_for_tab(tab_id);
                source.tabs.is_empty()
            } else {
                false
            };

        if should_remove_source {
            self.destroy_detached_window(source_win_id);
        } else {
            self.broadcast_detached_tabs(source_win_id);
        }

        if let Some(detached) = self.detached_windows.get_mut(&new_win_id) {
            if start_drag {
                detached.dragging_for_dock = true;
            }
            detached.window.set_visible(true);
            detached.window.set_focus();
            if start_drag {
                let _ = self.proxy.send_event(AppEvent::BeginNativeDrag {
                    window_id: new_win_id,
                });
            }
        }
    }

    fn spawn_detached_window(
        &mut self,
        initial_url: &str,
        position: PhysicalPosition<i32>,
        target: &EventLoopWindowTarget<AppEvent>,
        is_incognito: bool,
    ) -> Option<WindowId> {
        let title = if is_incognito {
            "NavIto Incognito"
        } else {
            "NavIto"
        };
        #[allow(unused_mut)]
        let mut builder = WindowBuilder::new()
            .with_title(title)
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_position(position)
            .with_window_icon(load_window_icon())
            .with_inner_size(tao::dpi::LogicalSize::new(1120.0, 720.0))
            .with_min_inner_size(tao::dpi::LogicalSize::new(640.0, 420.0));

        #[cfg(target_os = "windows")]
        {
            builder = builder.with_taskbar_icon(load_window_icon());
        }

        let new_window = builder.build(target).ok()?;
        new_window.set_outer_position(position);
        let window_id = new_window.id();
        let split_dividers = Arc::new(Mutex::new(Vec::new()));
        attach_exit_sizemove_subclass(&new_window, self.proxy.clone(), Arc::clone(&split_dividers));
        #[cfg(target_os = "windows")]
        {
            use tao::platform::windows::WindowExtWindows;
            win32_strip_sysmenu(new_window.hwnd());
        }

        let backdrop_mode = self.settings.get().backdrop_mode;
        let chrome_transparent = backdrop_mode != BackdropMode::Solid;
        #[cfg(target_os = "windows")]
        apply_window_background_forced(&new_window, backdrop_mode);

        #[cfg(target_os = "linux")]
        let fixed_container = {
            let fixed = gtk::Fixed::new();
            if let Some(vbox) = new_window.default_vbox() {
                vbox.pack_start(&fixed, true, true, 0);
            }
            fixed.show_all();
            fixed
        };

        let (client_size, client_scale) = win32_client_size_and_scale(&new_window);
        let chrome_bounds = self
            .settings
            .window_rects_physical(client_size, client_scale)
            .0
            .to_wry_rect();

        let chrome_proxy = self.proxy.clone();
        let ready_proxy = self.proxy.clone();
        let chrome_bg = Arc::clone(&self.custom_bg_path);
        #[allow(unused_mut)]
        let mut chrome_builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(chrome_bounds)
            .with_transparent(true)
            .with_devtools(cfg!(debug_assertions))
            .with_background_color(initial_tab_bg(true, backdrop_mode))
            .with_initialization_script(shortcuts::SHORTCUTS_JS)
            .with_custom_protocol(APP_SCHEME.to_string(), move |_, request| {
                handle_app_protocol(request, &chrome_bg)
            })
            .with_ipc_handler(move |request| {
                let _ = chrome_proxy.send_event(AppEvent::DetachedIpc {
                    window_id,
                    source: WebViewSource::ChromeUi,
                    message: request.body().clone(),
                });
            })
            .with_on_page_load_handler(move |event, _| {
                if matches!(event, PageLoadEvent::Finished) {
                    let _ = ready_proxy.send_event(AppEvent::DetachedReady { window_id });
                }
            })
            .with_url(platform_load_url(APP_UI_URL));

        #[cfg(target_os = "windows")]
        if let Some(ref args) = self.shared_browser_args {
            chrome_builder = chrome_builder.with_additional_browser_args(args.clone());
        }

        let chrome_ui = build_child_webview(
            chrome_builder,
            &new_window,
            #[cfg(target_os = "linux")]
            &fixed_container,
        )
        .ok()?;
        apply_webview_surface_color(&chrome_ui, chrome_transparent);
        shortcuts::attach_accelerator_handler(&chrome_ui, window_id, self.proxy.clone());

        let (_, initial_content_phys) = self
            .settings
            .window_rects_physical(client_size, client_scale);
        let overlay_bg = Arc::clone(&self.custom_bg_path);
        let overlay_ipc_proxy = self.proxy.clone();
        #[allow(unused_mut)]
        let mut overlay_builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(initial_content_phys.to_wry_rect())
            .with_visible(false)
            .with_transparent(true)
            .with_devtools(cfg!(debug_assertions))
            .with_background_color(TRANSPARENT_BG)
            .with_custom_protocol(APP_SCHEME.to_string(), move |_, request| {
                handle_app_protocol(request, &overlay_bg)
            })
            .with_ipc_handler(move |request| {
                let _ = overlay_ipc_proxy.send_event(AppEvent::DetachedIpc {
                    window_id,
                    source: WebViewSource::ChromeUi,
                    message: request.body().clone(),
                });
            })
            .with_url(platform_load_url(APP_TILE_OVERLAY_URL));

        #[cfg(target_os = "windows")]
        if let Some(ref args) = self.shared_browser_args {
            overlay_builder = overlay_builder.with_additional_browser_args(args.clone());
        }

        let tile_overlay = build_child_webview(
            overlay_builder,
            &new_window,
            #[cfg(target_os = "linux")]
            &fixed_container,
        )
        .ok()?;
        apply_webview_surface_color(&tile_overlay, true);
        win32_clear_webview_region(&tile_overlay);
        win32_set_webview_visible_no_activate(&tile_overlay, false);

        let mut tabs = TabManager::new();
        tabs.set_tile_gap(self.settings.get().tiling_gap_px as f64);

        let (incognito_context, incognito_dir) = if is_incognito {
            let seq = self.incognito_seq;
            self.incognito_seq = self.incognito_seq.wrapping_add(1);
            let dir = std::env::temp_dir().join(format!(
                "navito_incognito_{}_{}",
                std::process::id(),
                seq
            ));
            let _ = fs::create_dir_all(&dir);
            (
                Some(WebContext::new(Some(dir.clone()))),
                Some(IncognitoDir(dir)),
            )
        } else {
            (None, None)
        };

        let detached = DetachedWindow {
            window: new_window,
            chrome_ui,
            tile_overlay,
            tabs,
            split_dividers,
            split_handles: SplitHandlePool::new(),
            overlay_rects: Vec::new(),
            is_incognito,
            is_always_on_top: false,
            dragging_for_dock: false,
            ai_drawer_open: false,
            incognito_context,
            _incognito_dir: incognito_dir,
            pending_incognito_reveal: None,
            #[cfg(target_os = "linux")]
            fixed_container,
        };
        self.detached_windows.insert(window_id, detached);

        if self.create_detached_tab(window_id, initial_url).is_none() {
            self.detached_windows.remove(&window_id);
            return None;
        }
        Some(window_id)
    }

    fn create_detached_tab(&mut self, window_id: WindowId, target_url: &str) -> Option<TabId> {
        let canonical = canonical_url(target_url);
        let transparent = is_transparent_url(&canonical);
        let backdrop_mode = self.settings.get().backdrop_mode;
        let (tab_id, bounds, parent_hwnd) = {
            let detached = self.detached_windows.get_mut(&window_id)?;
            let id = detached.tabs.allocate_id();
            let (size, scale) = win32_client_size_and_scale(&detached.window);
            let rect = self
                .settings
                .window_rects_physical(size, scale)
                .1
                .to_wry_rect();
            #[cfg(target_os = "windows")]
            let hwnd = {
                use tao::platform::windows::WindowExtWindows;
                detached.window.hwnd()
            };
            #[cfg(not(target_os = "windows"))]
            let hwnd: isize = 0;
            (id, rect, hwnd)
        };

        let ipc_proxy = self.proxy.clone();
        let nav_proxy = self.proxy.clone();
        let load_proxy = self.proxy.clone();
        let title_proxy = self.proxy.clone();
        let new_win_proxy = self.proxy.clone();
        let tab_bg = Arc::clone(&self.custom_bg_path);
        let shields = self.shields.clone();
        let exceptions = self.security_exceptions.clone();
        let https_only = self.settings.get().https_only_mode;
        let hw_accel = self.settings.get().hardware_acceleration;
        let webrtc_protect = self.settings.get().webrtc_ip_protection;
        let smartscreen_enabled = self.settings.get().smartscreen_enabled;
        let is_incognito_tab;

        let webview = {
            let detached = self.detached_windows.get_mut(&window_id)?;
            let is_incognito = detached.incognito_context.is_some();
            is_incognito_tab = is_incognito;
            let initial_bg = if is_incognito {
                initial_incognito_tab_bg()
            } else {
                initial_tab_bg(transparent, backdrop_mode)
            };
            #[allow(unused_mut)]
            let mut builder = if let Some(ctx) = detached.incognito_context.as_mut() {
                WebViewBuilder::new_with_web_context(ctx)
            } else {
                WebViewBuilder::new_with_web_context(&mut self.web_context)
            }
            .with_bounds(bounds)
            .with_visible(!is_incognito)
            .with_transparent(!is_incognito)
            .with_devtools(true)
            .with_hotkeys_zoom(true)
            .with_background_color(initial_bg)
            .with_initialization_script(OPAQUE_EXTERNAL_BG_JS)
            .with_initialization_script(shortcuts::SHORTCUTS_JS)
            .with_initialization_script(PEEK_LINK_CLICK_JS)
            .with_initialization_script(adblock_engine::YOUTUBE_ADBLOCK_JS)
            .with_custom_protocol(APP_SCHEME.to_string(), move |_, request| {
                handle_app_protocol(request, &tab_bg)
            })
            .with_ipc_handler(move |request| {
                let _ = ipc_proxy.send_event(AppEvent::DetachedIpc {
                    window_id,
                    source: WebViewSource::Tab(tab_id),
                    message: request.body().clone(),
                });
            })
            .with_navigation_handler(move |url| {
                if !security::is_allowed_navigation_scheme(&url) {
                    return false;
                }
                if let Some(kind) = addons::detect_addon_url(&url) {
                    addons::spawn_addon_download(url, kind, nav_proxy.clone());
                    return false;
                }
                if let Some(upgraded) = security::upgrade_to_https_if_needed(&url, https_only) {
                    let host = adblock_engine::extract_domain(&url);
                    if exceptions.is_host_allowed(&host, crate::ipc::UnsafeExceptionKind::Http) {
                        return true;
                    }
                    spawn_https_probe(tab_id, url, upgraded, host, nav_proxy.clone());
                    return false;
                }
                if !is_internal_url(&url) && shields.should_block(&url, &url, "document", "GET") {
                    let blocked = format!(
                        "{APP_BLOCKED_URL}?url={}",
                        security::encode_blocked_url_query(&url)
                    );
                    let _ = nav_proxy.send_event(AppEvent::RedirectToUrl {
                        tab_id,
                        url: blocked,
                    });
                    return false;
                }
                true
            })
            .with_new_window_req_handler(move |url, features| {
                if let Some(kind) = addons::detect_addon_url(&url) {
                    addons::spawn_addon_download(url, kind, new_win_proxy.clone());
                    return NewWindowResponse::Deny;
                }
                if crate::popup::classify_new_window(
                    features.size.is_some(),
                    features.position.is_some(),
                    None,
                    None,
                ) == crate::popup::NewWindowKind::Popup
                {
                    return crate::popup::create_oauth_popup_response(
                        &url,
                        &features,
                        parent_hwnd,
                        new_win_proxy.clone(),
                    );
                }
                let _ = new_win_proxy.send_event(AppEvent::DetachedOpenUrlInTab {
                    window_id,
                    url,
                    focus: true,
                });
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |event, url| {
                let finished = matches!(event, PageLoadEvent::Finished);
                let _ = load_proxy.send_event(AppEvent::DetachedUrlChanged {
                    window_id,
                    tab_id,
                    url,
                    finished,
                });
            })
            .with_document_title_changed_handler(move |title| {
                let _ = title_proxy.send_event(AppEvent::DetachedTitleChanged {
                    window_id,
                    tab_id,
                    title,
                });
            })
            .with_url(platform_load_url(&canonical));

            #[cfg(target_os = "windows")]
            if let Some(args) = if is_incognito {
                security::build_windows_browser_args(
                    addons::windows_extension_browser_args(),
                    hw_accel,
                    webrtc_protect,
                    smartscreen_enabled,
                )
            } else {
                self.shared_browser_args.clone()
            } {
                builder = builder.with_additional_browser_args(args);
            }

            build_child_webview(
                builder,
                &detached.window,
                #[cfg(target_os = "linux")]
                &detached.fixed_container,
            )
            .ok()?
        };

        attach_spa_navigation_handlers(&webview, tab_id, Some(window_id), self.proxy.clone());
        attach_favicon_handler(&webview, tab_id, Some(window_id), self.proxy.clone());
        attach_certificate_handler(
            &webview,
            tab_id,
            self.security_exceptions.clone(),
            self.proxy.clone(),
        );
        attach_tab_media_and_fullscreen(&webview, tab_id, self.proxy.clone());
        attach_tab_focus_handler(&webview, window_id, tab_id, self.proxy.clone());
        attach_zoom_factor_handler(&webview, window_id, tab_id, self.proxy.clone());
        shortcuts::attach_accelerator_handler(&webview, window_id, self.proxy.clone());
        adblock_engine::sync_youtube_script(&webview, tab_id, &self.shields);
        if is_incognito_tab {
            apply_webview_surface_color(&webview, false);
        } else {
            apply_tab_surface(&webview, transparent);
        }

        let title = if canonical == APP_NEWTAB_URL {
            "New Tab".to_string()
        } else if canonical == APP_SETTINGS_URL {
            "Settings".to_string()
        } else if canonical == APP_DOWNLOADS_URL {
            "Downloads".to_string()
        } else {
            canonical.clone()
        };

        let tab = Tab {
            id: tab_id,
            title,
            url: canonical,
            favicon: String::new(),
            is_transparent: transparent,
            is_playing_audio: false,
            is_muted: false,
            pinned: false,
            hibernated: false,
            last_active_at: std::time::Instant::now(),
            zoom_factor: 1.0,
            webview: Some(webview),
        };

        let detached_mut = self.detached_windows.get_mut(&window_id)?;
        let inserted = if is_incognito_tab {
            let new_id = detached_mut.tabs.insert_pending_reveal(tab, bounds);
            if let Some(new_wv) = detached_mut.tabs.get(new_id).and_then(|t| t.webview.as_ref()) {
                apply_webview_surface_color(new_wv, false);
            }
            detached_mut.pending_incognito_reveal = Some((new_id, Vec::new()));
            let reveal_proxy = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(250));
                let _ = reveal_proxy.send_event(AppEvent::IncognitoRevealTab {
                    window_id,
                    tab_id: new_id,
                });
            });
            new_id
        } else {
            detached_mut.tabs.insert_and_activate(tab, bounds)
        };
        self.reconcile_window_geometry(window_id);
        Some(inserted)
    }

    fn reveal_incognito_tab(&mut self, window_id: WindowId, tab_id: TabId) {
        let omnibox_wants_focus = self.pending_omnibox_focus.get(&window_id) == Some(&tab_id);
        let Some(detached) = self.detached_windows.get_mut(&window_id) else {
            return;
        };
        let should_reveal = detached
            .pending_incognito_reveal
            .as_ref()
            .is_some_and(|(pending_id, _)| *pending_id == tab_id);
        if !should_reveal {
            return;
        }
        let _ = detached.pending_incognito_reveal.take();
        if let Some(new_wv) = detached.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
            apply_webview_surface_color(new_wv, false);
            let _ = new_wv.set_visible(true);
            if omnibox_wants_focus {
                move_webview_focus_programmatic(&detached.chrome_ui);
            } else {
                move_webview_focus_programmatic(new_wv);
            }
            if !detached.window.is_minimized() {
                detached.window.set_focus();
            }
        }
        let to_hide = detached.tabs.finalize_revealed_tab(tab_id);
        for old_id in to_hide {
            if let Some(old_wv) = detached.tabs.get(old_id).and_then(|t| t.webview.as_ref()) {
                let _ = old_wv.set_visible(false);
            }
        }
        self.broadcast_detached_tabs(window_id);
    }

    fn broadcast_detached_tabs(&self, window_id: WindowId) {
        if let Some(detached) = self.detached_windows.get(&window_id) {
            let (tabs, active_id) = detached.tabs.snapshot();
            send_event_to_webview(
                &detached.chrome_ui,
                &HostEvent::TabsUpdated { tabs, active_id },
            );
        }
    }

    // --- Reacoplamiento nativo multimonitor ---

    fn send_to_window_chrome(&self, window_id: WindowId, event: &HostEvent) {
        if window_id == self.window.id() {
            self.send_to_chrome(event);
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            send_event_to_webview(&detached.chrome_ui, event);
        }
    }

    fn set_dock_preview(&mut self, next_target: Option<(WindowId, usize)>) {
        if self.dock_preview_target == next_target {
            return;
        }
        let prev_win = self.dock_preview_target.map(|(id, _)| id);
        let next_win = next_target.map(|(id, _)| id);

        if let Some(prev_id) = prev_win
            && Some(prev_id) != next_win
        {
            self.send_to_window_chrome(
                prev_id,
                &HostEvent::DockPreview {
                    active: false,
                    insert_index: 0,
                },
            );
            self.send_to_window_chrome(prev_id, &HostEvent::DropTargetHighlight { active: false });
        }
        if let Some((target_id, insert_index)) = next_target {
            self.send_to_window_chrome(
                target_id,
                &HostEvent::DockPreview {
                    active: true,
                    insert_index,
                },
            );
            self.send_to_window_chrome(target_id, &HostEvent::DropTargetHighlight { active: true });
            self.highlighted_drop_target = Some(target_id);
        } else {
            self.highlighted_drop_target = None;
        }
        self.dock_preview_target = next_target;
    }

    fn dock_hit_for_window(
        &self,
        window: &Window,
        tab_count: usize,
        px: i32,
        py: i32,
    ) -> Option<usize> {
        let origin = window.outer_position().ok()?;
        let size = window.outer_size();
        let scale = window.scale_factor();
        let settings = self.settings.get();
        match settings.layout_mode {
            UiLayoutMode::SidebarLeft => {
                let logical_w = if settings.sidebar_collapsed {
                    56.0
                } else {
                    240.0
                };
                let bar_w = (logical_w * scale).round() as i32;
                let bar_h = size.height as i32;
                if px < origin.x || px > origin.x + bar_w || py < origin.y || py > origin.y + bar_h
                {
                    return None;
                }
                let top_pad = (150.0 * scale).round() as i32;
                let tab_h = (38.0 * scale).max(1.0);
                let rel = (py - (origin.y + top_pad)) as f64;
                let idx = (rel / tab_h).round().clamp(0.0, tab_count as f64) as usize;
                Some(idx)
            }
            UiLayoutMode::TopBar | UiLayoutMode::CompactTop => {
                let extra = self.settings.bookmarks_bar_extra();
                let bar_w = size.width as i32;
                let bar_h = ((90.0 + extra) * scale).round() as i32;
                if px < origin.x || px > origin.x + bar_w || py < origin.y || py > origin.y + bar_h
                {
                    return None;
                }
                let left_pad = (8.0 * scale).round() as i32;
                let right_reserve = (178.0 * scale).round() as i32;
                let usable_w = (bar_w - left_pad - right_reserve).max(1) as f64;
                let denom = tab_count.max(1) as f64;
                let tab_w = (usable_w / denom).clamp(72.0 * scale, 240.0 * scale);
                let rel = (px - (origin.x + left_pad)) as f64;
                let idx = (rel / tab_w).round().clamp(0.0, tab_count as f64) as usize;
                Some(idx)
            }
        }
    }

    fn compute_dock_hit(
        &self,
        source_win_id: WindowId,
        px: i32,
        py: i32,
    ) -> Option<(WindowId, usize)> {
        let source_incognito = self
            .detached_windows
            .get(&source_win_id)
            .map(|d| d.is_incognito)
            .unwrap_or(false);
        let main_id = self.window.id();
        if !source_incognito
            && source_win_id != main_id
            && !self.main_window_hidden
            && !self.tabs.is_empty()
            && let Some(idx) = self.dock_hit_for_window(&self.window, self.tabs.len(), px, py)
        {
            return Some((main_id, idx));
        }
        for (&win_id, detached) in &self.detached_windows {
            if win_id != source_win_id
                && detached.is_incognito == source_incognito
                && !detached.tabs.is_empty()
                && let Some(idx) =
                    self.dock_hit_for_window(&detached.window, detached.tabs.len(), px, py)
            {
                return Some((win_id, idx));
            }
        }
        None
    }

    fn handle_begin_native_drag(&mut self, window_id: WindowId) {
        #[cfg(target_os = "windows")]
        let lbutton_down = win32_is_lbutton_down();
        #[cfg(not(target_os = "windows"))]
        let lbutton_down = true;

        if window_id == self.window.id() {
            if lbutton_down {
                win32_release_capture();
                self.dragging_for_dock = true;
                let _ = self.window.drag_window();
            } else {
                self.dragging_for_dock = false;
                self.window.set_focus();
            }
            return;
        }

        if let Some(detached) = self.detached_windows.get_mut(&window_id) {
            if lbutton_down {
                win32_release_capture();
                detached.dragging_for_dock = true;
                let _ = detached.window.drag_window();
            } else {
                detached.dragging_for_dock = false;
                detached.window.set_focus();
            }
        }
    }

    fn show_tile_overlay_for_window(
        &self,
        window_id: WindowId,
        content: PhysRect,
        hit: crate::tabs::TilePreviewHit,
        scale: f64,
    ) {
        let label = crate::tabs::zone_label(hit.zone, &self.settings.get().language);
        if window_id == self.window.id() {
            show_tile_overlay(
                &self.tile_overlay,
                &self.chrome_ui,
                content,
                hit.preview,
                label,
                scale,
            );
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            show_tile_overlay(
                &detached.tile_overlay,
                &detached.chrome_ui,
                content,
                hit.preview,
                label,
                scale,
            );
        }
    }

    fn hide_tile_overlay_for_window(&self, window_id: WindowId) {
        if window_id == self.window.id() {
            hide_tile_overlay(&self.tile_overlay);
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            hide_tile_overlay(&detached.tile_overlay);
        }
        self.sync_tiled_panes_overlay(window_id);
    }

    fn set_dock_tile_preview(
        &mut self,
        next_target: Option<(WindowId, crate::tabs::TilePreviewHit, PhysRect, f64)>,
    ) {
        let next_key = next_target.map(|(win_id, hit, _, _)| (win_id, hit.target_tab_id, hit.zone));
        if let Some((prev_win, _, _)) = self.dock_tile_target
            && Some(prev_win) != next_key.map(|(w, _, _)| w)
        {
            self.hide_tile_overlay_for_window(prev_win);
        }
        if let Some((target_win, hit, content, scale)) = next_target {
            self.show_tile_overlay_for_window(target_win, content, hit, scale);
        }
        self.dock_tile_target = next_key;
    }

    fn compute_window_tile_hit(
        &self,
        source_win_id: WindowId,
        px: i32,
        py: i32,
    ) -> Option<(WindowId, crate::tabs::TilePreviewHit, PhysRect, f64)> {
        let source_incognito = self
            .detached_windows
            .get(&source_win_id)
            .map(|d| d.is_incognito)
            .unwrap_or(false);
        let main_id = self.window.id();
        if !source_incognito && source_win_id != main_id && !self.main_window_hidden {
            let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
            let (_, content) = self.settings.window_rects_physical(size, scale);
            let screen_rect = screen_content_rect(&self.window, content);
            if px >= screen_rect.x
                && px < screen_rect.x + screen_rect.width as i32
                && py >= screen_rect.y
                && py < screen_rect.y + screen_rect.height as i32
            {
                let lx = content.x + (px - screen_rect.x);
                let ly = content.y + (py - screen_rect.y);
                if let Some(hit) = self.tabs.preview_tile_hit(content, lx, ly, None) {
                    return Some((main_id, hit, content, scale));
                }
            }
        }
        for (&win_id, detached) in &self.detached_windows {
            if win_id == source_win_id || detached.is_incognito != source_incognito {
                continue;
            }
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let (_, content) = self.settings.window_rects_physical(size, scale);
            let screen_rect = screen_content_rect(&detached.window, content);
            if px >= screen_rect.x
                && px < screen_rect.x + screen_rect.width as i32
                && py >= screen_rect.y
                && py < screen_rect.y + screen_rect.height as i32
            {
                let lx = content.x + (px - screen_rect.x);
                let ly = content.y + (py - screen_rect.y);
                if let Some(hit) = detached.tabs.preview_tile_hit(content, lx, ly, None) {
                    return Some((win_id, hit, content, scale));
                }
            }
        }
        None
    }

    fn handle_tab_drag_move(
        &mut self,
        window_id: WindowId,
        tab_id: TabId,
        fallback_sx: f64,
        fallback_sy: f64,
        target: &EventLoopWindowTarget<AppEvent>,
    ) {
        let has_multi_tabs = if window_id == self.window.id() {
            self.tabs.len() > 1 && self.tabs.get(tab_id).is_some()
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            detached.tabs.len() > 1 && detached.tabs.get(tab_id).is_some()
        } else {
            false
        };
        if !has_multi_tabs {
            self.tile_drag_target = None;
            self.hide_tile_overlay_for_window(window_id);
            return;
        }

        #[cfg(target_os = "windows")]
        let (cx, cy) =
            win32_cursor_pos().unwrap_or((fallback_sx.round() as i32, fallback_sy.round() as i32));
        #[cfg(not(target_os = "windows"))]
        let (cx, cy) = (fallback_sx.round() as i32, fallback_sy.round() as i32);

        let (origin, outer_size, content, scale, preview_hit) = if window_id == self.window.id() {
            let Ok(origin) = self.window.outer_position() else {
                return;
            };
            let outer_size = self.window.outer_size();
            let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, self.ai_drawer_open);
            let screen_rect = screen_content_rect(&self.window, content);
            let hit = if self.settings.get().enable_tiling
                && cx >= screen_rect.x
                && cx < screen_rect.x + screen_rect.width as i32
                && cy >= screen_rect.y
                && cy < screen_rect.y + screen_rect.height as i32
            {
                let lx = content.x + (cx - screen_rect.x);
                let ly = content.y + (cy - screen_rect.y);
                self.tabs.preview_tile_hit(content, lx, ly, Some(tab_id))
            } else {
                None
            };
            (origin, outer_size, content, scale, hit)
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            let Ok(origin) = detached.window.outer_position() else {
                return;
            };
            let outer_size = detached.window.outer_size();
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, detached.ai_drawer_open);
            let screen_rect = screen_content_rect(&detached.window, content);
            let hit = if self.settings.get().enable_tiling
                && cx >= screen_rect.x
                && cx < screen_rect.x + screen_rect.width as i32
                && cy >= screen_rect.y
                && cy < screen_rect.y + screen_rect.height as i32
            {
                let lx = content.x + (cx - screen_rect.x);
                let ly = content.y + (cy - screen_rect.y);
                detached
                    .tabs
                    .preview_tile_hit(content, lx, ly, Some(tab_id))
            } else {
                None
            };
            (origin, outer_size, content, scale, hit)
        } else {
            return;
        };

        let margin = 12_i32;
        let outside_window = cx < origin.x - margin
            || cx > origin.x + outer_size.width as i32 + margin
            || cy < origin.y - margin
            || cy > origin.y + outer_size.height as i32 + margin;
        if outside_window && self.settings.get().enable_tab_detach {
            self.tile_drag_target = None;
            self.hide_tile_overlay_for_window(window_id);
            if window_id == self.window.id() {
                self.detach_tab_from_main(tab_id, target, true);
            } else {
                self.detach_tab_from_detached(window_id, tab_id, target, true);
            }
            return;
        }

        if let Some(hit) = preview_hit {
            let resolved_target = if hit.target_tab_id != tab_id {
                Some(hit.target_tab_id)
            } else if window_id == self.window.id() {
                self.tabs.partner_tab_id(tab_id)
            } else {
                self.detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.partner_tab_id(tab_id))
            };
            if let Some(target_id) = resolved_target {
                self.tile_drag_target = Some((window_id, target_id, hit.zone));
                self.show_tile_overlay_for_window(window_id, content, hit, scale);
            } else {
                self.tile_drag_target = None;
                self.hide_tile_overlay_for_window(window_id);
            }
        } else {
            self.tile_drag_target = None;
            self.hide_tile_overlay_for_window(window_id);
        }
    }

    fn handle_tab_drag_end(
        &mut self,
        window_id: WindowId,
        tab_id: TabId,
        fallback_sx: f64,
        fallback_sy: f64,
        _target: &EventLoopWindowTarget<AppEvent>,
    ) {
        self.hide_tile_overlay_for_window(window_id);
        let pending = self.tile_drag_target.take();
        if !self.settings.get().enable_tiling {
            return;
        }

        #[cfg(target_os = "windows")]
        let (cx, cy) =
            win32_cursor_pos().unwrap_or((fallback_sx.round() as i32, fallback_sy.round() as i32));
        #[cfg(not(target_os = "windows"))]
        let (cx, cy) = (fallback_sx.round() as i32, fallback_sy.round() as i32);

        let resolved = if let Some((target_win_id, target_tab_id, zone)) = pending {
            if target_win_id == window_id {
                Some((target_tab_id, zone))
            } else {
                None
            }
        } else if window_id == self.window.id() {
            let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, self.ai_drawer_open);
            let screen_rect = screen_content_rect(&self.window, content);
            if cx >= screen_rect.x
                && cx < screen_rect.x + screen_rect.width as i32
                && cy >= screen_rect.y
                && cy < screen_rect.y + screen_rect.height as i32
            {
                let lx = content.x + (cx - screen_rect.x);
                let ly = content.y + (cy - screen_rect.y);
                self.tabs
                    .preview_tile_hit(content, lx, ly, Some(tab_id))
                    .map(|h| (h.target_tab_id, h.zone))
            } else {
                None
            }
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let (_, raw_content) = self.settings.window_rects_physical(size, scale);
            let content = effective_content_rect(raw_content, scale, detached.ai_drawer_open);
            let screen_rect = screen_content_rect(&detached.window, content);
            if cx >= screen_rect.x
                && cx < screen_rect.x + screen_rect.width as i32
                && cy >= screen_rect.y
                && cy < screen_rect.y + screen_rect.height as i32
            {
                let lx = content.x + (cx - screen_rect.x);
                let ly = content.y + (cy - screen_rect.y);
                detached
                    .tabs
                    .preview_tile_hit(content, lx, ly, Some(tab_id))
                    .map(|h| (h.target_tab_id, h.zone))
            } else {
                None
            }
        } else {
            None
        };

        let Some((raw_target_tab_id, zone)) = resolved else {
            return;
        };
        let target_tab_id = if raw_target_tab_id != tab_id {
            raw_target_tab_id
        } else if window_id == self.window.id() {
            let Some(partner) = self.tabs.partner_tab_id(tab_id) else {
                return;
            };
            partner
        } else if let Some(partner) = self
            .detached_windows
            .get(&window_id)
            .and_then(|d| d.tabs.partner_tab_id(tab_id))
        {
            partner
        } else {
            return;
        };
        if window_id == self.window.id() {
            self.ensure_tab_webview_loaded(tab_id);
            self.ensure_tab_webview_loaded(target_tab_id);
            let area = self.current_content_area();
            if self
                .tabs
                .attach_tab_to_panel_zone(tab_id, target_tab_id, zone, area)
            {
                let visible_ids: Vec<TabId> = self
                    .tabs
                    .visible_tab_rects(PhysRect {
                        x: area.0.round() as i32,
                        y: area.1.round() as i32,
                        width: area.2.max(0.0).round() as u32,
                        height: area.3.max(0.0).round() as u32,
                    })
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect();
                for vid in visible_ids {
                    self.ensure_tab_webview_loaded(vid);
                }
                self.broadcast_tabs();
                self.broadcast_tile_layout();
                self.save_session();
            }
        } else if let Some(detached) = self.detached_windows.get_mut(&window_id) {
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let area = self.settings.content_area_physical(size, scale);
            if detached
                .tabs
                .attach_tab_to_panel_zone(tab_id, target_tab_id, zone, area)
            {
                self.broadcast_detached_tabs(window_id);
                self.emit_detached_active_url(window_id);
                if let Some(d) = self.detached_windows.get(&window_id) {
                    send_event_to_webview(
                        &d.chrome_ui,
                        &HostEvent::TileLayoutUpdated {
                            root: d.tabs.tile_layout_json(),
                            active_id: d.tabs.active_id(),
                        },
                    );
                }
            }
        }
    }

    fn clear_pane_tab_bar_preview(&self, window_id: WindowId) {
        self.send_to_window_chrome(
            window_id,
            &HostEvent::DockPreview {
                active: false,
                insert_index: 0,
            },
        );
        self.send_to_window_chrome(window_id, &HostEvent::DropTargetHighlight { active: false });
    }

    fn show_pane_drag_overlay_for_window(
        &self,
        window_id: WindowId,
        content: PhysRect,
        preview: Option<(PhysRect, &str)>,
        scale: f64,
    ) {
        if window_id == self.window.id() {
            show_pane_drag_overlay(&self.tile_overlay, &self.chrome_ui, content, preview, scale);
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            show_pane_drag_overlay(
                &detached.tile_overlay,
                &detached.chrome_ui,
                content,
                preview,
                scale,
            );
        }
    }

    fn handle_swap_tiled_panes(
        &mut self,
        window_id: WindowId,
        source_tab_id: TabId,
        target_tab_id: TabId,
    ) {
        if source_tab_id == target_tab_id || !self.settings.get().enable_tiling {
            return;
        }
        if window_id == self.window.id() {
            let area = self.current_content_area();
            if self
                .tabs
                .swap_tiled_panes(source_tab_id, target_tab_id, area)
            {
                self.broadcast_tabs();
                self.broadcast_tile_layout();
                self.save_session();
            }
        } else if let Some(detached) = self.detached_windows.get_mut(&window_id) {
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let area = self.settings.content_area_physical(size, scale);
            if detached
                .tabs
                .swap_tiled_panes(source_tab_id, target_tab_id, area)
            {
                self.broadcast_detached_tabs(window_id);
                self.emit_detached_active_url(window_id);
                self.sync_dividers_for_window(window_id);
                self.sync_tiled_panes_overlay(window_id);
                if let Some(d) = self.detached_windows.get(&window_id) {
                    send_event_to_webview(
                        &d.chrome_ui,
                        &HostEvent::TileLayoutUpdated {
                            root: d.tabs.tile_layout_json(),
                            active_id: d.tabs.active_id(),
                        },
                    );
                }
            }
        }
    }

    fn handle_pane_drag_move(
        &mut self,
        window_id: WindowId,
        tab_id: TabId,
        fallback_sx: f64,
        fallback_sy: f64,
        target: &EventLoopWindowTarget<AppEvent>,
    ) {
        let is_tiled_multi = if window_id == self.window.id() {
            let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
            let (_, content) = self.settings.window_rects_physical(size, scale);
            self.tabs.raw_visible_pane_rects(content).len() > 1 && self.tabs.get(tab_id).is_some()
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let (_, content) = self.settings.window_rects_physical(size, scale);
            detached.tabs.raw_visible_pane_rects(content).len() > 1
                && detached.tabs.get(tab_id).is_some()
        } else {
            false
        };
        if !is_tiled_multi {
            self.handle_pane_drag_cancel(window_id, tab_id);
            return;
        }

        #[cfg(target_os = "windows")]
        let (cx, cy) =
            win32_cursor_pos().unwrap_or((fallback_sx.round() as i32, fallback_sy.round() as i32));
        #[cfg(not(target_os = "windows"))]
        let (cx, cy) = (fallback_sx.round() as i32, fallback_sy.round() as i32);

        let (origin, outer_size, content, scale, dock_idx, pane_hit) = if window_id
            == self.window.id()
        {
            let Ok(origin) = self.window.outer_position() else {
                return;
            };
            let outer_size = self.window.outer_size();
            let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
            let (_, content) = self.settings.window_rects_physical(size, scale);
            let dock_idx = self.dock_hit_for_window(&self.window, self.tabs.len(), cx, cy);
            let screen_rect = screen_content_rect(&self.window, content);
            let hit = if dock_idx.is_none()
                && self.settings.get().enable_tiling
                && cx >= screen_rect.x
                && cx < screen_rect.x + screen_rect.width as i32
                && cy >= screen_rect.y
                && cy < screen_rect.y + screen_rect.height as i32
            {
                let lx = content.x + (cx - screen_rect.x);
                let ly = content.y + (cy - screen_rect.y);
                self.tabs.preview_pane_drop_hit(content, lx, ly, tab_id)
            } else {
                None
            };
            (origin, outer_size, content, scale, dock_idx, hit)
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            let Ok(origin) = detached.window.outer_position() else {
                return;
            };
            let outer_size = detached.window.outer_size();
            let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
            let (_, content) = self.settings.window_rects_physical(size, scale);
            let dock_idx = self.dock_hit_for_window(&detached.window, detached.tabs.len(), cx, cy);
            let screen_rect = screen_content_rect(&detached.window, content);
            let hit = if dock_idx.is_none()
                && self.settings.get().enable_tiling
                && cx >= screen_rect.x
                && cx < screen_rect.x + screen_rect.width as i32
                && cy >= screen_rect.y
                && cy < screen_rect.y + screen_rect.height as i32
            {
                let lx = content.x + (cx - screen_rect.x);
                let ly = content.y + (cy - screen_rect.y);
                detached.tabs.preview_pane_drop_hit(content, lx, ly, tab_id)
            } else {
                None
            };
            (origin, outer_size, content, scale, dock_idx, hit)
        } else {
            return;
        };

        let margin = 12_i32;
        let outside_window = cx < origin.x - margin
            || cx > origin.x + outer_size.width as i32 + margin
            || cy < origin.y - margin
            || cy > origin.y + outer_size.height as i32 + margin;
        if outside_window && self.settings.get().enable_tab_detach {
            self.pane_drag_target = None;
            self.clear_pane_tab_bar_preview(window_id);
            self.hide_tile_overlay_for_window(window_id);
            win32_release_capture();
            if window_id == self.window.id() {
                self.detach_tab_from_main(tab_id, target, true);
            } else {
                self.detach_tab_from_detached(window_id, tab_id, target, true);
            }
            return;
        }

        let prev_was_untile = matches!(
            self.pane_drag_target,
            Some((prev_win, _, PaneDragDrop::Untile)) if prev_win == window_id
        );

        if let Some(insert_index) = dock_idx {
            self.pane_drag_target = Some((window_id, tab_id, PaneDragDrop::Untile));
            self.send_to_window_chrome(
                window_id,
                &HostEvent::DockPreview {
                    active: true,
                    insert_index,
                },
            );
            self.send_to_window_chrome(window_id, &HostEvent::DropTargetHighlight { active: true });
            self.show_pane_drag_overlay_for_window(window_id, content, None, scale);
            return;
        }

        if prev_was_untile {
            self.clear_pane_tab_bar_preview(window_id);
        }

        match pane_hit {
            Some(crate::tabs::PaneDropHit::Swap {
                target_tab_id,
                preview,
            }) => {
                self.pane_drag_target =
                    Some((window_id, tab_id, PaneDragDrop::Swap(target_tab_id)));
                self.show_pane_drag_overlay_for_window(
                    window_id,
                    content,
                    Some((preview, "swap")),
                    scale,
                );
            }
            Some(crate::tabs::PaneDropHit::Split {
                target_tab_id,
                zone,
                preview,
            }) => {
                self.pane_drag_target =
                    Some((window_id, tab_id, PaneDragDrop::Split(target_tab_id, zone)));
                let label = crate::tabs::zone_label(zone, &self.settings.get().language);
                self.show_pane_drag_overlay_for_window(
                    window_id,
                    content,
                    Some((preview, label)),
                    scale,
                );
            }
            None => {
                self.pane_drag_target = None;
                self.show_pane_drag_overlay_for_window(window_id, content, None, scale);
            }
        }
    }

    fn handle_pane_drag_end(
        &mut self,
        window_id: WindowId,
        tab_id: TabId,
        fallback_sx: f64,
        fallback_sy: f64,
        _target: &EventLoopWindowTarget<AppEvent>,
    ) {
        self.clear_pane_tab_bar_preview(window_id);
        self.hide_tile_overlay_for_window(window_id);
        let pending = self.pane_drag_target.take();

        #[cfg(target_os = "windows")]
        let (cx, cy) =
            win32_cursor_pos().unwrap_or((fallback_sx.round() as i32, fallback_sy.round() as i32));
        #[cfg(not(target_os = "windows"))]
        let (cx, cy) = (fallback_sx.round() as i32, fallback_sy.round() as i32);

        let drop_action = if let Some((target_win, src_id, action)) = pending
            && target_win == window_id
            && src_id == tab_id
        {
            Some(action)
        } else if window_id == self.window.id() {
            if self
                .dock_hit_for_window(&self.window, self.tabs.len(), cx, cy)
                .is_some()
            {
                Some(PaneDragDrop::Untile)
            } else {
                let (size, _, scale) = win32_client_size_dpi_scale(&self.window);
                let (_, content) = self.settings.window_rects_physical(size, scale);
                let screen_rect = screen_content_rect(&self.window, content);
                if cx >= screen_rect.x
                    && cx < screen_rect.x + screen_rect.width as i32
                    && cy >= screen_rect.y
                    && cy < screen_rect.y + screen_rect.height as i32
                {
                    let lx = content.x + (cx - screen_rect.x);
                    let ly = content.y + (cy - screen_rect.y);
                    self.tabs
                        .preview_pane_drop_hit(content, lx, ly, tab_id)
                        .map(|h| match h {
                            crate::tabs::PaneDropHit::Swap { target_tab_id, .. } => {
                                PaneDragDrop::Swap(target_tab_id)
                            }
                            crate::tabs::PaneDropHit::Split {
                                target_tab_id,
                                zone,
                                ..
                            } => PaneDragDrop::Split(target_tab_id, zone),
                        })
                } else {
                    None
                }
            }
        } else if let Some(detached) = self.detached_windows.get(&window_id) {
            if self
                .dock_hit_for_window(&detached.window, detached.tabs.len(), cx, cy)
                .is_some()
            {
                Some(PaneDragDrop::Untile)
            } else {
                let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
                let (_, content) = self.settings.window_rects_physical(size, scale);
                let screen_rect = screen_content_rect(&detached.window, content);
                if cx >= screen_rect.x
                    && cx < screen_rect.x + screen_rect.width as i32
                    && cy >= screen_rect.y
                    && cy < screen_rect.y + screen_rect.height as i32
                {
                    let lx = content.x + (cx - screen_rect.x);
                    let ly = content.y + (cy - screen_rect.y);
                    detached
                        .tabs
                        .preview_pane_drop_hit(content, lx, ly, tab_id)
                        .map(|h| match h {
                            crate::tabs::PaneDropHit::Swap { target_tab_id, .. } => {
                                PaneDragDrop::Swap(target_tab_id)
                            }
                            crate::tabs::PaneDropHit::Split {
                                target_tab_id,
                                zone,
                                ..
                            } => PaneDragDrop::Split(target_tab_id, zone),
                        })
                } else {
                    None
                }
            }
        } else {
            None
        };

        let Some(action) = drop_action else {
            return;
        };

        match action {
            PaneDragDrop::Untile => {
                if window_id == self.window.id() {
                    self.ensure_tab_webview_loaded(tab_id);
                    self.resume_and_cancel_suspend(tab_id);
                    let area = self.current_content_area();
                    if self.tabs.untile_tab(tab_id, area) {
                        if let Some(active) = self.tabs.active_tab() {
                            self.send_to_chrome(&HostEvent::UrlChanged {
                                tab_id: active.id,
                                url: active.url.clone(),
                                title: active.title.clone(),
                                is_transparent: active.is_transparent,
                            });
                            self.emit_adblock_stats(active.id, &active.url);
                        }
                        self.schedule_suspend_for_hidden_tabs();
                        self.broadcast_tabs();
                        self.broadcast_tile_layout();
                        self.save_session();
                    }
                } else {
                    let area = {
                        let Some(detached) = self.detached_windows.get(&window_id) else {
                            return;
                        };
                        let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
                        self.settings.content_area_physical(size, scale)
                    };
                    if let Some(detached) = self.detached_windows.get_mut(&window_id)
                        && detached.tabs.untile_tab(tab_id, area)
                    {
                        self.broadcast_detached_tabs(window_id);
                        self.emit_detached_active_url(window_id);
                        self.sync_dividers_for_window(window_id);
                        self.sync_tiled_panes_overlay(window_id);
                    }
                }
            }
            PaneDragDrop::Swap(target_tab_id) => {
                self.handle_swap_tiled_panes(window_id, tab_id, target_tab_id);
            }
            PaneDragDrop::Split(target_tab_id, zone) => {
                if !self.settings.get().enable_tiling {
                    return;
                }
                if window_id == self.window.id() {
                    let area = self.current_content_area();
                    if self
                        .tabs
                        .attach_tab_to_panel_zone(tab_id, target_tab_id, zone, area)
                    {
                        self.broadcast_tabs();
                        self.broadcast_tile_layout();
                        self.save_session();
                    }
                } else if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
                    let area = self.settings.content_area_physical(size, scale);
                    if detached
                        .tabs
                        .attach_tab_to_panel_zone(tab_id, target_tab_id, zone, area)
                    {
                        self.broadcast_detached_tabs(window_id);
                        self.emit_detached_active_url(window_id);
                        self.sync_dividers_for_window(window_id);
                        self.sync_tiled_panes_overlay(window_id);
                        if let Some(d) = self.detached_windows.get(&window_id) {
                            send_event_to_webview(
                                &d.chrome_ui,
                                &HostEvent::TileLayoutUpdated {
                                    root: d.tabs.tile_layout_json(),
                                    active_id: d.tabs.active_id(),
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    fn handle_pane_drag_cancel(&mut self, window_id: WindowId, _tab_id: TabId) {
        if self.pane_drag_target.map(|(w, _, _)| w) == Some(window_id) {
            self.pane_drag_target = None;
        }
        self.clear_pane_tab_bar_preview(window_id);
        self.hide_tile_overlay_for_window(window_id);
    }

    fn reattach_window_tab_in_tile(
        &mut self,
        source_win_id: WindowId,
        target_win_id: WindowId,
        target_tab_id: TabId,
        zone: crate::ipc::DockZone,
    ) {
        self.set_dock_preview(None);
        self.set_dock_tile_preview(None);
        if source_win_id == target_win_id {
            return;
        }

        let tab_data = self
            .detached_windows
            .get(&source_win_id)
            .filter(|d| d.tabs.len() == 1)
            .and_then(|d| d.tabs.active_tab())
            .map(|t| (t.id, t.url.clone(), t.title.clone()));
        let Some((source_tab_id, url, title)) = tab_data else {
            return;
        };

        let transferred_ok = if target_win_id == self.window.id() {
            if let Ok(new_id) = self.create_tab(&url) {
                self.tabs.update_title(new_id, &title);
                let area = self.current_content_area();
                let _ = self
                    .tabs
                    .attach_tab_to_panel_zone(new_id, target_tab_id, zone, area);
                if let Some(tab) = self.tabs.get(new_id) {
                    self.send_to_chrome(&HostEvent::UrlChanged {
                        tab_id: tab.id,
                        url: tab.url.clone(),
                        title: tab.title.clone(),
                        is_transparent: tab.is_transparent,
                    });
                    self.emit_adblock_stats(tab.id, &tab.url);
                }
                self.broadcast_tabs();
                self.broadcast_tile_layout();
                self.save_session();
                true
            } else {
                false
            }
        } else if let Some(new_id) = self.create_detached_tab(target_win_id, &url) {
            self.reveal_incognito_tab(target_win_id, new_id);
            if let Some(target) = self.detached_windows.get_mut(&target_win_id) {
                target.tabs.update_title(new_id, &title);
                let (size, _, scale) = win32_client_size_dpi_scale(&target.window);
                let area = self.settings.content_area_physical(size, scale);
                let _ = target
                    .tabs
                    .attach_tab_to_panel_zone(new_id, target_tab_id, zone, area);
                if let Some(tab) = target.tabs.get(new_id) {
                    send_event_to_webview(
                        &target.chrome_ui,
                        &HostEvent::UrlChanged {
                            tab_id: tab.id,
                            url: tab.url.clone(),
                            title: tab.title.clone(),
                            is_transparent: tab.is_transparent,
                        },
                    );
                }
            }
            self.broadcast_detached_tabs(target_win_id);
            true
        } else {
            false
        };

        if !transferred_ok {
            return;
        }

        let close_source = true;
        cancel_pending_fts_capture_for_tab(source_tab_id);
        if close_source {
            self.destroy_detached_window(source_win_id);
        }

        self.reconcile_window_geometry(target_win_id);
        if target_win_id == self.window.id() {
            Self::bring_window_to_foreground(&self.window);
            self.tabs.focus_active();
        } else if let Some(target) = self.detached_windows.get(&target_win_id) {
            Self::bring_window_to_foreground(&target.window);
            target.tabs.focus_active();
        }
    }

    fn handle_window_drag_ended(&mut self, source_win_id: WindowId) {
        self.set_dock_preview(None);
        self.set_dock_tile_preview(None);
        if source_win_id == self.window.id() {
            self.dragging_for_dock = false;
            self.schedule_reconcile_cycle(source_win_id);
            return;
        }
        let is_single_tab_detached =
            if let Some(detached) = self.detached_windows.get_mut(&source_win_id) {
                detached.dragging_for_dock = false;
                detached.tabs.len() == 1
            } else {
                false
            };
        if !is_single_tab_detached {
            self.schedule_reconcile_cycle(source_win_id);
            return;
        }
        #[cfg(target_os = "windows")]
        if let Some((cx, cy)) = win32_cursor_pos() {
            if let Some((target_win_id, insert_index)) =
                self.compute_dock_hit(source_win_id, cx, cy)
                && target_win_id != source_win_id
            {
                self.reattach_window_tab_at(source_win_id, target_win_id, insert_index);
                return;
            }
            if self.settings.get().enable_tiling
                && let Some((target_win_id, hit, _, _)) =
                    self.compute_window_tile_hit(source_win_id, cx, cy)
                && target_win_id != source_win_id
            {
                self.reattach_window_tab_in_tile(
                    source_win_id,
                    target_win_id,
                    hit.target_tab_id,
                    hit.zone,
                );
                return;
            }
        }
        self.schedule_reconcile_cycle(source_win_id);
    }

    fn emit_detached_active_url(&self, window_id: WindowId) {
        if let Some(detached) = self.detached_windows.get(&window_id)
            && let Some(tab) = detached.tabs.active_tab()
        {
            send_event_to_webview(
                &detached.chrome_ui,
                &HostEvent::UrlChanged {
                    tab_id: tab.id,
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    is_transparent: tab.is_transparent,
                },
            );
        }
    }

    fn execute_detached_shortcut_action(
        &mut self,
        window_id: WindowId,
        action: shortcuts::ShortcutAction,
        target: &EventLoopWindowTarget<AppEvent>,
    ) -> FlowAction {
        match action {
            shortcuts::ShortcutAction::NewTab => {
                if let Some(tab_id) = self.create_detached_tab(window_id, APP_NEWTAB_URL) {
                    self.pending_omnibox_focus.insert(window_id, tab_id);
                    self.broadcast_detached_tabs(window_id);
                    self.emit_detached_active_url(window_id);
                    if let Some(detached) = self.detached_windows.get(&window_id) {
                        let _ = detached.chrome_ui.focus();
                        let _ = detached.chrome_ui.evaluate_script(
                            "window.__rustyNavReceive && window.__rustyNavReceive({type:\"FocusOmnibox\"});",
                        );
                    }
                }
            }
            shortcuts::ShortcutAction::CloseActiveTab => {
                let active_id = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_id());
                if let Some(tab_id) = active_id {
                    let is_pinned = self
                        .detached_windows
                        .get(&window_id)
                        .map(|d| d.tabs.is_tab_pinned(tab_id))
                        .unwrap_or(false);
                    if is_pinned {
                        return FlowAction::Continue;
                    }
                    let should_close =
                        if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                            let (size, scale) = win32_client_size_and_scale(&detached.window);
                            let area = self.settings.content_area_physical(size, scale);
                            let _ = detached.tabs.close_tab(tab_id, area);
                            cancel_pending_fts_capture_for_tab(tab_id);
                            detached.tabs.is_empty()
                        } else {
                            false
                        };
                    if should_close {
                        self.destroy_detached_window(window_id);
                        if self.main_window_hidden && self.detached_windows.is_empty() {
                            self.close_all_popups();
                            return FlowAction::Exit;
                        }
                    } else {
                        self.broadcast_detached_tabs(window_id);
                        self.emit_detached_active_url(window_id);
                    }
                }
            }
            shortcuts::ShortcutAction::Reload => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"Reload"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::HardReload => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"HardReload"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::StopLoading => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"StopLoading"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::Back => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"Back"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::Forward => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"Forward"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::FocusOmnibox => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    let _ = detached.chrome_ui.focus();
                    let _ = detached.chrome_ui.evaluate_script(
                        "window.__rustyNavReceive && window.__rustyNavReceive({type:\"FocusOmnibox\"});",
                    );
                }
            }
            shortcuts::ShortcutAction::OpenFind => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    let _ = detached.chrome_ui.focus();
                    let _ = detached.chrome_ui.evaluate_script(
                        "window.__rustyNavReceive && window.__rustyNavReceive({type:\"OpenFind\"});",
                    );
                }
            }
            shortcuts::ShortcutAction::OpenCommandPalette => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    let _ = detached.chrome_ui.focus();
                    let _ = detached.chrome_ui.evaluate_script(
                        "window.__rustyNavReceive && window.__rustyNavReceive({type:\"OpenCommandPalette\"});",
                    );
                }
            }
            shortcuts::ShortcutAction::ToggleDevTools => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"ToggleDevTools"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::ToggleAlwaysOnTop => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"ToggleAlwaysOnTop"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::NewIncognitoWindow => {
                self.open_incognito_window(target);
            }
            shortcuts::ShortcutAction::NextTab | shortcuts::ShortcutAction::PrevTab => {
                let delta = if matches!(action, shortcuts::ShortcutAction::NextTab) {
                    1
                } else {
                    -1
                };
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && let Some(next_id) = detached.tabs.cycle_tab_id(delta)
                {
                    let (size, scale) = win32_client_size_and_scale(&detached.window);
                    let bounds = self
                        .settings
                        .window_rects_physical(size, scale)
                        .1
                        .to_wry_rect();
                    let _ = detached.tabs.switch_to(next_id, bounds);
                    self.broadcast_detached_tabs(window_id);
                    self.emit_detached_active_url(window_id);
                }
            }
            shortcuts::ShortcutAction::SwitchTabIndex(idx) => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && let Some(next_id) = detached.tabs.tab_id_at_index(idx)
                {
                    let (size, scale) = win32_client_size_and_scale(&detached.window);
                    let bounds = self
                        .settings
                        .window_rects_physical(size, scale)
                        .1
                        .to_wry_rect();
                    let _ = detached.tabs.switch_to(next_id, bounds);
                    self.broadcast_detached_tabs(window_id);
                    self.emit_detached_active_url(window_id);
                }
            }
            shortcuts::ShortcutAction::ZoomIn => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"SetZoom","delta":0.1}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::ZoomOut => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"SetZoom","delta":-0.1}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::ResetZoom => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"ResetZoom"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::CopyCleanUrl => {
                return self.handle_detached_ipc(
                    window_id,
                    WebViewSource::ChromeUi,
                    r#"{"type":"CopyCleanUrl"}"#,
                    target,
                );
            }
            shortcuts::ShortcutAction::CaptureScreenshot => {
                self.trigger_screenshot_for_window(window_id);
            }
            shortcuts::ShortcutAction::ToggleStickyNotes => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    send_event_to_webview(&detached.chrome_ui, &HostEvent::ToggleStickyNotes);
                }
            }
            shortcuts::ShortcutAction::ToggleSiteControl => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    send_event_to_webview(&detached.chrome_ui, &HostEvent::ToggleSiteControl);
                }
            }
            shortcuts::ShortcutAction::ToggleMcpPanel => {
                let mcp_enabled = self.settings.get().mcp_enabled;
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    let err = if !mcp_enabled {
                        "Enable local MCP server in Settings -> Security first"
                    } else if detached.is_incognito {
                        "InPrivate tabs cannot be authorized for MCP"
                    } else {
                        "MCP authorization is restricted to the main window"
                    };
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &HostEvent::McpPanelAuthChanged {
                            tab_id: detached.tabs.active_id(),
                            authorized: false,
                            count: self.mcp_server.authorized_count(),
                            is_incognito: detached.is_incognito,
                            error: Some(err.to_string()),
                        },
                    );
                }
            }
            shortcuts::ShortcutAction::ToggleLocalAi => {
                let mut should_send = false;
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && !detached.is_incognito
                {
                    detached.ai_drawer_open = !detached.ai_drawer_open;
                    should_send = true;
                }
                if should_send {
                    self.reconcile_window_geometry(window_id);
                    self.sync_tiled_panes_overlay(window_id);
                    if let Some(detached) = self.detached_windows.get(&window_id) {
                        send_event_to_webview(
                            &detached.chrome_ui,
                            &HostEvent::ToggleLocalAiDrawer,
                        );
                    }
                }
            }
            _ => {}
        }
        FlowAction::Continue
    }

    fn reattach_window_tab_at(
        &mut self,
        source_win_id: WindowId,
        target_win_id: WindowId,
        insert_index: usize,
    ) {
        self.set_dock_preview(None);
        if source_win_id == target_win_id {
            return;
        }

        let tab_data = self
            .detached_windows
            .get(&source_win_id)
            .filter(|d| d.tabs.len() == 1)
            .and_then(|d| d.tabs.active_tab())
            .map(|t| (t.id, t.url.clone(), t.title.clone()));
        let Some((source_tab_id, url, title)) = tab_data else {
            return;
        };

        let transferred_ok = if target_win_id == self.window.id() {
            if let Ok(new_id) = self.create_tab(&url) {
                self.tabs.reorder_tab(new_id, insert_index);
                self.tabs.update_title(new_id, &title);
                if let Some(tab) = self.tabs.get(new_id) {
                    self.send_to_chrome(&HostEvent::UrlChanged {
                        tab_id: tab.id,
                        url: tab.url.clone(),
                        title: tab.title.clone(),
                        is_transparent: tab.is_transparent,
                    });
                    self.emit_adblock_stats(tab.id, &tab.url);
                }
                self.broadcast_tabs();
                self.broadcast_tile_layout();
                self.save_session();
                true
            } else {
                false
            }
        } else if let Some(new_id) = self.create_detached_tab(target_win_id, &url) {
            self.reveal_incognito_tab(target_win_id, new_id);
            if let Some(target) = self.detached_windows.get_mut(&target_win_id) {
                target.tabs.reorder_tab(new_id, insert_index);
                target.tabs.update_title(new_id, &title);
                if let Some(tab) = target.tabs.get(new_id) {
                    send_event_to_webview(
                        &target.chrome_ui,
                        &HostEvent::UrlChanged {
                            tab_id: tab.id,
                            url: tab.url.clone(),
                            title: tab.title.clone(),
                            is_transparent: tab.is_transparent,
                        },
                    );
                }
            }
            self.broadcast_detached_tabs(target_win_id);
            true
        } else {
            false
        };

        if !transferred_ok {
            return;
        }

        cancel_pending_fts_capture_for_tab(source_tab_id);
        self.destroy_detached_window(source_win_id);

        self.reconcile_window_geometry(target_win_id);
        if target_win_id == self.window.id() {
            Self::bring_window_to_foreground(&self.window);
            self.tabs.focus_active();
        } else if let Some(target) = self.detached_windows.get(&target_win_id) {
            Self::bring_window_to_foreground(&target.window);
            target.tabs.focus_active();
        }
    }

    fn handle_detached_ipc(
        &mut self,
        window_id: WindowId,
        source: WebViewSource,
        raw: &str,
        target: &EventLoopWindowTarget<AppEvent>,
    ) -> FlowAction {
        let Ok(command) = UiCommand::parse(raw) else {
            return FlowAction::Continue;
        };

        let source_tab_url = match source {
            WebViewSource::Tab(tab_id) => self
                .detached_windows
                .get(&window_id)
                .and_then(|d| d.tabs.get(tab_id))
                .map(|t| t.url.as_str()),
            _ => None,
        };
        if !security::is_command_allowed_from_origin(source, source_tab_url, &command) {
            eprintln!("[security] Blocked unauthorized detached IPC command from {source:?}");
            return FlowAction::Continue;
        }

        match command {
            UiCommand::GetSettings => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &build_settings_updated_event(self.settings.get()),
                    );
                }
            }
            UiCommand::SetBackdropMode { mode } => {
                let updated = self.settings.set_backdrop_mode(&self.storage, mode);
                self.apply_backdrop_mode_live(updated.backdrop_mode);
                let main_id = self.window.id();
                self.reconcile_window_geometry(main_id);
                let detached_ids: Vec<WindowId> = self.detached_windows.keys().copied().collect();
                for win_id in detached_ids {
                    self.reconcile_window_geometry(win_id);
                }
                self.broadcast_settings(&updated);
                self.mark_sync_dirty();
            }
            UiCommand::NewTab { url } => {
                let cleaned_opt = url.as_deref().map(str::trim).filter(|raw| !raw.is_empty());
                let resolved = cleaned_opt
                    .map(|raw_url| self.search.resolve_input(raw_url))
                    .unwrap_or_else(|| APP_NEWTAB_URL.to_string());
                let is_empty_newtab = cleaned_opt.is_none() || resolved == APP_NEWTAB_URL;
                if let Some(tab_id) = self.create_detached_tab(window_id, &resolved) {
                    self.broadcast_detached_tabs(window_id);
                    if is_empty_newtab {
                        self.pending_omnibox_focus.insert(window_id, tab_id);
                        if let Some(detached) = self.detached_windows.get(&window_id) {
                            send_event_to_webview(
                                &detached.chrome_ui,
                                &HostEvent::UrlChanged {
                                    tab_id,
                                    url: APP_NEWTAB_URL.to_string(),
                                    title: "New Tab".to_string(),
                                    is_transparent: true,
                                },
                            );
                            let _ = detached.chrome_ui.focus();
                            let _ = detached.chrome_ui.evaluate_script(
                                "window.__rustyNavReceive && window.__rustyNavReceive({type:\"FocusOmnibox\"});",
                            );
                        }
                    }
                }
            }
            UiCommand::SwitchTab { id } => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    let (cx, cy, cw, ch) = self.settings.content_area_physical(
                        detached.window.inner_size(),
                        detached.window.scale_factor(),
                    );
                    let bounds = Rect {
                        position: wry::dpi::PhysicalPosition::new(
                            cx.round() as i32,
                            cy.round() as i32,
                        )
                        .into(),
                        size: wry::dpi::PhysicalSize::new(
                            cw.max(0.0).round() as u32,
                            ch.max(0.0).round() as u32,
                        )
                        .into(),
                    };
                    if detached.tabs.switch_to(id, bounds).is_some() {
                        let _ = detached.tabs.clear_hibernated(id);
                        if let Some(tab) = detached.tabs.get(id)
                            && let Some(wv) = tab.webview.as_ref()
                        {
                            resume_webview(wv);
                        }
                        detached.tabs.focus_active();
                        if let Some(tab) = detached.tabs.get(id) {
                            let tab_id = tab.id;
                            let url_copy = tab.url.clone();
                            send_event_to_webview(
                                &detached.chrome_ui,
                                &HostEvent::UrlChanged {
                                    tab_id,
                                    url: tab.url.clone(),
                                    title: tab.title.clone(),
                                    is_transparent: tab.is_transparent,
                                },
                            );
                            self.emit_detached_domain_knowledge_state(window_id, &url_copy);
                            self.emit_detached_adblock_stats(window_id, tab_id, &url_copy);
                        }
                        self.broadcast_detached_tabs(window_id);
                    }
                }
            }
            UiCommand::CloseTab { id } => {
                let empty = if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    let (size, scale) = win32_client_size_and_scale(&detached.window);
                    let area = self.settings.content_area_physical(size, scale);
                    let _ = detached.tabs.close_tab(id, area);
                    cancel_pending_fts_capture_for_tab(id);
                    detached.tabs.is_empty()
                } else {
                    false
                };
                if empty {
                    self.destroy_detached_window(window_id);
                    if self.main_window_hidden && self.detached_windows.is_empty() {
                        self.close_all_popups();
                        return FlowAction::Exit;
                    }
                } else {
                    self.broadcast_detached_tabs(window_id);
                    self.emit_detached_active_url(window_id);
                }
            }
            UiCommand::Navigate { url } => {
                let resolved = self.search.resolve_input(&url);
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && let Some(active_id) = detached.tabs.active_id()
                {
                    let transparent = is_transparent_url(&resolved);
                    if let Some(tab) = detached.tabs.get(active_id)
                        && let Some(wv) = tab.webview.as_ref()
                    {
                        apply_tab_surface(wv, transparent);
                        let _ = wv.load_url(&platform_load_url(&resolved));
                    }
                    if let Some((norm, title, is_transparent)) =
                        detached.tabs.update_url(active_id, &resolved)
                    {
                        send_event_to_webview(
                            &detached.chrome_ui,
                            &HostEvent::UrlChanged {
                                tab_id: active_id,
                                url: norm,
                                title,
                                is_transparent,
                            },
                        );
                    }
                    self.broadcast_detached_tabs(window_id);
                }
            }
            UiCommand::Back => {
                if let Some(wv) = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_tab())
                    .and_then(|t| t.webview.as_ref())
                {
                    if let Err(err) = wv.go_back() {
                        eprintln!("[NavIto] Detached back navigation error: {err}");
                    }
                    move_webview_focus_programmatic(wv);
                }
            }
            UiCommand::Forward => {
                if let Some(wv) = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_tab())
                    .and_then(|t| t.webview.as_ref())
                {
                    if let Err(err) = wv.go_forward() {
                        eprintln!("[NavIto] Detached forward navigation error: {err}");
                    }
                    move_webview_focus_programmatic(wv);
                }
            }
            UiCommand::CopyCleanUrl => {
                if let Some(detached) = self.detached_windows.get(&window_id)
                    && let Some(active) = detached.tabs.active_tab()
                {
                    let clean = security::strip_tracking_params(&active.url);
                    match copy_text_to_clipboard(&clean) {
                        Ok(()) => {
                            send_event_to_webview(
                                &detached.chrome_ui,
                                &HostEvent::CleanUrlCopied { url: clean },
                            );
                        }
                        Err(err) => {
                            eprintln!("[NavIto] Detached clipboard copy failed: {err}");
                        }
                    }
                }
            }
            UiCommand::Reload => {
                if let Some(tab) = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_tab())
                    && let Some(wv) = tab.webview.as_ref()
                {
                    if is_internal_url(&tab.url) {
                        let _ = wv.load_url(&platform_load_url(&tab.url));
                    } else {
                        let _ = wv.reload();
                    }
                }
            }
            UiCommand::HardReload => {
                if let Some(tab) = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_tab())
                    && let Some(wv) = tab.webview.as_ref()
                {
                    if is_internal_url(&tab.url) {
                        let _ = wv.load_url(&platform_load_url(&tab.url));
                    } else {
                        hard_reload_webview(wv);
                    }
                }
            }
            UiCommand::StopLoading => {
                if let Some(detached) = self.detached_windows.get(&window_id)
                    && let Some(tab) = detached.tabs.active_tab()
                {
                    if let Some(wv) = tab.webview.as_ref() {
                        stop_webview_loading(wv);
                    }
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &HostEvent::TabLoadingChanged {
                            tab_id: tab.id,
                            is_loading: false,
                        },
                    );
                }
            }
            UiCommand::ReorderTab { tab_id, new_index } => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && detached.tabs.reorder_tab(tab_id, new_index)
                {
                    self.broadcast_detached_tabs(window_id);
                }
            }
            UiCommand::UntileTab { tab_id } => {
                let area = {
                    let Some(detached) = self.detached_windows.get(&window_id) else {
                        return FlowAction::Continue;
                    };
                    let (size, scale) = win32_client_size_and_scale(&detached.window);
                    let c = self.settings.window_rects_physical(size, scale).1;
                    (c.x as f64, c.y as f64, c.width as f64, c.height as f64)
                };
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && detached.tabs.untile_tab(tab_id, area)
                {
                    self.broadcast_detached_tabs(window_id);
                    self.emit_detached_active_url(window_id);
                    self.sync_dividers_for_window(window_id);
                    self.sync_tiled_panes_overlay(window_id);
                }
            }
            UiCommand::DetachTab { tab_id, .. } => {
                if self.settings.get().enable_tab_detach {
                    win32_release_capture();
                    self.detach_tab_from_detached(window_id, tab_id, target, true);
                }
            }
            UiCommand::MoveTabToNewWindow { tab_id } => {
                self.detach_tab_from_detached(window_id, tab_id, target, false);
            }
            UiCommand::TabDragMove {
                tab_id,
                screen_x,
                screen_y,
            } => {
                self.handle_tab_drag_move(window_id, tab_id, screen_x, screen_y, target);
            }
            UiCommand::TabDragEnd {
                tab_id,
                screen_x,
                screen_y,
            } => {
                self.handle_tab_drag_end(window_id, tab_id, screen_x, screen_y, target);
            }
            UiCommand::SwapTiledPanes {
                source_tab_id,
                target_tab_id,
            } => {
                self.handle_swap_tiled_panes(window_id, source_tab_id, target_tab_id);
            }
            UiCommand::PaneDragMove {
                tab_id,
                screen_x,
                screen_y,
            } => {
                self.handle_pane_drag_move(window_id, tab_id, screen_x, screen_y, target);
            }
            UiCommand::PaneDragEnd {
                tab_id,
                screen_x,
                screen_y,
            } => {
                self.handle_pane_drag_end(window_id, tab_id, screen_x, screen_y, target);
            }
            UiCommand::PaneDragCancel { tab_id } => {
                self.handle_pane_drag_cancel(window_id, tab_id);
            }
            UiCommand::TileAttachTab { tab_id, zone } => {
                if self.settings.get().enable_tiling
                    && let Some(detached) = self.detached_windows.get_mut(&window_id)
                {
                    let (size, _, scale) = win32_client_size_dpi_scale(&detached.window);
                    let area = self.settings.content_area_physical(size, scale);
                    if detached.tabs.attach_tab_to_zone(tab_id, zone, area) {
                        self.broadcast_detached_tabs(window_id);
                        self.emit_detached_active_url(window_id);
                        self.sync_dividers_for_window(window_id);
                        if let Some(d) = self.detached_windows.get(&window_id) {
                            send_event_to_webview(
                                &d.chrome_ui,
                                &HostEvent::TileLayoutUpdated {
                                    root: d.tabs.tile_layout_json(),
                                    active_id: d.tabs.active_id(),
                                },
                            );
                        }
                    }
                }
            }
            UiCommand::SetSplitRatio { split_id, ratio } => {
                self.handle_split_ratio_event(window_id, split_id, ratio, true);
            }
            UiCommand::WindowMinimize => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    detached.window.set_minimized(true);
                }
            }
            UiCommand::WindowMaximize => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    detached
                        .window
                        .set_maximized(!detached.window.is_maximized());
                    self.handle_resize(window_id, detached.window.inner_size());
                }
            }
            UiCommand::WindowDrag => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    let _ = detached.window.drag_window();
                }
            }
            UiCommand::StartSingleTabDrag => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    win32_release_capture();
                    detached.dragging_for_dock = true;
                    let _ = self
                        .proxy
                        .send_event(AppEvent::BeginNativeDrag { window_id });
                }
            }
            UiCommand::WindowClose => {
                self.destroy_detached_window(window_id);
                if self.main_window_hidden && self.detached_windows.is_empty() {
                    self.close_all_popups();
                    return FlowAction::Exit;
                }
            }
            UiCommand::Shortcut { action, index } => {
                if let Some(act) = map_ipc_shortcut(&action, index) {
                    return self.execute_detached_shortcut_action(window_id, act, target);
                }
            }
            UiCommand::NewIncognitoWindow => {
                self.open_incognito_window(target);
            }
            UiCommand::ToggleDevTools => {
                if let Some(wv) = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_tab())
                    .and_then(|t| t.webview.as_ref())
                {
                    toggle_webview_devtools(wv);
                }
            }
            UiCommand::SetZoom { delta } => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && let Some(active) = detached.tabs.active_tab()
                {
                    let active_id = active.id;
                    let domain = adblock_engine::extract_domain(&active.url);
                    let internal = is_internal_url(&active.url);
                    let next = security::validate_zoom_factor(active.zoom_factor + delta);
                    if let Some(wv) = active.webview.as_ref() {
                        let _ = wv.zoom(next);
                    }
                    detached.tabs.set_zoom(active_id, next);
                    if !internal {
                        let _ = self.storage.set_domain_zoom(&domain, next);
                    }
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &HostEvent::ZoomChanged {
                            domain,
                            factor: next,
                            percent: (next * 100.0).round() as u32,
                        },
                    );
                }
            }
            UiCommand::ResetZoom => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && let Some(active) = detached.tabs.active_tab()
                {
                    let active_id = active.id;
                    let domain = adblock_engine::extract_domain(&active.url);
                    let internal = is_internal_url(&active.url);
                    if let Some(wv) = active.webview.as_ref() {
                        let _ = wv.zoom(1.0);
                    }
                    detached.tabs.set_zoom(active_id, 1.0);
                    if !internal {
                        let _ = self.storage.set_domain_zoom(&domain, 1.0);
                    }
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &HostEvent::ZoomChanged {
                            domain,
                            factor: 1.0,
                            percent: 100,
                        },
                    );
                }
            }
            UiCommand::ToggleAlwaysOnTop => {
                if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    detached.is_always_on_top = !detached.is_always_on_top;
                    detached.window.set_always_on_top(detached.is_always_on_top);
                    send_event_to_webview(
                        &detached.chrome_ui,
                        &HostEvent::WindowModeChanged {
                            is_incognito: detached.is_incognito,
                            always_on_top: detached.is_always_on_top,
                        },
                    );
                }
            }
            UiCommand::NewWindow => {
                let pos = self
                    .detached_windows
                    .get(&window_id)
                    .map(|d| self.compute_detached_position(&d.window, false))
                    .unwrap_or_else(|| self.compute_detached_position(&self.window, false));
                if let Some(win_id) = self.spawn_detached_window(APP_NEWTAB_URL, pos, target, false)
                    && let Some(detached) = self.detached_windows.get(&win_id)
                {
                    detached.window.set_visible(true);
                    detached.window.set_focus();
                }
            }
            UiCommand::ToggleReaderMode => {
                let Some(detached) = self.detached_windows.get(&window_id) else {
                    return FlowAction::Continue;
                };
                let Some(active) = detached.tabs.active_tab() else {
                    return FlowAction::Continue;
                };
                let tab_id = active.id;
                let url_lower = active.url.trim().to_ascii_lowercase();
                let is_http = url_lower.starts_with("http://") || url_lower.starts_with("https://");
                if is_internal_url(&active.url) || !is_http {
                    return FlowAction::Continue;
                }
                if let Some(wv) = active.webview.as_ref() {
                    let token = mcp::generate_token();
                    self.reader_mode_tokens.insert(tab_id, token.clone());
                    #[cfg(target_os = "windows")]
                    {
                        toggle_reader_mode_webview(wv, tab_id, &token, self.proxy.clone());
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        let script = build_reader_mode_toggle_js(&token);
                        let _ = wv.evaluate_script(&script);
                        let now_active = if self.reader_mode_tabs.contains(&tab_id) {
                            self.reader_mode_tabs.remove(&tab_id);
                            self.reader_mode_tokens.remove(&tab_id);
                            false
                        } else {
                            self.reader_mode_tabs.insert(tab_id);
                            true
                        };
                        send_event_to_webview(
                            &detached.chrome_ui,
                            &HostEvent::ReaderModeChanged {
                                tab_id,
                                active: now_active,
                            },
                        );
                    }
                }
            }
            UiCommand::ExitReaderMode { token } => {
                let active_tab_id = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_id());
                if let Some(tab_id) = active_tab_id
                    && security::should_accept_reader_exit(
                        self.reader_mode_tokens.get(&tab_id).map(String::as_str),
                        &token,
                        true,
                    )
                {
                    self.reader_mode_tabs.remove(&tab_id);
                    self.reader_mode_tokens.remove(&tab_id);
                    if let Some(detached) = self.detached_windows.get(&window_id) {
                        send_event_to_webview(
                            &detached.chrome_ui,
                            &HostEvent::ReaderModeChanged {
                                tab_id,
                                active: false,
                            },
                        );
                    }
                }
            }
            UiCommand::SetChromeOverlayRects { rects } => {
                let sanitized = sanitize_overlay_rects(rects);
                let changed = if let Some(detached) = self.detached_windows.get_mut(&window_id) {
                    if sanitized != detached.overlay_rects {
                        detached.overlay_rects = sanitized;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if changed {
                    self.reconcile_window_geometry(window_id);
                }
            }
            UiCommand::FocusActiveTab => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    detached.tabs.focus_active();
                }
            }
            UiCommand::ListWorkspaceSnapshots => {
                if let Some(detached) = self.detached_windows.get(&window_id)
                    && let Ok(items) = self.storage.list_workspace_snapshots()
                    && let Ok(script) = (HostEvent::WorkspaceSnapshotsUpdated { items }).to_script()
                {
                    let _ = detached.chrome_ui.evaluate_script(&script);
                }
            }
            UiCommand::SaveWorkspaceSnapshot { .. }
            | UiCommand::RestoreWorkspaceSnapshot { .. }
            | UiCommand::DeleteWorkspaceSnapshot { .. } => {
                if let Some(detached) = self.detached_windows.get(&window_id)
                    && let Ok(script) = (HostEvent::WorkspaceSnapshotError {
                        error: "Workspace snapshots are managed from the main window".to_string(),
                    })
                    .to_script()
                {
                    let _ = detached.chrome_ui.evaluate_script(&script);
                }
            }
            UiCommand::OpenPeek { url } => {
                if security::is_allowed_peek_url(&url)
                    && self.create_detached_tab(window_id, &url).is_some()
                {
                    self.broadcast_detached_tabs(window_id);
                }
            }
            UiCommand::CaptureScreenshot => {
                self.trigger_screenshot_for_window(window_id);
            }
            UiCommand::CopyPendingScreenshot => {
                self.copy_pending_screenshot_for_window(window_id);
            }
            UiCommand::SavePendingScreenshot => {
                self.save_pending_screenshot_for_window(window_id);
            }
            UiCommand::DismissPendingScreenshot => {
                self.dismiss_pending_screenshot_for_window(window_id);
            }
            UiCommand::GetProfileState => {
                if let Some(detached) = self.detached_windows.get(&window_id) {
                    send_event_to_webview(&detached.chrome_ui, &self.build_profile_state_event());
                }
            }
            UiCommand::UpdateProfile {
                display_name,
                primary_email,
                ring_mode,
            } => {
                self.handle_update_profile(&display_name, &primary_email, &ring_mode);
            }
            UiCommand::PickLocalAvatar => {
                self.handle_pick_local_avatar();
            }
            UiCommand::UpsertLinkedAccount { account } => {
                self.handle_upsert_linked_account(account);
            }
            UiCommand::DeleteLinkedAccount { id } => {
                self.handle_delete_linked_account(&id);
            }
            UiCommand::OpenLinkedAccount { id } => {
                self.handle_open_linked_account(&id);
            }
            UiCommand::SaveGoogleOAuthConfig {
                client_id,
                client_secret,
            } => {
                self.handle_save_google_oauth_config(&client_id, &client_secret);
            }
            UiCommand::SignInGoogle => {
                self.handle_sign_in_google();
            }
            UiCommand::SignOutGoogle => {
                self.handle_sign_out_google();
            }
            UiCommand::SyncNowGoogle => {
                self.handle_sync_now_google();
            }
            UiCommand::OpenSettingsSection { section } => {
                self.handle_open_settings_section(&section);
            }
            UiCommand::SetLocalAiDrawerOpen { open } => {
                let mut changed = false;
                if let Some(detached) = self.detached_windows.get_mut(&window_id)
                    && detached.ai_drawer_open != open
                {
                    detached.ai_drawer_open = open;
                    changed = true;
                }
                if changed {
                    self.reconcile_window_geometry(window_id);
                    self.sync_tiled_panes_overlay(window_id);
                }
            }
            UiCommand::ToggleVerticalTabsCollapsed => {
                self.toggle_vertical_tabs_collapsed();
            }
            UiCommand::ListPasswords => {
                let event = match self.passwords.list_summaries(&self.storage) {
                    Ok(items) => HostEvent::PasswordsList { items },
                    Err(error) => {
                        eprintln!("[passwords] failed to list credentials (detached): {error}");
                        HostEvent::PasswordError { error }
                    }
                };
                self.send_to_settings(&event);
            }
            UiCommand::SavePassword {
                origin,
                username,
                password,
            } => {
                let event = match self
                    .passwords
                    .save_password(&self.storage, &origin, &username, &password)
                {
                    Ok(()) => match self.passwords.list_summaries(&self.storage) {
                        Ok(items) => HostEvent::PasswordsList { items },
                        Err(error) => {
                            eprintln!(
                                "[passwords] failed to list credentials after save (detached): {error}"
                            );
                            HostEvent::PasswordError { error }
                        }
                    },
                    Err(error) => {
                        eprintln!("[passwords] failed to save credential (detached): {error}");
                        HostEvent::PasswordError { error }
                    }
                };
                self.send_to_settings(&event);
            }
            UiCommand::DeletePassword { id } => {
                let event = match self.passwords.delete_password(&self.storage, id) {
                    Ok(()) => match self.passwords.list_summaries(&self.storage) {
                        Ok(items) => HostEvent::PasswordsList { items },
                        Err(error) => {
                            eprintln!(
                                "[passwords] failed to list credentials after delete (detached): {error}"
                            );
                            HostEvent::PasswordError { error }
                        }
                    },
                    Err(error) => {
                        eprintln!(
                            "[passwords] failed to delete credential id={id} (detached): {error}"
                        );
                        HostEvent::PasswordError { error }
                    }
                };
                self.send_to_settings(&event);
            }
            UiCommand::RevealPassword { id } => {
                let hwnd = self.window_hwnd_for(window_id);
                self.gate_vault_action(
                    PendingVaultAction::RevealDetachedPassword { window_id, id },
                    hwnd,
                );
            }
            UiCommand::AutofillPassword { origin, username } => {
                let hwnd = self.window_hwnd_for(window_id);
                self.gate_vault_action(
                    PendingVaultAction::AutofillPassword {
                        window_id,
                        origin,
                        username,
                    },
                    hwnd,
                );
            }
            UiCommand::ImportBookmarksHtml => {
                self.start_import_bookmarks_html();
            }
            UiCommand::ExportBookmarksHtml => {
                self.start_export_bookmarks_html();
            }
            UiCommand::UpdatePassword {
                id,
                origin,
                username,
                password,
            } => {
                let hwnd = self.window_hwnd_for(window_id);
                self.gate_vault_action(
                    PendingVaultAction::UpdatePassword {
                        source,
                        window_id: Some(window_id),
                        id,
                        origin,
                        username,
                        password,
                    },
                    hwnd,
                );
            }
            UiCommand::ExportPasswordsCsv => {
                let hwnd = self.window_hwnd_for(window_id);
                self.gate_vault_action(
                    PendingVaultAction::ExportPasswordsCsv {
                        source,
                        window_id: Some(window_id),
                    },
                    hwnd,
                );
            }
            UiCommand::CleanPasswordVault => {
                let hwnd = self.window_hwnd_for(window_id);
                self.gate_vault_action(
                    PendingVaultAction::CleanPasswordVault {
                        source,
                        window_id: Some(window_id),
                    },
                    hwnd,
                );
            }
            UiCommand::ImportPasswordsCsv => {
                self.start_import_passwords_csv();
            }
            UiCommand::GetVaultAuthState => {
                self.emit_vault_auth_state();
            }
            UiCommand::LockVaultNow => {
                self.vault_auth.lock_now();
                self.emit_vault_auth_state();
            }
            UiCommand::SetRequireOsAuth { enabled } => {
                if enabled {
                    let mut next = self.settings.get().clone();
                    next.require_os_auth_for_passwords = true;
                    let updated = self.settings.update(&self.storage, next);
                self.search
                    .set_engine(&updated.search_engine, &updated.custom_search_url);
                    self.broadcast_settings(&updated);
                } else {
                    let hwnd = self.window_hwnd_for(window_id);
                    self.gate_vault_action(PendingVaultAction::DisableOsAuth, hwnd);
                }
            }
            UiCommand::SearchHistoryFts { query, limit } => {
                let capped = limit.unwrap_or(20).clamp(1, 50);
                let items = self
                    .storage
                    .search_history_content_fts(&query, capped)
                    .unwrap_or_default();
                self.send_to_detached_source(
                    window_id,
                    source,
                    &HostEvent::HistoryFtsResults { query, items },
                );
            }
            UiCommand::GetDomainNote { domain } => {
                let normalized = storage::normalize_site_domain(&domain);
                let evt = if security::is_valid_domain_key(&normalized) {
                    let content = self
                        .storage
                        .get_domain_note(&normalized)
                        .unwrap_or_default();
                    let has_note = !content.trim().is_empty();
                    HostEvent::DomainNoteUpdated {
                        domain: normalized,
                        content,
                        has_note,
                    }
                } else {
                    HostEvent::DomainNoteUpdated {
                        domain: String::new(),
                        content: String::new(),
                        has_note: false,
                    }
                };
                self.send_to_detached_source(window_id, source, &evt);
            }
            UiCommand::SaveDomainNote { domain, content } => {
                self.handle_domain_note_save(&domain, &content);
            }
            UiCommand::ListNotes => {
                self.spawn_list_notes(None);
            }
            UiCommand::ReadNoteFile { name } => {
                self.spawn_read_note(name);
            }
            UiCommand::SaveNoteFile { name, content } => {
                self.spawn_save_note(name, content);
            }
            UiCommand::CreateNoteFile { name } => {
                self.spawn_create_note(name);
            }
            UiCommand::RenameNoteFile { old_name, new_name } => {
                self.spawn_rename_note(old_name, new_name);
            }
            UiCommand::DeleteNoteFile { name } => {
                self.spawn_delete_note(name);
            }
            UiCommand::PickNotesDir => {
                self.spawn_pick_notes_dir();
            }
            UiCommand::OpenNotesDir => {
                self.spawn_open_notes_dir();
            }
            UiCommand::GetSiteScriptlets { domain } => {
                let normalized = storage::normalize_site_domain(&domain);
                let config = if security::is_valid_domain_key(&normalized) {
                    self.storage.get_site_scriptlets(&normalized)
                } else {
                    crate::ipc::SiteScriptlets::default()
                };
                self.send_to_detached_source(
                    window_id,
                    source,
                    &HostEvent::SiteScriptletsUpdated { config },
                );
            }
            UiCommand::SaveSiteScriptlets { config } => {
                let _ = self.handle_site_scriptlets_save(config);
            }
            UiCommand::StartElementZapper => {
                self.start_element_zapper_for_window(window_id);
            }
            UiCommand::SaveZappedElement { selector } => {
                let WebViewSource::Tab(tab_id) = source else {
                    return FlowAction::Continue;
                };
                if self.armed_zapper_tab != Some((window_id, tab_id)) {
                    return FlowAction::Continue;
                }
                self.armed_zapper_tab = None;
                let Some(url) = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.get(tab_id))
                    .map(|t| t.url.clone())
                else {
                    return FlowAction::Continue;
                };
                let host = storage::normalize_site_domain(&url);
                if host.is_empty() || is_internal_url(&url) {
                    return FlowAction::Continue;
                }
                if self.storage.add_zapped_element(&host, &selector).is_ok() {
                    self.apply_zapped_elements_live_all_tabs(&host);
                    self.emit_zapper_stats(tab_id, &url);
                }
            }
            UiCommand::CancelElementZapper => {
                if let WebViewSource::Tab(tab_id) = source
                    && self.armed_zapper_tab == Some((window_id, tab_id))
                {
                    self.armed_zapper_tab = None;
                }
            }
            UiCommand::UndoLastZappedElement { host } => {
                let target = if host.trim().is_empty() {
                    self.detached_windows
                        .get(&window_id)
                        .and_then(|d| d.tabs.active_tab())
                        .map(|t| storage::normalize_site_domain(&t.url))
                        .unwrap_or_default()
                } else {
                    storage::normalize_site_domain(&host)
                };
                if !target.is_empty() {
                    let _ = self.storage.undo_last_zapped_element(&target);
                    self.apply_zapped_elements_live_all_tabs(&target);
                    if let Some(active) = self
                        .detached_windows
                        .get(&window_id)
                        .and_then(|d| d.tabs.active_tab())
                    {
                        self.emit_zapper_stats(active.id, &active.url);
                    }
                }
            }
            UiCommand::ClearZappedElements { host } => {
                let target = if host.trim().is_empty() {
                    self.detached_windows
                        .get(&window_id)
                        .and_then(|d| d.tabs.active_tab())
                        .map(|t| storage::normalize_site_domain(&t.url))
                        .unwrap_or_default()
                } else {
                    storage::normalize_site_domain(&host)
                };
                if !target.is_empty() {
                    let _ = self.storage.clear_zapped_elements(&target);
                    self.apply_zapped_elements_live_all_tabs(&target);
                    if let Some(active) = self
                        .detached_windows
                        .get(&window_id)
                        .and_then(|d| d.tabs.active_tab())
                    {
                        self.emit_zapper_stats(active.id, &active.url);
                    }
                }
            }
            UiCommand::ToggleAdblockSite { domain }
            | UiCommand::ToggleAdblockWhitelist { domain } => {
                let _ = self.shields.toggle_site(&self.storage, &domain);
                self.sync_all_tabs_adblock_hooks();
                let active_info = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_tab())
                    .map(|t| (t.id, t.url.clone()));
                if let Some((tab_id, url)) = active_info {
                    self.emit_detached_adblock_stats(window_id, tab_id, &url);
                    if !is_internal_url(&url)
                        && let Some(wv) = self
                            .detached_windows
                            .get(&window_id)
                            .and_then(|d| d.tabs.active_tab())
                            .and_then(|t| t.webview.as_ref())
                        && let Err(err) = wv.reload()
                    {
                        eprintln!(
                            "[NavIto] Reload after detached adblock toggle failed: {err}"
                        );
                    }
                }
            }
            UiCommand::SetAdblockMode { mode } => {
                let parsed = adblock_engine::AdblockMode::parse(&mode);
                self.shields.set_mode(&self.storage, parsed);
                self.broadcast_adblock_status();
                if let Some(active) = self.tabs.active_tab() {
                    self.emit_adblock_stats(active.id, &active.url);
                }
                let active_detached = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_tab())
                    .map(|t| (t.id, t.url.clone()));
                if let Some((tab_id, url)) = active_detached {
                    self.emit_detached_adblock_stats(window_id, tab_id, &url);
                }
            }
            UiCommand::GetAdblockStatus { domain } => {
                let norm = adblock_engine::normalize_domain(&domain);
                let global_enabled = self.shields.is_global_enabled();
                let site_enabled = self.shields.is_site_enabled(&norm);
                let tab_id = self
                    .detached_windows
                    .get(&window_id)
                    .and_then(|d| d.tabs.active_id())
                    .unwrap_or(0);
                let blocked_count = self.shields.blocked_count(tab_id);
                self.send_to_detached_source(
                    window_id,
                    source,
                    &HostEvent::AdblockStatsUpdated {
                        tab_id,
                        domain: norm,
                        global_enabled,
                        site_enabled,
                        blocked_count,
                    },
                );
                self.send_to_detached_source(window_id, source, &self.adblock_status_event());
            }
            _ => {}
        }
        FlowAction::Continue
    }

    fn start_import_bookmarks_html(&self) {
        let pick_proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .add_filter("HTML Bookmarks", &["html", "htm"])
                .pick_file()
            else {
                let _ = pick_proxy.send_event(AppEvent::ImportCancelled {
                    kind: "bookmarks".to_string(),
                });
                return;
            };
            let result =
                importer::read_import_file_utf8(&path, importer::MAX_BOOKMARKS_HTML_BYTES)
                    .map(|raw| importer::parse_netscape_bookmarks_html(&raw));
            let _ = pick_proxy.send_event(AppEvent::BookmarksImportParsed { result });
        });
    }

    fn start_export_bookmarks_html(&self) {
        let items = match self.storage.list_bookmarks(50_000) {
            Ok(list) => list
                .into_iter()
                .map(|b| (b.url, b.title, b.folder))
                .collect::<Vec<_>>(),
            Err(err) => {
                self.send_to_settings(&HostEvent::BookmarksExported {
                    count: 0,
                    cancelled: false,
                    error: Some(err.to_string()),
                });
                return;
            }
        };
        let count = items
            .iter()
            .filter(|(url, _, _)| importer::normalize_bookmark_url(url).is_some())
            .count();
        let html = importer::export_netscape_bookmarks_html(&items);
        let save_proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .set_file_name("navito-bookmarks.html")
                .add_filter("HTML", &["html", "htm"])
                .save_file()
            else {
                let _ = save_proxy.send_event(AppEvent::BookmarksHtmlSaveCancelled);
                return;
            };
            let result = std::fs::write(&path, html.as_bytes())
                .map(|()| count)
                .map_err(|err| format!("Failed to write bookmarks HTML file: {err}"));
            let _ = save_proxy.send_event(AppEvent::BookmarksHtmlSaved { result });
        });
    }

    fn send_to_vault_origin(
        &self,
        source: WebViewSource,
        window_id: Option<WindowId>,
        event: &HostEvent,
    ) {
        if let Some(wid) = window_id
            && wid != self.window.id()
        {
            if let Some(detached) = self.detached_windows.get(&wid)
                && let Ok(script) = event.to_script()
            {
                for tab in detached.tabs.all_tabs() {
                    if is_settings_url(&tab.url)
                        && let Some(wv) = tab.webview.as_ref()
                    {
                        let _ = wv.evaluate_script(&script);
                    }
                }
            }
            return;
        }
        self.send_to_source(source, event);
    }

    fn start_import_passwords_csv(&self) {
        let pick_proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .add_filter("CSV Passwords", &["csv"])
                .pick_file()
            else {
                let _ = pick_proxy.send_event(AppEvent::ImportCancelled {
                    kind: "passwords".to_string(),
                });
                return;
            };
            let result = importer::read_import_file_utf8(&path, importer::MAX_PASSWORDS_CSV_BYTES)
                .and_then(|raw| importer::parse_chrome_passwords_csv(&raw));
            let _ = pick_proxy.send_event(AppEvent::PasswordsImportParsed { result });
        });
    }

    // --- Verificación OS para la bóveda de contraseñas ---

    fn window_hwnd_for(&self, window_id: WindowId) -> isize {
        #[cfg(target_os = "windows")]
        {
            use tao::platform::windows::WindowExtWindows;
            if let Some(detached) = self.detached_windows.get(&window_id) {
                return detached.window.hwnd();
            }
            self.window.hwnd()
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = window_id;
            0
        }
    }

    fn vault_auth_prompt_message(&self) -> String {
        "NavIto needs to verify your identity to access your passwords.".to_string()
    }

    fn emit_vault_auth_state(&self) {
        let event = HostEvent::VaultAuthStateChanged {
            unlocked: self.vault_auth.is_unlocked(),
            expires_in_secs: self.vault_auth.remaining_secs(),
        };
        self.send_to_chrome(&event);
        self.send_to_settings(&event);
        for detached in self.detached_windows.values() {
            send_event_to_webview(&detached.chrome_ui, &event);
        }
    }

    fn emit_vault_auth_cancelled(&self) {
        let event = HostEvent::VaultAuthCancelled;
        self.send_to_chrome(&event);
        self.send_to_settings(&event);
        for detached in self.detached_windows.values() {
            send_event_to_webview(&detached.chrome_ui, &event);
        }
    }

    fn gate_vault_action(&mut self, action: PendingVaultAction, hwnd: isize) {
        let require_auth = self.settings.get().require_os_auth_for_passwords;
        if !self
            .vault_auth
            .requires_verification(require_auth, std::time::Instant::now())
        {
            self.execute_vault_action(action);
            return;
        }
        let request_id = self.next_auth_request_id;
        self.next_auth_request_id = self.next_auth_request_id.wrapping_add(1).max(1);
        let message = self.vault_auth_prompt_message();
        if auth::request_os_verification(hwnd, message, request_id, self.proxy.clone()) {
            self.pending_vault_action = Some((request_id, action));
        }
    }

    fn execute_vault_action(&mut self, action: PendingVaultAction) {
        match action {
            PendingVaultAction::RevealPassword { source, id } => {
                match self.passwords.reveal_password(&self.storage, id) {
                    Ok(password) => {
                        self.send_to_source(source, &HostEvent::PasswordRevealed { id, password });
                    }
                    Err(error) => {
                        self.send_to_source(source, &HostEvent::PasswordError { error });
                    }
                }
            }
            PendingVaultAction::RevealDetachedPassword { window_id, id } => {
                let event = match self.passwords.reveal_password(&self.storage, id) {
                    Ok(password) => HostEvent::PasswordRevealed { id, password },
                    Err(error) => HostEvent::PasswordError { error },
                };
                if let Some(detached) = self.detached_windows.get(&window_id)
                    && let Ok(script) = event.to_script()
                {
                    for tab in detached.tabs.all_tabs() {
                        if is_settings_url(&tab.url)
                            && let Some(wv) = tab.webview.as_ref()
                        {
                            let _ = wv.evaluate_script(&script);
                        }
                    }
                }
            }
            PendingVaultAction::AutofillPassword {
                window_id,
                origin,
                username,
            } => {
                if let Ok(script) =
                    self.passwords
                        .autofill_script(&self.storage, &origin, &username)
                {
                    if window_id == self.window.id() {
                        if let Some(wv) = self.tabs.active_tab().and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script(&script);
                        }
                    } else if let Some(wv) = self
                        .detached_windows
                        .get(&window_id)
                        .and_then(|d| d.tabs.active_tab())
                        .and_then(|t| t.webview.as_ref())
                    {
                        let _ = wv.evaluate_script(&script);
                    }
                }
            }
            PendingVaultAction::ExportPasswordsCsv { source, window_id } => {
                let (csv, exported, unreadable_skipped) =
                    match self.passwords.export_passwords_csv(&self.storage) {
                        Ok(data) => data,
                        Err(error) => {
                            self.send_to_vault_origin(
                                source,
                                window_id,
                                &HostEvent::PasswordsExported {
                                    exported: 0,
                                    unreadable_skipped: 0,
                                    cancelled: false,
                                    error: Some(error),
                                },
                            );
                            return;
                        }
                    };
                let save_proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let Some(path) = rfd::FileDialog::new()
                        .set_file_name("navito-passwords.csv")
                        .add_filter("CSV", &["csv"])
                        .save_file()
                    else {
                        let _ = save_proxy.send_event(AppEvent::PasswordsCsvSaveCancelled {
                            source,
                            window_id,
                        });
                        return;
                    };
                    let result = std::fs::write(&path, csv.as_bytes())
                        .map(|()| (exported, unreadable_skipped))
                        .map_err(|err| format!("Failed to write CSV export file: {err}"));
                    let _ = save_proxy.send_event(AppEvent::PasswordsCsvSaved {
                        source,
                        window_id,
                        result,
                    });
                });
            }
            PendingVaultAction::UpdatePassword {
                source,
                window_id,
                id,
                origin,
                username,
                password,
            } => {
                match self
                    .passwords
                    .update_password(&mut self.storage, id, &origin, &username, &password)
                {
                    Ok(()) => match self.passwords.list_summaries(&self.storage) {
                        Ok(items) => {
                            let event = HostEvent::PasswordsList { items };
                            self.send_to_vault_origin(source, window_id, &event);
                            self.send_to_settings(&event);
                        }
                        Err(error) => {
                            eprintln!(
                                "[passwords] failed to list credentials after update: {error}"
                            );
                            self.send_to_vault_origin(
                                source,
                                window_id,
                                &HostEvent::PasswordError { error },
                            );
                        }
                    },
                    Err(error) => {
                        eprintln!("[passwords] failed to update credential id={id}: {error}");
                        self.send_to_vault_origin(
                            source,
                            window_id,
                            &HostEvent::PasswordError { error },
                        );
                    }
                }
            }
            PendingVaultAction::CleanPasswordVault { source, window_id } => {
                match self.passwords.clean_vault(&mut self.storage) {
                    Ok((unreadable_removed, duplicates_removed)) => {
                        let cleaned = HostEvent::PasswordVaultCleaned {
                            unreadable_removed,
                            duplicates_removed,
                            error: None,
                        };
                        self.send_to_vault_origin(source, window_id, &cleaned);
                        self.send_to_settings(&cleaned);
                        match self.passwords.list_summaries(&self.storage) {
                            Ok(items) => {
                                let event = HostEvent::PasswordsList { items };
                                self.send_to_vault_origin(source, window_id, &event);
                                self.send_to_settings(&event);
                            }
                            Err(error) => {
                                eprintln!(
                                    "[passwords] failed to list credentials after clean: {error}"
                                );
                                self.send_to_vault_origin(
                                    source,
                                    window_id,
                                    &HostEvent::PasswordError { error },
                                );
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("[passwords] failed to clean vault: {error}");
                        let cleaned = HostEvent::PasswordVaultCleaned {
                            unreadable_removed: 0,
                            duplicates_removed: 0,
                            error: Some(error),
                        };
                        self.send_to_vault_origin(source, window_id, &cleaned);
                        self.send_to_settings(&cleaned);
                    }
                }
            }
            PendingVaultAction::DisableOsAuth => {
                let mut next = self.settings.get().clone();
                next.require_os_auth_for_passwords = false;
                let updated = self.settings.update(&self.storage, next);
                self.search
                    .set_engine(&updated.search_engine, &updated.custom_search_url);
                self.broadcast_settings(&updated);
            }
        }
    }

    fn send_to_source(&self, source: WebViewSource, event: &HostEvent) {
        let Ok(script) = event.to_script() else {
            return;
        };
        match source {
            WebViewSource::ChromeUi => {
                let _ = self.chrome_ui.evaluate_script(&script);
            }
            WebViewSource::AddonsPanel => {
                if let Some(panel) = self.addons_panel.as_ref() {
                    let _ = panel.evaluate_script(&script);
                }
            }
            WebViewSource::Tab(tab_id) => {
                if let Some(wv) = self.tabs.get(tab_id).and_then(|t| t.webview.as_ref()) {
                    let _ = wv.evaluate_script(&script);
                }
            }
        }
    }

    // --- Perfil de usuario, Google OAuth/Drive Sync y cuentas vinculadas ---

    fn build_profile_state_event(&self) -> HostEvent {
        let profile = match self.storage.get_user_profile() {
            Ok(data) => data,
            Err(err) => {
                eprintln!("[profile] failed to load user_profile: {err}");
                crate::ipc::UserProfileData::default()
            }
        };
        let accounts = match self.storage.list_linked_accounts() {
            Ok(list) => list,
            Err(err) => {
                eprintln!("[profile] failed to load linked_accounts: {err}");
                Vec::new()
            }
        };
        let cfg_status = crate::google_sync::oauth_config_status();
        let has_tokens = crate::google_sync::has_stored_tokens();
        let connected = profile.google_connected && has_tokens;
        let avatar_exists = !profile.avatar_path.trim().is_empty()
            && std::path::Path::new(&profile.avatar_path).is_file();
        let avatar_url = if avatar_exists || resolve_profile_avatar_path().is_some() {
            Some(format!("app://profile/avatar?v={}", self.profile_avatar_version))
        } else {
            None
        };
        let google = crate::ipc::GoogleSyncState {
            configured: cfg_status.configured,
            config_source: cfg_status.source,
            connected,
            syncing: self.google_syncing,
            is_pro: connected && profile.google_is_pro,
            storage_used_bytes: profile.storage_used_bytes,
            storage_limit_bytes: profile.storage_limit_bytes,
            last_sync_at: profile.last_sync_at,
            last_error: self.google_last_error.clone(),
        };
        HostEvent::ProfileStateUpdated {
            profile,
            accounts,
            google,
            avatar_url,
        }
    }

    fn emit_profile_state(&self) {
        let event = self.build_profile_state_event();
        self.send_to_chrome(&event);
        self.send_to_settings(&event);
        for detached in self.detached_windows.values() {
            send_event_to_webview(&detached.chrome_ui, &event);
        }
    }

    fn emit_google_sync_result(&self, ok: bool, message: String, is_pro: bool) {
        let event = HostEvent::GoogleSyncResult {
            ok,
            message,
            is_pro,
        };
        self.send_to_chrome(&event);
        self.send_to_settings(&event);
        for detached in self.detached_windows.values() {
            send_event_to_webview(&detached.chrome_ui, &event);
        }
    }

    fn handle_update_profile(&mut self, display_name: &str, primary_email: &str, ring_mode: &str) {
        let clean_name: String = display_name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        let name = if clean_name.is_empty() {
            "NelHsito"
        } else {
            clean_name.as_str()
        };
        let email = primary_email.trim();
        if !security::is_valid_email(email) {
            self.emit_google_sync_result(false, "Invalid email address.".to_string(), false);
            return;
        }
        let ring = if security::is_valid_ring_mode(ring_mode) {
            ring_mode.trim()
        } else {
            "auto"
        };
        if let Err(err) = self.storage.update_local_profile(name, email, ring) {
            eprintln!("[NavIto] Failed to update profile: {err}");
            self.emit_google_sync_result(false, "Failed to save profile.".to_string(), false);
            return;
        }
        self.emit_profile_state();
    }

    fn handle_pick_local_avatar(&self) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                .pick_file();
            let Some(src_path) = picked else {
                let _ = proxy.send_event(AppEvent::LocalAvatarPicked {
                    result: Err("cancelled".to_string()),
                });
                return;
            };
            let result = copy_local_avatar(&src_path);
            let _ = proxy.send_event(AppEvent::LocalAvatarPicked { result });
        });
    }

    fn handle_upsert_linked_account(&mut self, mut account: crate::ipc::LinkedAccount) {
        account.label = account
            .label
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        account.email = account.email.trim().to_string();
        account.provider = account.provider.trim().to_ascii_lowercase();
        account.custom_url = account.custom_url.trim().to_string();
        if !security::is_valid_account_provider(&account.provider) {
            self.emit_google_sync_result(false, "Unsupported email provider.".to_string(), false);
            return;
        }
        if account.provider == "custom" {
            if !security::is_valid_https_url(&account.custom_url) {
                self.emit_google_sync_result(
                    false,
                    "Custom URL must use https://.".to_string(),
                    false,
                );
                return;
            }
        } else if !security::is_valid_email(&account.email) || account.email.is_empty() {
            self.emit_google_sync_result(false, "Enter a valid email address.".to_string(), false);
            return;
        }
        if account.label.is_empty() {
            account.label = if !account.email.is_empty() {
                account.email.clone()
            } else {
                account.provider.clone()
            };
        }
        if account.id.trim().is_empty() {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            account.id = format!("acc-{ts}");
        }
        if let Err(err) = self.storage.upsert_linked_account(&account) {
            eprintln!("[NavIto] Failed to save linked account: {err}");
            self.emit_google_sync_result(false, "Failed to save account.".to_string(), false);
            return;
        }
        self.emit_profile_state();
        self.mark_sync_dirty();
    }

    fn handle_delete_linked_account(&mut self, id: &str) {
        if let Err(err) = self.storage.delete_linked_account(id) {
            eprintln!("[NavIto] Failed to delete linked account: {err}");
            return;
        }
        self.emit_profile_state();
        self.mark_sync_dirty();
    }

    fn handle_open_linked_account(&mut self, id: &str) {
        let Ok(accounts) = self.storage.list_linked_accounts() else {
            return;
        };
        let Some(account) = accounts.into_iter().find(|a| a.id == id) else {
            return;
        };
        let Some(url) = security::build_linked_account_url(&account) else {
            return;
        };
        let _ = self.create_tab(&url);
        self.broadcast_tabs();
        self.save_session();
    }

    fn handle_save_google_oauth_config(&mut self, client_id: &str, client_secret: &str) {
        let cfg = crate::google_sync::GoogleOAuthConfig {
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
        };
        match crate::google_sync::save_oauth_config(&cfg) {
            Ok(()) => {
                self.google_last_error = None;
                self.emit_profile_state();
                self.emit_google_sync_result(
                    true,
                    "Google OAuth credentials saved locally.".to_string(),
                    false,
                );
            }
            Err(err) => {
                self.google_last_error = Some(err.clone());
                self.emit_profile_state();
                self.emit_google_sync_result(false, err, false);
            }
        }
    }

    fn handle_sign_in_google(&mut self) {
        if self.google_syncing {
            return;
        }
        if !crate::google_sync::oauth_config_status().configured {
            let msg = "Configure Google OAuth Client ID and Secret in Settings → Profile first."
                .to_string();
            self.google_last_error = Some(msg.clone());
            self.emit_profile_state();
            self.emit_google_sync_result(false, msg, false);
            return;
        }
        self.google_syncing = true;
        self.google_last_error = None;
        self.emit_profile_state();
        crate::google_sync::spawn_sign_in_flow(self.proxy.clone());
    }

    fn handle_sign_out_google(&mut self) {
        self.google_syncing = false;
        if let Err(err) = crate::google_sync::disconnect_google() {
            eprintln!("[profile] Google disconnect warning: {err}");
        }
        if let Err(err) = self
            .storage
            .update_google_profile_status(false, None, None, false, 0, 0)
        {
            eprintln!("[profile] failed to clear Google profile status on sign-out: {err}");
        }
        let next_avatar = resolve_profile_avatar_path()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Err(err) = self.storage.update_profile_avatar(&next_avatar) {
            eprintln!("[profile] failed to update avatar path on sign-out: {err}");
        }
        self.profile_avatar_version = self.profile_avatar_version.wrapping_add(1);
        self.google_last_error = None;
        self.emit_profile_state();
        self.emit_google_sync_result(true, "Google account disconnected.".to_string(), false);
    }

    fn is_google_auto_sync_eligible(&self) -> bool {
        self.storage
            .get_user_profile()
            .map(|p| p.google_connected)
            .unwrap_or(false)
            && crate::google_sync::has_stored_tokens()
    }

    fn schedule_auto_sync(&mut self, delay: std::time::Duration) {
        if !self.is_google_auto_sync_eligible() {
            return;
        }
        self.sync_generation = self.sync_generation.wrapping_add(1).max(1);
        let generation = self.sync_generation;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let _ = proxy.send_event(AppEvent::AutoSyncTick { generation });
        });
    }

    fn mark_sync_dirty(&mut self) {
        if !self.is_google_auto_sync_eligible() {
            return;
        }
        self.sync_dirty = true;
        self.schedule_auto_sync(AUTO_SYNC_DEBOUNCE);
    }

    fn handle_sync_now_google(&mut self) {
        if self.google_syncing {
            return;
        }
        if !crate::google_sync::has_stored_tokens() {
            let msg = "Sign in with Google first to sync.".to_string();
            self.google_last_error = Some(msg.clone());
            self.emit_profile_state();
            self.emit_google_sync_result(false, msg, false);
            return;
        }
        let snapshot = match self.storage.export_sync_snapshot(self.settings.get()) {
            Ok(snap) => snap,
            Err(err) => {
                let msg = format!("Failed to export local snapshot: {err}");
                self.google_last_error = Some(msg.clone());
                self.emit_profile_state();
                self.emit_google_sync_result(false, msg, false);
                return;
            }
        };
        self.sync_dirty = false;
        self.google_syncing = true;
        self.google_last_error = None;
        self.emit_profile_state();
        crate::google_sync::spawn_sync_flow(snapshot, self.proxy.clone(), false);
    }

    fn handle_open_settings_section(&mut self, section: &str) {
        if !security::is_valid_settings_section(section) {
            return;
        }
        let existing_id = self
            .tabs
            .all_tabs()
            .find(|t| is_settings_url(&t.url))
            .map(|t| t.id);
        if let Some(tab_id) = existing_id {
            self.ensure_tab_webview_loaded(tab_id);
            let bounds = self.current_content_rect();
            if self.tabs.switch_to(tab_id, bounds).is_some() {
                self.resume_and_cancel_suspend(tab_id);
                self.tabs.focus_active();
                self.broadcast_tabs();
                self.save_session();
            }
            self.send_to_settings(&HostEvent::OpenSettingsSection {
                section: section.to_string(),
            });
        } else {
            self.pending_settings_section = Some(section.to_string());
            let _ = self.create_tab(APP_SETTINGS_URL);
            self.broadcast_tabs();
            self.save_session();
        }
    }
}

fn copy_local_avatar(src_path: &std::path::Path) -> Result<String, String> {
    let meta = std::fs::metadata(src_path)
        .map_err(|err| format!("Could not read selected image: {err}"))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("Selected file is empty or invalid.".to_string());
    }
    if meta.len() > crate::google_sync::MAX_AVATAR_BYTES as u64 {
        return Err("Avatar image must be 4 MB or smaller.".to_string());
    }
    let bytes = std::fs::read(src_path)
        .map_err(|err| format!("Could not read selected image: {err}"))?;
    let (ext, _) = crate::google_sync::sniff_image_extension(&bytes)
        .ok_or_else(|| "Unsupported image format. Use PNG, JPEG, or WebP.".to_string())?;
    let dir = crate::google_sync::profile_dir_path()
        .ok_or_else(|| "Could not resolve profile directory.".to_string())?;
    std::fs::create_dir_all(&dir)
        .map_err(|err| format!("Could not create profile directory: {err}"))?;
    for old_ext in ["jpg", "png", "webp"] {
        let old = dir.join(format!("local_avatar.{old_ext}"));
        if old.is_file() {
            let _ = std::fs::remove_file(old);
        }
    }
    let dest = dir.join(format!("local_avatar.{ext}"));
    std::fs::write(&dest, &bytes)
        .map_err(|err| format!("Could not save avatar image: {err}"))?;
    Ok(dest.to_string_lossy().to_string())
}

fn resolve_profile_avatar_path() -> Option<PathBuf> {
    let dir = crate::google_sync::profile_dir_path()?;
    let canon_dir = std::fs::canonicalize(&dir).ok()?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for stem in ["local_avatar", "google_avatar"] {
        for ext in ["jpg", "png", "webp"] {
            let candidate = dir.join(format!("{stem}.{ext}"));
            if !candidate.is_file() {
                continue;
            }
            let Ok(canon) = std::fs::canonicalize(&candidate) else {
                continue;
            };
            if !canon.starts_with(&canon_dir) {
                continue;
            }
            let mtime = std::fs::metadata(&canon)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            match &best {
                Some((prev_time, _)) if *prev_time >= mtime => {}
                _ => best = Some((mtime, canon)),
            }
        }
    }
    best.map(|(_, path)| path)
}

fn serve_profile_avatar() -> Response<Cow<'static, [u8]>> {
    let empty_404 = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .body(Cow::Borrowed(b"" as &[u8]))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"" as &[u8])))
    };
    let Some(path) = resolve_profile_avatar_path() else {
        return empty_404();
    };
    let Some((mime, bytes)) = crate::google_sync::is_valid_avatar_file(&path) else {
        return empty_404();
    };
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Cow::Owned(bytes))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"" as &[u8])))
}

// --- Protocolo personalizado app:// ---

fn handle_app_protocol(
    request: Request<Vec<u8>>,
    custom_bg_path: &Arc<RwLock<Option<PathBuf>>>,
) -> Response<Cow<'static, [u8]>> {
    let host = request.uri().host().unwrap_or_default();
    let path = request.uri().path();

    if host == "custom-bg" || path == "/custom-bg" || path == "/custom-bg/" {
        return serve_custom_bg(&request, custom_bg_path);
    }

    if (host == "profile" && (path == "/avatar" || path == "/avatar/"))
        || path == "/profile/avatar"
        || path == "/profile/avatar/"
    {
        return serve_profile_avatar();
    }

    if host == "blocked" || path == "/blocked" || path == "/blocked/" {
        let query = request.uri().query().unwrap_or_default();
        let target = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("url="))
            .unwrap_or("unknown site");
        let html = security::blocked_page_html(&percent_decode_simple(target));
        return Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", "text/html; charset=utf-8")
            .body(Cow::Owned(html.into_bytes()))
            .unwrap();
    }

    let (status, mime, body): (StatusCode, &str, &'static [u8]) = match (host, path) {
        ("ui", "/" | "") | (_, "/ui" | "/ui/" | "/ui.html") => (
            StatusCode::OK,
            "text/html; charset=utf-8",
            UI_HTML.as_bytes(),
        ),
        (
            _,
            "/i18n.js"
            | "/ui/i18n.js"
            | "/newtab/i18n.js"
            | "/settings/i18n.js"
            | "/addons/i18n.js"
            | "/downloads/i18n.js"
            | "/tile-overlay/i18n.js"
            | "/unsafe-warning/i18n.js",
        ) => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            I18N_JS.as_bytes(),
        ),
        (
            _,
            "/tokens.css"
            | "/ui/tokens.css"
            | "/newtab/tokens.css"
            | "/settings/tokens.css"
            | "/addons/tokens.css"
            | "/downloads/tokens.css"
            | "/tile-overlay/tokens.css"
            | "/unsafe-warning/tokens.css",
        ) => (
            StatusCode::OK,
            "text/css; charset=utf-8",
            TOKENS_CSS.as_bytes(),
        ),
        (_, "/ui.css" | "/ui/ui.css") => {
            (StatusCode::OK, "text/css; charset=utf-8", UI_CSS.as_bytes())
        }
        (_, "/ui.js" | "/ui/ui.js") => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            UI_JS.as_bytes(),
        ),
        ("newtab", "/" | "") | (_, "/newtab" | "/newtab/" | "/newtab.html") => (
            StatusCode::OK,
            "text/html; charset=utf-8",
            NEWTAB_HTML.as_bytes(),
        ),
        (_, "/newtab.css" | "/newtab/newtab.css") => (
            StatusCode::OK,
            "text/css; charset=utf-8",
            NEWTAB_CSS.as_bytes(),
        ),
        (_, "/newtab.js" | "/newtab/newtab.js") => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            NEWTAB_JS.as_bytes(),
        ),
        ("addons", "/" | "") | (_, "/addons" | "/addons/" | "/addons_panel.html") => (
            StatusCode::OK,
            "text/html; charset=utf-8",
            ADDONS_HTML.as_bytes(),
        ),
        (_, "/addons_panel.css" | "/addons/addons_panel.css") => (
            StatusCode::OK,
            "text/css; charset=utf-8",
            ADDONS_CSS.as_bytes(),
        ),
        (_, "/addons_panel.js" | "/addons/addons_panel.js") => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            ADDONS_JS.as_bytes(),
        ),
        ("settings", "/" | "") | (_, "/settings" | "/settings/" | "/settings.html") => (
            StatusCode::OK,
            "text/html; charset=utf-8",
            SETTINGS_HTML.as_bytes(),
        ),
        (_, "/settings.css" | "/settings/settings.css") => (
            StatusCode::OK,
            "text/css; charset=utf-8",
            SETTINGS_CSS.as_bytes(),
        ),
        (_, "/settings.js" | "/settings/settings.js") => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            SETTINGS_JS.as_bytes(),
        ),
        ("downloads", "/" | "") | (_, "/downloads" | "/downloads/" | "/downloads.html") => (
            StatusCode::OK,
            "text/html; charset=utf-8",
            DOWNLOADS_HTML.as_bytes(),
        ),
        (_, "/downloads.css" | "/downloads/downloads.css") => (
            StatusCode::OK,
            "text/css; charset=utf-8",
            DOWNLOADS_CSS.as_bytes(),
        ),
        (_, "/downloads.js" | "/downloads/downloads.js") => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            DOWNLOADS_JS.as_bytes(),
        ),
        ("unsafe-warning", "/" | "")
        | (_, "/unsafe-warning" | "/unsafe-warning/" | "/unsafe_warning.html") => (
            StatusCode::OK,
            "text/html; charset=utf-8",
            UNSAFE_WARNING_HTML.as_bytes(),
        ),
        (_, "/unsafe_warning.css" | "/unsafe-warning/unsafe_warning.css") => (
            StatusCode::OK,
            "text/css; charset=utf-8",
            UNSAFE_WARNING_CSS.as_bytes(),
        ),
        (_, "/unsafe_warning.js" | "/unsafe-warning/unsafe_warning.js") => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            UNSAFE_WARNING_JS.as_bytes(),
        ),
        ("tile-overlay", "/" | "")
        | (_, "/tile-overlay" | "/tile-overlay/" | "/tile_overlay.html") => (
            StatusCode::OK,
            "text/html; charset=utf-8",
            TILE_OVERLAY_HTML.as_bytes(),
        ),
        ("icon.png", _) | (_, "/icon.png" | "/settings/icon.png") => {
            (StatusCode::OK, "image/png", APP_ICON_PNG)
        }
        _ => (
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            b"Not Found",
        ),
    };

    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .body(Cow::Borrowed(body))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"" as &[u8])))
}

fn serve_custom_bg(
    request: &Request<Vec<u8>>,
    custom_bg_path: &Arc<RwLock<Option<PathBuf>>>,
) -> Response<Cow<'static, [u8]>> {
    let target = custom_bg_path.read().ok().and_then(|guard| guard.clone());
    let Some(path) = target else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Cow::Borrowed(b"" as &[u8]))
            .unwrap();
    };

    let mime = match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ => "application/octet-stream",
    };

    let Ok(mut file) = File::open(&path) else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Cow::Borrowed(b"" as &[u8]))
            .unwrap();
    };
    let Ok(meta) = file.metadata() else {
        return Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Cow::Borrowed(b"" as &[u8]))
            .unwrap();
    };
    let total = meta.len();

    if let Some(range_header) = request.headers().get("range").and_then(|v| v.to_str().ok())
        && let Some(spec) = range_header.strip_prefix("bytes=")
        && let Some((start_str, end_str)) = spec.split_once('-')
    {
        let start = start_str.trim().parse::<u64>().unwrap_or(0);
        let end = end_str
            .trim()
            .parse::<u64>()
            .ok()
            .unwrap_or_else(|| total.saturating_sub(1))
            .min(total.saturating_sub(1));
        if start <= end && start < total {
            let len = (end - start + 1) as usize;
            let mut buf = vec![0u8; len];
            if file.seek(SeekFrom::Start(start)).is_ok() && file.read_exact(&mut buf).is_ok() {
                return Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header("Content-Type", mime)
                    .header("Accept-Ranges", "bytes")
                    .header("Content-Range", format!("bytes {start}-{end}/{total}"))
                    .header("Content-Length", len.to_string())
                    .body(Cow::Owned(buf))
                    .unwrap();
            }
        }
    }

    let mut data = Vec::with_capacity(total as usize);
    let _ = file.read_to_end(&mut data);
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Content-Length", data.len().to_string())
        .body(Cow::Owned(data))
        .unwrap()
}

// --- Helpers de transparencia, URLs y construcción ---

pub fn apply_webview_surface_color(webview: &WebView, transparent: bool) {
    let rgba = if transparent {
        TRANSPARENT_BG
    } else {
        OPAQUE_BG
    };
    #[cfg(target_os = "windows")]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_COLOR, ICoreWebView2Controller2,
        };
        use windows_core::Interface;
        use wry::WebViewExtWindows;

        if let Err(err) = webview.set_background_color(rgba) {
            eprintln!("[NavIto] WebView set_background_color({rgba:?}) failed: {err}");
        }
        match webview.controller().cast::<ICoreWebView2Controller2>() {
            Ok(controller2) => {
                let bg = COREWEBVIEW2_COLOR {
                    A: rgba.3,
                    R: rgba.0,
                    G: rgba.1,
                    B: rgba.2,
                };
                if let Err(err) = unsafe { controller2.SetDefaultBackgroundColor(bg) } {
                    eprintln!(
                        "[NavIto] WebView2 SetDefaultBackgroundColor({rgba:?}) failed: {err}"
                    );
                }
            }
            Err(err) => {
                eprintln!("[NavIto] WebView2 controller2 cast failed: {err}");
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Err(err) = webview.set_background_color(rgba) {
            eprintln!("[NavIto] WebView set_background_color({rgba:?}) failed: {err}");
        }
    }
}

pub fn apply_tab_surface(webview: &WebView, transparent: bool) {
    let effective = transparent && BACKDROP_IS_TRANSPARENT.load(Ordering::Relaxed);
    apply_webview_surface_color(webview, effective);
}

pub fn apply_webview_bounds_sync(webview: &WebView, rect: PhysRect) {
    apply_webview_bounds_with_scale(webview, rect, 0.0);
}

pub fn apply_webview_bounds_with_scale(webview: &WebView, rect: PhysRect, explicit_scale: f64) {
    #[cfg(target_os = "windows")]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS, ICoreWebView2Controller3,
        };
        use windows_core::Interface;
        use wry::WebViewExtWindows;

        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct WinRect {
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
        }
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct WinPoint {
            x: i32,
            y: i32,
        }

        const SWP_NOZORDER: u32 = 0x0004;
        const SWP_NOACTIVATE: u32 = 0x0010;

        unsafe extern "system" {
            fn GetParent(hwnd: isize) -> isize;
            fn GetWindowRect(hwnd: isize, lp_rect: *mut WinRect) -> i32;
            fn GetDpiForWindow(hwnd: isize) -> u32;
            fn ScreenToClient(hwnd: isize, lp_point: *mut WinPoint) -> i32;
            fn SetWindowPos(
                hwnd: isize,
                hwnd_insert_after: isize,
                x: i32,
                y: i32,
                cx: i32,
                cy: i32,
                u_flags: u32,
            ) -> i32;
        }

        let w = rect.width as i32;
        let h = rect.height as i32;
        let ctrl = webview.controller();
        let mut child_hwnd = windows::Win32::Foundation::HWND::default();
        unsafe {
            let child = if ctrl.ParentWindow(&mut child_hwnd).is_ok() && !child_hwnd.0.is_null() {
                child_hwnd.0 as isize
            } else {
                0
            };
            let parent = if child != 0 { GetParent(child) } else { 0 };
            let scale = if explicit_scale > 0.0 && explicit_scale.is_finite() {
                explicit_scale
            } else {
                let dpi_hwnd = if parent != 0 { parent } else { child };
                let dpi = if dpi_hwnd != 0 {
                    GetDpiForWindow(dpi_hwnd)
                } else {
                    96
                };
                if dpi > 0 { (dpi as f64) / 96.0 } else { 1.0 }
            };
            if let Ok(ctrl3) = ctrl.cast::<ICoreWebView2Controller3>() {
                let mut mode = COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS;
                if ctrl3.BoundsMode(&mut mode).is_err()
                    || mode != COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS
                {
                    let _ = ctrl3.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS);
                }
                let mut detect = windows_core::BOOL::from(true);
                if ctrl3.ShouldDetectMonitorScaleChanges(&mut detect).is_err() || detect.as_bool() {
                    let _ = ctrl3.SetShouldDetectMonitorScaleChanges(false);
                }
                let _ = ctrl3.SetRasterizationScale(scale);
            }
            if child != 0 {
                let mut moved_or_resized = true;
                let mut cur_rc = WinRect::default();
                let mut pt = WinPoint::default();
                if parent != 0 && GetWindowRect(child, &mut cur_rc) != 0 {
                    pt.x = cur_rc.left;
                    pt.y = cur_rc.top;
                    if ScreenToClient(parent, &mut pt) != 0 {
                        let cur_w = cur_rc.right - cur_rc.left;
                        let cur_h = cur_rc.bottom - cur_rc.top;
                        if pt.x == rect.x && pt.y == rect.y && cur_w == w && cur_h == h {
                            moved_or_resized = false;
                        }
                    }
                }
                if moved_or_resized {
                    let _ = SetWindowPos(
                        child,
                        0,
                        rect.x,
                        rect.y,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
            }
            let _ = ctrl.SetBounds(windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            });
            let _ = ctrl.NotifyParentWindowPositionChanged();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = explicit_scale;
        let _ = webview.set_bounds(rect.to_wry_rect());
    }
}

#[cfg(debug_assertions)]
const MAX_DPI_DEBUG_LOG_BYTES: u64 = 200 * 1024;

#[cfg(all(debug_assertions, target_os = "windows"))]
fn describe_controller_bounds(webview: &WebView) -> (String, f64, u8) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_COLOR, ICoreWebView2Controller2, ICoreWebView2Controller3,
    };
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    #[repr(C)]
    #[derive(Default)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct WinPoint {
        x: i32,
        y: i32,
    }

    unsafe extern "system" {
        fn GetParent(hwnd: isize) -> isize;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut WinRect) -> i32;
        fn ScreenToClient(hwnd: isize, lp_point: *mut WinPoint) -> i32;
    }

    let ctrl = webview.controller();
    let mut cb = windows::Win32::Foundation::RECT::default();
    let mut child_hwnd = windows::Win32::Foundation::HWND::default();
    unsafe {
        let _ = ctrl.Bounds(&mut cb);
        let mut rscale = 0.0_f64;
        if let Ok(ctrl3) = ctrl.cast::<ICoreWebView2Controller3>() {
            let _ = ctrl3.RasterizationScale(&mut rscale);
        }
        let mut bg = COREWEBVIEW2_COLOR::default();
        if let Ok(ctrl2) = ctrl.cast::<ICoreWebView2Controller2>() {
            let _ = ctrl2.DefaultBackgroundColor(&mut bg);
        }
        let mut win_desc = "none".to_string();
        if ctrl.ParentWindow(&mut child_hwnd).is_ok() && !child_hwnd.0.is_null() {
            let child = child_hwnd.0 as isize;
            let parent = GetParent(child);
            let mut wr = WinRect::default();
            if parent != 0 && GetWindowRect(child, &mut wr) != 0 {
                let mut pt = WinPoint {
                    x: wr.left,
                    y: wr.top,
                };
                if ScreenToClient(parent, &mut pt) != 0 {
                    win_desc = format!(
                        "({},{},{}x{})",
                        pt.x,
                        pt.y,
                        wr.right - wr.left,
                        wr.bottom - wr.top
                    );
                }
            }
        }
        let desc = format!(
            "ctrl({},{},{}x{})/win{}",
            cb.left,
            cb.top,
            cb.right - cb.left,
            cb.bottom - cb.top,
            win_desc
        );
        (desc, rscale, bg.A)
    }
}

#[cfg(all(debug_assertions, not(target_os = "windows")))]
fn describe_controller_bounds(_webview: &WebView) -> (String, f64, u8) {
    ("n/a".to_string(), 1.0, 0)
}

#[cfg(debug_assertions)]
#[allow(clippy::too_many_arguments)]
fn append_dpi_debug_log(
    window_id: WindowId,
    hmonitor: isize,
    dpi: u32,
    target_scale: f64,
    backdrop_mode: &str,
    client_size: PhysicalSize<u32>,
    chrome_rect: PhysRect,
    content_rect: PhysRect,
    chrome_ui: &WebView,
    active_tab: Option<&WebView>,
) {
    use std::io::Write;

    let Some(root) = crate::addons::navito_root() else {
        return;
    };
    let path = root.join("dpi_debug.log");
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > MAX_DPI_DEBUG_LOG_BYTES
    {
        let _ = fs::remove_file(&path);
    }
    let (chrome_actual, chrome_rscale, chrome_alpha) = describe_controller_bounds(chrome_ui);
    let (content_actual, content_rscale, content_alpha) = active_tab
        .map(describe_controller_bounds)
        .unwrap_or_else(|| ("none".to_string(), target_scale, 0));
    let line = format!(
        "{window_id:?} | hmonitor={hmonitor} | dpi={dpi} | raster_scale={chrome_rscale:.2}/{content_rscale:.2} | backdrop_mode={backdrop_mode} | bg_alpha={chrome_alpha}/{content_alpha} | client_rect({} x {}) | ({},{},{}x{}) | ({},{},{}x{}) | chrome={chrome_actual} content={content_actual}",
        client_size.width,
        client_size.height,
        chrome_rect.x,
        chrome_rect.y,
        chrome_rect.width,
        chrome_rect.height,
        content_rect.x,
        content_rect.y,
        content_rect.width,
        content_rect.height,
    );
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{line}");
    }
}

pub fn sync_webview_position(webview: &WebView) {
    #[cfg(target_os = "windows")]
    {
        use wry::WebViewExtWindows;
        unsafe {
            let _ = webview.controller().NotifyParentWindowPositionChanged();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = webview;
    }
}

#[cfg(target_os = "windows")]
const SUBCLASS_ID: usize = 0x4E41_5649;

#[cfg(target_os = "windows")]
struct SplitterHandleState {
    window_id: WindowId,
    parent_hwnd: isize,
    proxy: EventLoopProxy<AppEvent>,
    divider: std::cell::Cell<crate::tabs::SplitDivider>,
    active_drag: std::cell::Cell<Option<f32>>,
    last_click: std::cell::Cell<Option<std::time::Instant>>,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn splitter_wnd_proc(
    hwnd: isize,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_SETCURSOR: u32 = 0x0020;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_CAPTURECHANGED: u32 = 0x0215;
    const GWLP_USERDATA: i32 = -21;

    #[repr(C)]
    struct WinPoint {
        x: i32,
        y: i32,
    }

    unsafe extern "system" {
        fn DefWindowProcW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: isize, n_index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, n_index: i32, dw_new_long: isize) -> isize;
        fn GetCursorPos(lp_point: *mut WinPoint) -> i32;
        fn ScreenToClient(hwnd: isize, lp_point: *mut WinPoint) -> i32;
        fn SetCapture(hwnd: isize) -> isize;
        fn ReleaseCapture() -> i32;
        fn GetDoubleClickTime() -> u32;
    }

    if msg == WM_ERASEBKGND {
        return 1;
    }
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if ptr != 0 {
        let state = unsafe { &*(ptr as *const SplitterHandleState) };
        let div = state.divider.get();
        if msg == WM_SETCURSOR {
            set_split_resize_cursor(div.horizontal);
            return 1;
        } else if msg == WM_LBUTTONDOWN {
            let now = std::time::Instant::now();
            let dbl_ms = unsafe { GetDoubleClickTime() } as u128;
            let is_double = state
                .last_click
                .get()
                .map(|prev| now.duration_since(prev).as_millis() <= dbl_ms)
                .unwrap_or(false);
            if is_double {
                state.last_click.set(None);
                let _ = state.proxy.send_event(AppEvent::SetSplitRatio {
                    window_id: state.window_id,
                    split_id: div.split_id,
                    ratio: 0.5,
                    commit: true,
                });
            } else {
                state.last_click.set(Some(now));
                state.active_drag.set(Some(-1.0));
                unsafe {
                    let _ = SetCapture(hwnd);
                }
                set_split_resize_cursor(div.horizontal);
                let _ = state.proxy.send_event(AppEvent::SplitDragGuide {
                    window_id: state.window_id,
                    rect: Some(div.hit_rect),
                });
            }
            return 0;
        } else if msg == WM_MOUSEMOVE {
            if let Some(last_ratio) = state.active_drag.get() {
                let mut pt = WinPoint { x: 0, y: 0 };
                if unsafe { GetCursorPos(&mut pt) } != 0
                    && unsafe { ScreenToClient(state.parent_hwnd, &mut pt) } != 0
                {
                    let raw_ratio = if div.horizontal {
                        (pt.x - div.container.x) as f32 / div.container.width.max(1) as f32
                    } else {
                        (pt.y - div.container.y) as f32 / div.container.height.max(1) as f32
                    };
                    let ratio = crate::tabs::clamp_split_ratio(raw_ratio);
                    set_split_resize_cursor(div.horizontal);
                    if (ratio - last_ratio).abs() >= 0.002 {
                        state.active_drag.set(Some(ratio));
                        let _ = state.proxy.send_event(AppEvent::SetSplitRatio {
                            window_id: state.window_id,
                            split_id: div.split_id,
                            ratio,
                            commit: false,
                        });
                    }
                }
                return 0;
            }
        } else if msg == WM_LBUTTONUP {
            if state.active_drag.take().is_some() {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let _ = state.proxy.send_event(AppEvent::SplitDragGuide {
                    window_id: state.window_id,
                    rect: None,
                });
                return 0;
            }
        } else if msg == WM_CAPTURECHANGED {
            if state.active_drag.take().is_some() {
                let _ = state.proxy.send_event(AppEvent::SplitDragGuide {
                    window_id: state.window_id,
                    rect: None,
                });
                return 0;
            }
        } else if msg == WM_NCDESTROY {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr as *mut SplitterHandleState));
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(target_os = "windows")]
struct SplitHandlePool {
    handles: Vec<isize>,
}

#[cfg(target_os = "windows")]
impl SplitHandlePool {
    fn new() -> Self {
        Self {
            handles: Vec::new(),
        }
    }

    fn ensure_class() -> Vec<u16> {
        use std::sync::Once;

        static REGISTER: Once = Once::new();
        let class_name: Vec<u16> = "NAVITO_SPLITTER\0".encode_utf16().collect();

        #[repr(C)]
        struct WndClassExW {
            cb_size: u32,
            style: u32,
            lpfn_wnd_proc: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> isize>,
            cb_cls_extra: i32,
            cb_wnd_extra: i32,
            h_instance: isize,
            h_icon: isize,
            h_cursor: isize,
            hbr_background: isize,
            lpsz_menu_name: *const u16,
            lpsz_class_name: *const u16,
            h_icon_sm: isize,
        }

        unsafe extern "system" {
            fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
            fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
        }
        #[link(name = "gdi32")]
        unsafe extern "system" {
            fn GetStockObject(i: i32) -> isize;
        }

        REGISTER.call_once(|| {
            let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
            let brush = unsafe { GetStockObject(4) };
            let wc = WndClassExW {
                cb_size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                lpfn_wnd_proc: Some(splitter_wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinst,
                h_icon: 0,
                h_cursor: 0,
                hbr_background: brush,
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
                h_icon_sm: 0,
            };
            unsafe {
                let _ = RegisterClassExW(&wc);
            }
        });
        class_name
    }

    fn sync(
        &mut self,
        window: &Window,
        dividers: &[crate::tabs::SplitDivider],
        proxy: &EventLoopProxy<AppEvent>,
    ) {
        use tao::platform::windows::WindowExtWindows;

        const WS_CHILD: u32 = 0x4000_0000;
        const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
        const WS_EX_LAYERED: u32 = 0x0008_0000;
        const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
        const LWA_ALPHA: u32 = 0x0000_0002;
        const GWLP_USERDATA: i32 = -21;
        const SWP_NOACTIVATE: u32 = 0x0010;
        const SWP_SHOWWINDOW: u32 = 0x0040;
        const SW_HIDE: i32 = 0;

        unsafe extern "system" {
            fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
            fn CreateWindowExW(
                dw_ex_style: u32,
                lp_class_name: *const u16,
                lp_window_name: *const u16,
                dw_style: u32,
                x: i32,
                y: i32,
                n_width: i32,
                n_height: i32,
                hwnd_parent: isize,
                h_menu: isize,
                h_instance: isize,
                lp_param: *const std::ffi::c_void,
            ) -> isize;
            fn SetLayeredWindowAttributes(
                hwnd: isize,
                cr_key: u32,
                b_alpha: u8,
                dw_flags: u32,
            ) -> i32;
            fn SetWindowLongPtrW(hwnd: isize, n_index: i32, dw_new_long: isize) -> isize;
            fn GetWindowLongPtrW(hwnd: isize, n_index: i32) -> isize;
            fn SetWindowPos(
                hwnd: isize,
                hwnd_insert_after: isize,
                x: i32,
                y: i32,
                cx: i32,
                cy: i32,
                u_flags: u32,
            ) -> i32;
            fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
        }

        let parent_hwnd = window.hwnd();
        let class_name = Self::ensure_class();
        let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };

        while self.handles.len() < dividers.len() {
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_NOACTIVATE,
                    class_name.as_ptr(),
                    std::ptr::null(),
                    WS_CHILD | WS_CLIPSIBLINGS,
                    0,
                    0,
                    6,
                    6,
                    parent_hwnd,
                    0,
                    hinst,
                    std::ptr::null(),
                )
            };
            if hwnd == 0 {
                break;
            }
            let state = Box::new(SplitterHandleState {
                window_id: window.id(),
                parent_hwnd,
                proxy: proxy.clone(),
                divider: std::cell::Cell::new(dividers[self.handles.len()]),
                active_drag: std::cell::Cell::new(None),
                last_click: std::cell::Cell::new(None),
            });
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
                let _ = SetLayeredWindowAttributes(hwnd, 0, 1, LWA_ALPHA);
            }
            self.handles.push(hwnd);
        }

        for (idx, &hwnd) in self.handles.iter().enumerate() {
            if let Some(&div) = dividers.get(idx) {
                let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
                if ptr != 0 {
                    let state = unsafe { &*(ptr as *const SplitterHandleState) };
                    state.divider.set(div);
                }
                let r = div.hit_rect;
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        0,
                        r.x,
                        r.y,
                        r.width.max(1) as i32,
                        r.height.max(1) as i32,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            } else {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for SplitHandlePool {
    fn drop(&mut self) {
        unsafe extern "system" {
            fn DestroyWindow(hwnd: isize) -> i32;
        }
        for hwnd in self.handles.drain(..) {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
struct SplitHandlePool;

#[cfg(not(target_os = "windows"))]
impl SplitHandlePool {
    fn new() -> Self {
        Self
    }

    fn sync(
        &mut self,
        _window: &Window,
        _dividers: &[crate::tabs::SplitDivider],
        _proxy: &EventLoopProxy<AppEvent>,
    ) {
    }
}

#[cfg(target_os = "windows")]
struct SubclassState {
    window_id: WindowId,
    proxy: EventLoopProxy<AppEvent>,
    dividers: Arc<Mutex<Vec<crate::tabs::SplitDivider>>>,
    active_split_drag: std::cell::Cell<Option<(crate::tabs::SplitDivider, f32)>>,
    last_split_click: std::cell::Cell<Option<(u64, std::time::Instant)>>,
}

#[cfg(target_os = "windows")]
fn find_divider_hit(
    dividers: &Arc<Mutex<Vec<crate::tabs::SplitDivider>>>,
    x: i32,
    y: i32,
) -> Option<crate::tabs::SplitDivider> {
    let guard = dividers.lock().ok()?;
    for div in guard.iter() {
        let r = div.hit_rect;
        if x >= r.x && x < r.x + r.width as i32 && y >= r.y && y < r.y + r.height as i32 {
            return Some(*div);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn set_split_resize_cursor(horizontal: bool) {
    const IDC_SIZEWE: usize = 32644;
    const IDC_SIZENS: usize = 32645;
    unsafe extern "system" {
        fn LoadCursorW(hinstance: isize, lp_cursor_name: usize) -> isize;
        fn SetCursor(hcursor: isize) -> isize;
    }
    let id = if horizontal { IDC_SIZEWE } else { IDC_SIZENS };
    unsafe {
        let cursor = LoadCursorW(0, id);
        if cursor != 0 {
            let _ = SetCursor(cursor);
        }
    }
}

#[cfg(target_os = "windows")]
type SubclassProc = Option<
    unsafe extern "system" fn(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
        uid_subclass: usize,
        dw_ref_data: usize,
    ) -> isize,
>;

#[cfg(target_os = "windows")]
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(
        hwnd: isize,
        pfn_subclass: SubclassProc,
        uid_subclass: usize,
        dw_ref_data: usize,
    ) -> i32;
    fn GetWindowSubclass(
        hwnd: isize,
        pfn_subclass: SubclassProc,
        uid_subclass: usize,
        pdw_ref_data: *mut usize,
    ) -> i32;
    fn RemoveWindowSubclass(hwnd: isize, pfn_subclass: SubclassProc, uid_subclass: usize) -> i32;
    fn DefSubclassProc(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn exit_sizemove_subclass_proc(
    hwnd: isize,
    msg: u32,
    wparam: usize,
    lparam: isize,
    uid_subclass: usize,
    dw_ref_data: usize,
) -> isize {
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_SETCURSOR: u32 = 0x0020;
    const WM_STYLECHANGING: u32 = 0x007C;
    const WM_DISPLAYCHANGE: u32 = 0x007E;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_NCCALCSIZE: u32 = 0x0083;
    const WM_NCHITTEST: u32 = 0x0084;
    const GWL_STYLE: i32 = -16;
    const WS_SYSMENU: u32 = 0x0008_0000;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_CAPTURECHANGED: u32 = 0x0215;
    const WM_EXITSIZEMOVE: u32 = 0x0232;
    const WM_DPICHANGED: u32 = 0x02E0;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const BLACK_BRUSH: i32 = 4;
    const SM_CXSIZEFRAME: i32 = 32;
    const SM_CYSIZEFRAME: i32 = 33;
    const SM_CXPADDEDBORDER: i32 = 92;
    const HTCLIENT: usize = 1;
    const HTLEFT: isize = 10;
    const HTRIGHT: isize = 11;
    const HTTOP: isize = 12;
    const HTTOPLEFT: isize = 13;
    const HTTOPRIGHT: isize = 14;
    const HTBOTTOM: isize = 15;
    const HTBOTTOMLEFT: isize = 16;
    const HTBOTTOMRIGHT: isize = 17;

    #[repr(C)]
    struct WinPoint {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct NcCalcSizeParams {
        rgrc: [windows::Win32::Foundation::RECT; 3],
        lppos: *mut std::ffi::c_void,
    }

    #[repr(C)]
    struct StyleStruct {
        style_old: u32,
        style_new: u32,
    }

    unsafe extern "system" {
        fn GetClientRect(hwnd: isize, lp_rect: *mut windows::Win32::Foundation::RECT) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut windows::Win32::Foundation::RECT) -> i32;
        fn IsZoomed(hwnd: isize) -> i32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
        fn GetSystemMetricsForDpi(n_index: i32, dpi: u32) -> i32;
        fn FillRect(hdc: isize, lprc: *const windows::Win32::Foundation::RECT, hbr: isize) -> i32;
        fn GetCursorPos(lp_point: *mut WinPoint) -> i32;
        fn ScreenToClient(hwnd: isize, lp_point: *mut WinPoint) -> i32;
        fn SetCapture(hwnd: isize) -> isize;
        fn ReleaseCapture() -> i32;
        fn GetDoubleClickTime() -> u32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetStockObject(i: i32) -> isize;
    }

    if msg == WM_STYLECHANGING && wparam == GWL_STYLE as usize && lparam != 0 {
        let st = unsafe { &mut *(lparam as *mut StyleStruct) };
        st.style_new &= !WS_SYSMENU;
    }

    if msg == WM_NCCALCSIZE {
        if wparam != 0 && lparam != 0 && unsafe { IsZoomed(hwnd) } != 0 {
            let params = unsafe { &mut *(lparam as *mut NcCalcSizeParams) };
            let is_fs = FULLSCREEN_HWND.load(Ordering::Relaxed) == hwnd
                || win32_rect_covers_monitor(hwnd, &params.rgrc[0]);
            if !is_fs {
                let raw_dpi = unsafe { GetDpiForWindow(hwnd) };
                let dpi = if raw_dpi == 0 { 96 } else { raw_dpi };
                let pad = unsafe { GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
                let frame_x = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) } + pad;
                let frame_y = unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) } + pad;
                params.rgrc[0].left += frame_x;
                params.rgrc[0].top += frame_y;
                params.rgrc[0].right -= frame_x;
                params.rgrc[0].bottom -= frame_y;
            }
        }
        return 0;
    }

    if msg == WM_NCHITTEST {
        if unsafe { IsZoomed(hwnd) } == 0 {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = windows::Win32::Foundation::RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rc) } != 0 {
                const RESIZE_BORDER: i32 = 6;
                let on_left = x >= rc.left && x < rc.left + RESIZE_BORDER;
                let on_right = x <= rc.right && x >= rc.right - RESIZE_BORDER;
                let on_top = y >= rc.top && y < rc.top + RESIZE_BORDER;
                let on_bottom = y <= rc.bottom && y >= rc.bottom - RESIZE_BORDER;
                if on_top && on_left {
                    return HTTOPLEFT;
                }
                if on_top && on_right {
                    return HTTOPRIGHT;
                }
                if on_bottom && on_left {
                    return HTBOTTOMLEFT;
                }
                if on_bottom && on_right {
                    return HTBOTTOMRIGHT;
                }
                if on_left {
                    return HTLEFT;
                }
                if on_right {
                    return HTRIGHT;
                }
                if on_top {
                    return HTTOP;
                }
                if on_bottom {
                    return HTBOTTOM;
                }
            }
        }
        return HTCLIENT as isize;
    }

    if msg == WM_ERASEBKGND {
        if !BACKDROP_IS_TRANSPARENT.load(Ordering::Relaxed) && wparam != 0 {
            let mut rc = windows::Win32::Foundation::RECT::default();
            if unsafe { GetClientRect(hwnd, &mut rc) } != 0 {
                let brush = unsafe { GetStockObject(BLACK_BRUSH) };
                if brush != 0 {
                    let _ = unsafe { FillRect(wparam as isize, &rc, brush) };
                }
            }
        }
        return 1;
    }
    if dw_ref_data != 0 {
        let state = unsafe { &*(dw_ref_data as *const SubclassState) };
        if msg == WM_SETCURSOR && wparam == hwnd as usize && (lparam as usize & 0xFFFF) == HTCLIENT
        {
            let mut pt = WinPoint { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut pt) } != 0
                && unsafe { ScreenToClient(hwnd, &mut pt) } != 0
                && let Some(div) = find_divider_hit(&state.dividers, pt.x, pt.y)
            {
                set_split_resize_cursor(div.horizontal);
                return 1;
            }
        } else if msg == WM_LBUTTONDOWN {
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            if let Some(div) = find_divider_hit(&state.dividers, x, y) {
                let now = std::time::Instant::now();
                let dbl_ms = unsafe { GetDoubleClickTime() } as u128;
                let is_double = state
                    .last_split_click
                    .get()
                    .map(|(prev_id, prev_t)| {
                        prev_id == div.split_id && now.duration_since(prev_t).as_millis() <= dbl_ms
                    })
                    .unwrap_or(false);
                if is_double {
                    state.last_split_click.set(None);
                    let _ = state.proxy.send_event(AppEvent::SetSplitRatio {
                        window_id: state.window_id,
                        split_id: div.split_id,
                        ratio: 0.5,
                        commit: true,
                    });
                } else {
                    state.last_split_click.set(Some((div.split_id, now)));
                    state.active_split_drag.set(Some((div, -1.0)));
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                    set_split_resize_cursor(div.horizontal);
                    let _ = state.proxy.send_event(AppEvent::SplitDragGuide {
                        window_id: state.window_id,
                        rect: Some(div.hit_rect),
                    });
                }
                return 0;
            }
        } else if msg == WM_MOUSEMOVE {
            if let Some((div, last_ratio)) = state.active_split_drag.get() {
                let x = (lparam as i16) as i32;
                let y = ((lparam >> 16) as i16) as i32;
                let raw_ratio = if div.horizontal {
                    (x - div.container.x) as f32 / div.container.width.max(1) as f32
                } else {
                    (y - div.container.y) as f32 / div.container.height.max(1) as f32
                };
                let ratio = crate::tabs::clamp_split_ratio(raw_ratio);
                set_split_resize_cursor(div.horizontal);
                if (ratio - last_ratio).abs() >= 0.002 {
                    state.active_split_drag.set(Some((div, ratio)));
                    let _ = state.proxy.send_event(AppEvent::SetSplitRatio {
                        window_id: state.window_id,
                        split_id: div.split_id,
                        ratio,
                        commit: false,
                    });
                }
                return 0;
            }
        } else if msg == WM_LBUTTONUP {
            if state.active_split_drag.take().is_some() {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let _ = state.proxy.send_event(AppEvent::SplitDragGuide {
                    window_id: state.window_id,
                    rect: None,
                });
                return 0;
            }
        } else if msg == WM_CAPTURECHANGED {
            if state.active_split_drag.take().is_some() {
                let _ = state.proxy.send_event(AppEvent::SplitDragGuide {
                    window_id: state.window_id,
                    rect: None,
                });
                return 0;
            }
        } else if msg == WM_EXITSIZEMOVE {
            let _ = state.proxy.send_event(AppEvent::WindowDragEnded {
                window_id: state.window_id,
            });
            let _ = state.proxy.send_event(AppEvent::ReconcileLayout {
                window_id: state.window_id,
                attempt: 0,
                dpi_event: false,
            });
        } else if msg == WM_DPICHANGED {
            if lparam != 0 {
                let suggested = unsafe { *(lparam as *const windows::Win32::Foundation::RECT) };
                let width = (suggested.right - suggested.left).max(1);
                let height = (suggested.bottom - suggested.top).max(1);
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        0,
                        suggested.left,
                        suggested.top,
                        width,
                        height,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            let _ = state.proxy.send_event(AppEvent::ReconcileLayout {
                window_id: state.window_id,
                attempt: 0,
                dpi_event: true,
            });
        } else if msg == WM_DISPLAYCHANGE {
            let _ = state.proxy.send_event(AppEvent::ReconcileLayout {
                window_id: state.window_id,
                attempt: 0,
                dpi_event: true,
            });
        } else if msg == WM_NCDESTROY {
            forget_window_backdrop(hwnd);
            let _ = unsafe {
                RemoveWindowSubclass(hwnd, Some(exit_sizemove_subclass_proc), uid_subclass)
            };
            unsafe {
                drop(Box::from_raw(dw_ref_data as *mut SubclassState));
            }
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

#[cfg(target_os = "windows")]
fn attach_exit_sizemove_subclass(
    window: &Window,
    proxy: EventLoopProxy<AppEvent>,
    dividers: Arc<Mutex<Vec<crate::tabs::SplitDivider>>>,
) {
    use tao::platform::windows::WindowExtWindows;

    let state = Box::new(SubclassState {
        window_id: window.id(),
        proxy,
        dividers,
        active_split_drag: std::cell::Cell::new(None),
        last_split_click: std::cell::Cell::new(None),
    });
    let hwnd = window.hwnd();
    let ptr = Box::into_raw(state) as usize;
    unsafe {
        if SetWindowSubclass(hwnd, Some(exit_sizemove_subclass_proc), SUBCLASS_ID, ptr) == 0 {
            drop(Box::from_raw(ptr as *mut SubclassState));
        }
    }
}

#[cfg(target_os = "windows")]
fn detach_exit_sizemove_subclass(window: &Window) {
    use tao::platform::windows::WindowExtWindows;

    let hwnd = window.hwnd();
    let mut ref_data = 0_usize;
    unsafe {
        if GetWindowSubclass(
            hwnd,
            Some(exit_sizemove_subclass_proc),
            SUBCLASS_ID,
            &mut ref_data,
        ) != 0
        {
            let _ = RemoveWindowSubclass(hwnd, Some(exit_sizemove_subclass_proc), SUBCLASS_ID);
            if ref_data != 0 {
                drop(Box::from_raw(ref_data as *mut SubclassState));
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_exit_sizemove_subclass(
    _window: &Window,
    _proxy: EventLoopProxy<AppEvent>,
    _dividers: Arc<Mutex<Vec<crate::tabs::SplitDivider>>>,
) {
}

#[cfg(not(target_os = "windows"))]
fn detach_exit_sizemove_subclass(_window: &Window) {}

impl Drop for DetachedWindow {
    fn drop(&mut self) {
        detach_exit_sizemove_subclass(&self.window);
    }
}

pub fn is_settings_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let base = lower.split(['?', '#']).next().unwrap_or(&lower);
    matches!(
        base,
        "app://settings"
            | "app://settings/"
            | "app://localhost/settings"
            | "app://localhost/settings/"
            | "http://app.localhost/settings"
            | "http://app.localhost/settings/"
    )
}

pub fn is_downloads_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let base = lower.split(['?', '#']).next().unwrap_or(&lower);
    matches!(
        base,
        "app://downloads"
            | "app://downloads/"
            | "app://localhost/downloads"
            | "app://localhost/downloads/"
            | "http://app.localhost/downloads"
            | "http://app.localhost/downloads/"
    )
}

pub fn is_unsafe_warning_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let base = lower.split(['?', '#']).next().unwrap_or(&lower);
    matches!(
        base,
        "app://unsafe-warning"
            | "app://unsafe-warning/"
            | "app://localhost/unsafe-warning"
            | "app://localhost/unsafe-warning/"
            | "http://app.localhost/unsafe-warning"
            | "http://app.localhost/unsafe-warning/"
    )
}

pub fn is_transparent_url(url: &str) -> bool {
    is_newtab_url(url) || is_settings_url(url) || is_downloads_url(url)
}

pub fn is_newtab_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "app://newtab"
            | "app://newtab/"
            | "app://newtab/newtab.html"
            | "app://localhost/newtab"
            | "app://localhost/newtab/"
            | "http://app.localhost/newtab"
            | "http://app.localhost/newtab/"
            | "https://app.localhost/newtab"
            | "https://app.localhost/newtab/"
    )
}

pub fn is_internal_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("app://")
        || lower.starts_with("http://app.localhost")
        || lower.starts_with("https://app.localhost")
        || lower.starts_with("about:")
}

pub fn canonical_url(url: &str) -> String {
    let trimmed = url.trim();
    if is_newtab_url(trimmed) {
        return APP_NEWTAB_URL.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "app://ui"
            | "app://ui/"
            | "app://localhost/ui"
            | "app://localhost/ui/"
            | "http://app.localhost/ui"
            | "http://app.localhost/ui/"
    ) {
        return APP_UI_URL.to_string();
    }
    if matches!(
        lower.as_str(),
        "app://addons"
            | "app://addons/"
            | "app://localhost/addons"
            | "app://localhost/addons/"
            | "http://app.localhost/addons"
            | "http://app.localhost/addons/"
    ) {
        return APP_ADDONS_URL.to_string();
    }
    if is_settings_url(trimmed) {
        return APP_SETTINGS_URL.to_string();
    }
    if is_downloads_url(trimmed) {
        return APP_DOWNLOADS_URL.to_string();
    }
    trimmed.to_string()
}

pub fn platform_load_url(url: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        if is_newtab_url(url) {
            return "http://app.localhost/newtab".to_string();
        }
        if url.eq_ignore_ascii_case(APP_UI_URL) || url.eq_ignore_ascii_case("app://ui/") {
            return "http://app.localhost/ui".to_string();
        }
        if url.eq_ignore_ascii_case(APP_ADDONS_URL) || url.eq_ignore_ascii_case("app://addons/") {
            return "http://app.localhost/addons".to_string();
        }
        if is_settings_url(url) {
            return "http://app.localhost/settings".to_string();
        }
        if is_downloads_url(url) {
            return "http://app.localhost/downloads".to_string();
        }
        if url.to_ascii_lowercase().starts_with("app://blocked") {
            let suffix = &url["app://blocked".len()..];
            return format!("http://app.localhost/blocked{suffix}");
        }
        if url.to_ascii_lowercase().starts_with("app://unsafe-warning") {
            let suffix = &url["app://unsafe-warning".len()..];
            return format!("http://app.localhost/unsafe-warning{suffix}");
        }
        if url.eq_ignore_ascii_case(APP_TILE_OVERLAY_URL)
            || url.eq_ignore_ascii_case("app://tile-overlay/")
        {
            return "http://app.localhost/tile-overlay".to_string();
        }
    }
    url.to_string()
}

fn addons_hub_rect_physical(size: PhysicalSize<u32>, scale: f64) -> Rect {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let bar_h = (CHROME_HEIGHT * s).round() as i32;
    let w = size.width as i32;
    let h = size.height as i32;
    let panel_w = ((396.0 * s).round() as i32).min((w - (20.0 * s).round() as i32).max(200));
    let panel_h =
        ((500.0 * s).round() as i32).min((h - bar_h - (16.0 * s).round() as i32).max(160));
    let x = (w - panel_w - (10.0 * s).round() as i32).max(0);
    PhysRect {
        x,
        y: bar_h + (2.0 * s).round() as i32,
        width: panel_w.max(1) as u32,
        height: panel_h.max(1) as u32,
    }
    .to_wry_rect()
}

fn addons_prompt_rect_physical(size: PhysicalSize<u32>, scale: f64) -> Rect {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let bar_h = (CHROME_HEIGHT * s).round() as i32;
    let w = size.width as i32;
    let h = size.height as i32;
    let panel_w = ((440.0 * s).round() as i32).min((w - (32.0 * s).round() as i32).max(200));
    let panel_h =
        ((310.0 * s).round() as i32).min((h - bar_h - (24.0 * s).round() as i32).max(160));
    let x = ((w - panel_w) / 2).max(0);
    let y = (bar_h + ((h - bar_h - panel_h) / 2).max((8.0 * s).round() as i32)).max(bar_h);
    PhysRect {
        x,
        y,
        width: panel_w.max(1) as u32,
        height: panel_h.max(1) as u32,
    }
    .to_wry_rect()
}

fn addons_shield_rect_physical(size: PhysicalSize<u32>, scale: f64) -> Rect {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let bar_h = (CHROME_HEIGHT * s).round() as i32;
    let w = size.width as i32;
    let h = size.height as i32;
    let panel_w = ((356.0 * s).round() as i32).min((w - (20.0 * s).round() as i32).max(200));
    let panel_h =
        ((296.0 * s).round() as i32).min((h - bar_h - (16.0 * s).round() as i32).max(160));
    let right_anchor = (w - (112.0 * s).round() as i32).max(panel_w + (10.0 * s).round() as i32);
    let x = (right_anchor - panel_w).max((10.0 * s).round() as i32);
    PhysRect {
        x,
        y: bar_h + (2.0 * s).round() as i32,
        width: panel_w.max(1) as u32,
        height: panel_h.max(1) as u32,
    }
    .to_wry_rect()
}

fn downloads_panel_rect_physical(
    size: PhysicalSize<u32>,
    scale: f64,
    anchor: Option<(f64, f64)>,
    desired_height_logical: f64,
    layout_mode: UiLayoutMode,
    bookmarks_extra: f64,
) -> Rect {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let w = size.width as i32;
    let h = size.height as i32;
    let margin = (10.0 * s).round() as i32;
    let panel_w = ((376.0 * s).round() as i32).min((w - margin * 2).max(220));
    let base_bar_h = match layout_mode {
        UiLayoutMode::TopBar => crate::settings::TOP_BAR_HEIGHT + bookmarks_extra,
        UiLayoutMode::CompactTop => crate::settings::COMPACT_TOP_HEIGHT + bookmarks_extra,
        UiLayoutMode::SidebarLeft => 0.0,
    };
    let default_y = ((base_bar_h + 2.0) * s).round() as i32;
    let (raw_x, raw_y) = match anchor {
        Some((anchor_right, anchor_bottom)) => {
            if matches!(layout_mode, UiLayoutMode::SidebarLeft) {
                let x = ((anchor_right + 8.0) * s).round() as i32;
                let y = (anchor_bottom * s).round() as i32
                    - (desired_height_logical * s).round() as i32;
                (x, y)
            } else {
                let x = (anchor_right * s).round() as i32 - panel_w;
                let y = (anchor_bottom * s).round() as i32 + (4.0 * s).round() as i32;
                (x, y)
            }
        }
        None => {
            if matches!(layout_mode, UiLayoutMode::SidebarLeft) {
                (
                    (248.0 * s).round() as i32,
                    (h - (desired_height_logical * s).round() as i32 - margin).max(margin),
                )
            } else {
                (w - panel_w - (112.0 * s).round() as i32, default_y)
            }
        }
    };
    let clamped_y = raw_y.max(margin).min((h - margin - 140).max(margin));
    let max_h = (h - clamped_y - margin).max(140);
    let panel_h = ((desired_height_logical.clamp(148.0, 420.0) * s).round() as i32).min(max_h);
    let x = raw_x.max(margin).min((w - panel_w - margin).max(margin));
    PhysRect {
        x,
        y: clamped_y,
        width: panel_w.max(1) as u32,
        height: panel_h.max(1) as u32,
    }
    .to_wry_rect()
}

const MAX_OVERLAY_COORD: f64 = 32_768.0;

fn sanitize_overlay_rects(rects: Vec<OverlayRect>) -> Vec<OverlayRect> {
    rects
        .into_iter()
        .filter(|r| {
            r.x.is_finite()
                && r.y.is_finite()
                && r.width.is_finite()
                && r.height.is_finite()
                && r.x >= 0.0
                && r.y >= 0.0
                && r.width > 0.0
                && r.height > 0.0
                && r.x <= MAX_OVERLAY_COORD
                && r.y <= MAX_OVERLAY_COORD
                && r.width <= MAX_OVERLAY_COORD
                && r.height <= MAX_OVERLAY_COORD
        })
        .take(16)
        .collect()
}

fn scale_overlay_rect(rect: OverlayRect, scale: f64, win_size: PhysicalSize<u32>) -> Option<PhysRect> {
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let max_w = i64::from(win_size.width.max(1)).min(i64::from(i32::MAX));
    let max_h = i64::from(win_size.height.max(1)).min(i64::from(i32::MAX));
    let x0 = (rect.x * scale).floor().clamp(0.0, max_w as f64) as i64;
    let y0 = (rect.y * scale).floor().clamp(0.0, max_h as f64) as i64;
    let x1 = ((rect.x + rect.width) * scale)
        .ceil()
        .clamp(0.0, max_w as f64) as i64;
    let y1 = ((rect.y + rect.height) * scale)
        .ceil()
        .clamp(0.0, max_h as f64) as i64;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(PhysRect {
        x: x0 as i32,
        y: y0 as i32,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    })
}

#[cfg(any(target_os = "windows", test))]
fn clamp_rect_edges(rect: PhysRect, win_w: u32, win_h: u32) -> Option<(i32, i32, i32, i32)> {
    let max_w = i64::from(win_w.max(1)).min(i64::from(i32::MAX));
    let max_h = i64::from(win_h.max(1)).min(i64::from(i32::MAX));
    let l = i64::from(rect.x).clamp(0, max_w);
    let t = i64::from(rect.y).clamp(0, max_h);
    let r = i64::from(rect.x)
        .saturating_add(i64::from(rect.width))
        .clamp(0, max_w);
    let b = i64::from(rect.y)
        .saturating_add(i64::from(rect.height))
        .clamp(0, max_h);
    if r <= l || b <= t {
        return None;
    }
    Some((l as i32, t as i32, r as i32, b as i32))
}

// --- Reader Mode (reversible DOM overlay) ---

const READER_MODE_TOGGLE_JS: &str = r#"(function(EXIT_TOKEN){
  const ID = '__navito_reader_overlay';
  const existing = document.getElementById(ID);
  const restoreOverflow = () => {
    const html = document.documentElement;
    const body = document.body;
    if (html && html.dataset.navitoPrevOverflow !== undefined) {
      html.style.overflow = html.dataset.navitoPrevOverflow;
      delete html.dataset.navitoPrevOverflow;
    }
    if (body && body.dataset.navitoPrevOverflow !== undefined) {
      body.style.overflow = body.dataset.navitoPrevOverflow;
      delete body.dataset.navitoPrevOverflow;
    }
  };
  if (existing) {
    existing.remove();
    restoreOverflow();
    return false;
  }
  const SKIP_TAGS = new Set(['SCRIPT','IFRAME','STYLE','FORM','NAV','ASIDE','FOOTER','NOSCRIPT','SVG','TEMPLATE','BUTTON','INPUT','SELECT','TEXTAREA']);
  const ALLOWED_TAGS = new Set(['H1','H2','H3','H4','P','BLOCKQUOTE','PRE','UL','OL','LI','FIGURE','FIGCAPTION','IMG']);
  const pickRoot = () => {
    const direct = document.querySelector('article') || document.querySelector('main') || document.querySelector('[role="main"]');
    if (direct && (direct.textContent || '').trim().length > 180) return direct;
    let best = null;
    let bestScore = 0;
    const candidates = document.querySelectorAll('section, div');
    for (const el of candidates) {
      if (el.closest('nav, aside, footer, header')) continue;
      const ps = el.querySelectorAll(':scope > p');
      if (!ps.length) continue;
      let pLen = 0;
      for (const p of ps) pLen += (p.textContent || '').trim().length;
      if (pLen < 120) continue;
      let aLen = 0;
      for (const a of el.querySelectorAll(':scope > p a')) aLen += (a.textContent || '').trim().length;
      const score = pLen - aLen * 0.8;
      if (score > bestScore) {
        bestScore = score;
        best = el;
      }
    }
    return best || document.body;
  };
  const safeImgUrl = (img) => {
    const raw = img.getAttribute('src') || img.currentSrc || '';
    if (!raw) return null;
    try {
      const parsed = new URL(raw, location.href);
      if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
        return parsed.href;
      }
    } catch (_) {}
    return null;
  };
  const isSkipped = (el) => {
    let cur = el;
    while (cur && cur.nodeType === 1) {
      if (SKIP_TAGS.has(cur.tagName)) return true;
      cur = cur.parentElement;
    }
    return false;
  };
  const buildNode = (src) => {
    if (!src || src.nodeType !== 1 || SKIP_TAGS.has(src.tagName)) return null;
    const tag = src.tagName;
    if (tag === 'IMG') {
      const url = safeImgUrl(src);
      if (!url) return null;
      const img = document.createElement('img');
      img.src = url;
      const alt = src.getAttribute('alt');
      if (alt) img.alt = alt;
      img.style.cssText = 'max-width:100%;height:auto;border-radius:10px;margin:16px 0;display:block;';
      return img;
    }
    if (!ALLOWED_TAGS.has(tag)) return null;
    const out = document.createElement(tag.toLowerCase());
    if (tag === 'UL' || tag === 'OL' || tag === 'FIGURE') {
      let count = 0;
      for (const child of src.children) {
        const built = buildNode(child);
        if (built) {
          out.appendChild(built);
          count += 1;
        }
      }
      return count > 0 ? out : null;
    }
    const text = (src.textContent || '').replace(/\s+/g, ' ').trim();
    if (!text) return null;
    out.textContent = text;
    if (tag === 'H1') out.style.cssText = 'font-size:2em;line-height:1.25;margin:0 0 18px;color:#f3f5fa;font-weight:700;';
    else if (tag === 'H2') out.style.cssText = 'font-size:1.45em;line-height:1.3;margin:28px 0 12px;color:#f3f5fa;font-weight:650;';
    else if (tag === 'H3' || tag === 'H4') out.style.cssText = 'font-size:1.18em;line-height:1.35;margin:22px 0 10px;color:#f0f2f8;font-weight:600;';
    else if (tag === 'P') out.style.cssText = 'margin:0 0 18px;';
    else if (tag === 'BLOCKQUOTE') out.style.cssText = 'margin:20px 0;padding:12px 18px;border-left:3px solid #6c5ce7;background:rgba(255,255,255,0.04);border-radius:0 8px 8px 0;color:#cbd5e1;';
    else if (tag === 'PRE') {
      out.textContent = src.textContent || '';
      out.style.cssText = 'margin:18px 0;padding:14px 16px;overflow-x:auto;border-radius:10px;background:#161a24;border:1px solid rgba(255,255,255,0.08);font-family:ui-monospace,Consolas,monospace;font-size:14px;line-height:1.55;';
    } else if (tag === 'LI') out.style.cssText = 'margin:6px 0;';
    else if (tag === 'FIGCAPTION') out.style.cssText = 'font-size:0.85em;color:#94a3b8;margin-top:6px;';
    return out;
  };
  const root = pickRoot();
  const overlay = document.createElement('div');
  overlay.id = ID;
  overlay.style.cssText = 'position:fixed;inset:0;z-index:2147483647;background:#0f1117;color:#e6e8ee;overflow-y:auto;font-family:"Segoe UI Variable",Inter,system-ui,sans-serif;-webkit-font-smoothing:antialiased;';
  const bar = document.createElement('div');
  bar.style.cssText = 'position:sticky;top:0;display:flex;align-items:center;justify-content:space-between;gap:12px;padding:10px 20px;background:rgba(15,17,23,0.92);border-bottom:1px solid rgba(255,255,255,0.08);z-index:2;';
  const host = document.createElement('span');
  host.textContent = location.hostname || 'Reader Mode';
  host.style.cssText = 'font-size:12px;font-weight:600;color:#9aa3b2;letter-spacing:0.01em;';
  const exitBtn = document.createElement('button');
  exitBtn.type = 'button';
  exitBtn.textContent = 'Exit Reader';
  exitBtn.style.cssText = 'height:28px;padding:0 12px;border-radius:999px;border:1px solid rgba(255,255,255,0.14);background:rgba(255,255,255,0.06);color:#e6e8ee;font-size:12px;font-weight:500;cursor:pointer;';
  exitBtn.addEventListener('click', () => {
    overlay.remove();
    restoreOverflow();
    if (window.ipc && typeof window.ipc.postMessage === 'function') {
      window.ipc.postMessage(JSON.stringify({ type: 'ExitReaderMode', token: EXIT_TOKEN }));
    }
  });
  bar.append(host, exitBtn);
  const article = document.createElement('div');
  article.style.cssText = 'max-width:68ch;margin:0 auto;padding:34px 24px 80px;font-size:18px;line-height:1.72;word-break:break-word;';
  const docH1 = document.querySelector('h1');
  if (docH1 && !root.contains(docH1)) {
    const builtH1 = buildNode(docH1);
    if (builtH1) article.appendChild(builtH1);
  }
  const selector = 'h1,h2,h3,h4,p,blockquote,pre,ul,ol,figure,img';
  const nodes = root.querySelectorAll(selector);
  for (const node of nodes) {
    if (isSkipped(node)) continue;
    if (node.parentElement && node.parentElement.closest('blockquote,pre,ul,ol,figure')) continue;
    if (node.tagName === 'IMG' && node.closest('figure')) continue;
    const built = buildNode(node);
    if (built) article.appendChild(built);
  }
  if (!article.childNodes.length && document.title) {
    const fallback = document.createElement('h1');
    fallback.textContent = document.title;
    article.appendChild(fallback);
  }
  const html = document.documentElement;
  const body = document.body;
  if (html && html.dataset.navitoPrevOverflow === undefined) {
    html.dataset.navitoPrevOverflow = html.style.overflow || '';
    html.style.overflow = 'hidden';
  }
  if (body && body.dataset.navitoPrevOverflow === undefined) {
    body.dataset.navitoPrevOverflow = body.style.overflow || '';
    body.style.overflow = 'hidden';
  }
  overlay.append(bar, article);
  (document.body || document.documentElement).appendChild(overlay);
  return true;
})(__NAVITO_READER_TOKEN__);"#;

fn build_reader_mode_toggle_js(token: &str) -> String {
    let json_token = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".to_string());
    READER_MODE_TOGGLE_JS.replace("__NAVITO_READER_TOKEN__", &json_token)
}

#[cfg(target_os = "windows")]
fn toggle_reader_mode_webview(
    webview: &WebView,
    tab_id: TabId,
    token: &str,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::ExecuteScriptCompletedHandler;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;

    let script = build_reader_mode_toggle_js(token);
    let js = HSTRING::from(script);
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw| {
        if hr.is_ok() {
            let active = serde_json::from_str::<bool>(&raw).unwrap_or(false);
            let _ = proxy.send_event(AppEvent::ReaderModeResult { tab_id, active });
        } else {
            eprintln!("[reader-mode] ExecuteScript callback error: {hr:?}");
        }
        Ok(())
    }));

    let result = unsafe {
        webview
            .controller()
            .CoreWebView2()
            .and_then(|core| core.ExecuteScript(&js, &handler))
    };
    if let Err(err) = result {
        eprintln!("[reader-mode] ExecuteScript failed: {err}");
    }
}

#[cfg(target_os = "windows")]
struct PendingFtsCapture {
    tab_id: TabId,
    seq: u64,
    core: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    url: String,
    domain: String,
    title: String,
    proxy: EventLoopProxy<AppEvent>,
}

#[cfg(target_os = "windows")]
thread_local! {
    static PENDING_FTS_CAPTURES: std::cell::RefCell<HashMap<usize, PendingFtsCapture>> =
        std::cell::RefCell::new(HashMap::new());
    static NEXT_FTS_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

#[cfg(target_os = "windows")]
fn cancel_pending_fts_capture_for_tab(tab_id: TabId) {
    unsafe extern "system" {
        fn KillTimer(hwnd: *mut std::ffi::c_void, u_id_event: usize) -> i32;
    }
    let removed_ids: Vec<usize> = PENDING_FTS_CAPTURES.with(|cell| {
        let Ok(mut map) = cell.try_borrow_mut() else {
            return Vec::new();
        };
        let ids: Vec<usize> = map
            .iter()
            .filter(|(_, entry)| entry.tab_id == tab_id)
            .map(|(&timer_id, _)| timer_id)
            .collect();
        for &timer_id in &ids {
            map.remove(&timer_id);
        }
        ids
    });
    for timer_id in removed_ids {
        unsafe {
            let _ = KillTimer(std::ptr::null_mut(), timer_id);
        }
    }
}

#[cfg(target_os = "windows")]
fn cancel_all_pending_fts_captures() {
    unsafe extern "system" {
        fn KillTimer(hwnd: *mut std::ffi::c_void, u_id_event: usize) -> i32;
    }
    let removed_ids: Vec<usize> = PENDING_FTS_CAPTURES.with(|cell| {
        let Ok(mut map) = cell.try_borrow_mut() else {
            return Vec::new();
        };
        let ids: Vec<usize> = map.keys().copied().collect();
        map.clear();
        ids
    });
    for timer_id in removed_ids {
        unsafe {
            let _ = KillTimer(std::ptr::null_mut(), timer_id);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn cancel_pending_fts_capture_for_tab(_tab_id: TabId) {}

#[cfg(not(target_os = "windows"))]
fn cancel_all_pending_fts_captures() {}

#[cfg(target_os = "windows")]
unsafe extern "system" fn fts_capture_timer_proc(
    _hwnd: isize,
    _msg: u32,
    timer_id: usize,
    _time: u32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        use webview2_com::ExecuteScriptCompletedHandler;
        use windows_core::HSTRING;

        unsafe extern "system" {
            fn KillTimer(hwnd: *mut std::ffi::c_void, u_id_event: usize) -> i32;
        }
        unsafe {
            let _ = KillTimer(std::ptr::null_mut(), timer_id);
        }

        let pending = PENDING_FTS_CAPTURES.with(|cell| {
            let Ok(mut map) = cell.try_borrow_mut() else {
                return None;
            };
            map.remove(&timer_id)
        });
        let Some(item) = pending else {
            return;
        };
        let read_js = HSTRING::from(
            "(() => { if (window !== window.top) return ''; const c = window.__navitoFtsCache; if (!c || c.url !== location.href) return ''; delete window.__navitoFtsCache; return c.text || ''; })()",
        );
        let url = item.url;
        let domain = item.domain;
        let title = item.title;
        let proxy = item.proxy;
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw| {
            if hr.is_ok()
                && let Ok(body) = serde_json::from_str::<String>(&raw)
                && !body.trim().is_empty()
            {
                let _ = proxy.send_event(AppEvent::HistoryContentCaptured {
                    url,
                    domain,
                    title,
                    body,
                });
            }
            Ok(())
        }));
        if let Err(err) = unsafe { item.core.ExecuteScript(&read_js, &handler) } {
            eprintln!("[fts] deferred ExecuteScript read failed: {err}");
        }
    }));
}

#[cfg(target_os = "windows")]
fn capture_history_content_webview(
    webview: &WebView,
    tab_id: TabId,
    url: String,
    domain: String,
    title: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::ExecuteScriptCompletedHandler;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;

    unsafe extern "system" {
        fn SetTimer(
            hwnd: *mut std::ffi::c_void,
            n_id_event: usize,
            u_elapse: u32,
            lp_timer_func: Option<unsafe extern "system" fn(isize, u32, usize, u32)>,
        ) -> usize;
        fn KillTimer(hwnd: *mut std::ffi::c_void, u_id_event: usize) -> i32;
    }

    cancel_pending_fts_capture_for_tab(tab_id);

    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return;
    };

    let schedule_js = HSTRING::from(
        "(() => { if (window !== window.top) return ''; if (!document.body) return ''; if (window.__navitoFtsScheduledUrl === location.href) return ''; window.__navitoFtsScheduledUrl = location.href; const run = () => { try { const text = (document.body ? document.body.innerText : '').replace(/\\s+/g, ' ').trim().slice(0, 16384); window.__navitoFtsCache = { url: location.href, text }; } catch (_) {} }; if (typeof window.requestIdleCallback === 'function') { window.requestIdleCallback(run, { timeout: 1500 }); } else { window.setTimeout(run, 1200); } return ''; })()",
    );
    let noop_handler = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    if let Err(err) = unsafe { core.ExecuteScript(&schedule_js, &noop_handler) } {
        eprintln!("[fts] ExecuteScript schedule failed: {err}");
        return;
    }

    let timer_id = unsafe { SetTimer(std::ptr::null_mut(), 0, 1600, Some(fts_capture_timer_proc)) };
    if timer_id == 0 {
        eprintln!("[fts] SetTimer failed for deferred FTS5 capture");
        return;
    }

    let seq = NEXT_FTS_SEQ.with(|c| {
        let current = c.get();
        c.set(current.wrapping_add(1).max(1));
        current
    });

    PENDING_FTS_CAPTURES.with(|cell| {
        let Ok(mut map) = cell.try_borrow_mut() else {
            unsafe {
                let _ = KillTimer(std::ptr::null_mut(), timer_id);
            }
            return;
        };
        if map.len() >= 16
            && let Some(oldest_id) = map
                .iter()
                .min_by_key(|(_, entry)| entry.seq)
                .map(|(&id, _)| id)
        {
            map.remove(&oldest_id);
            unsafe {
                let _ = KillTimer(std::ptr::null_mut(), oldest_id);
            }
        }
        map.insert(
            timer_id,
            PendingFtsCapture {
                tab_id,
                seq,
                core,
                url,
                domain,
                title,
                proxy,
            },
        );
    });
}

#[cfg(not(target_os = "windows"))]
fn capture_history_content_webview(
    _webview: &WebView,
    _tab_id: TabId,
    _url: String,
    _domain: String,
    _title: String,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

#[cfg(target_os = "windows")]
fn execute_script_for_mcp(
    webview: &WebView,
    script: &str,
    response: std::sync::mpsc::Sender<McpReply>,
) {
    use webview2_com::ExecuteScriptCompletedHandler;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;

    let js = HSTRING::from(script);
    let tx_err = response.clone();
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw| {
        if hr.is_err() {
            let _ = response.send(McpReply::Err(format!(
                "DOM script execution failed: {hr:?}"
            )));
            return Ok(());
        }
        let text = raw;
        let parsed = match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(serde_json::Value::String(inner)) => {
                serde_json::from_str::<serde_json::Value>(&inner)
                    .unwrap_or(serde_json::Value::String(inner))
            }
            Ok(other) => other,
            Err(_) => serde_json::Value::String(text),
        };
        let _ = response.send(McpReply::Ok(parsed));
        Ok(())
    }));

    let result = unsafe {
        webview
            .controller()
            .CoreWebView2()
            .and_then(|core| core.ExecuteScript(&js, &handler))
    };
    if let Err(err) = result {
        let _ = tx_err.send(McpReply::Err(format!(
            "Failed to invoke ExecuteScript on WebView2: {err}"
        )));
    }
}

#[cfg(not(target_os = "windows"))]
fn execute_script_for_mcp(
    _webview: &WebView,
    _script: &str,
    response: std::sync::mpsc::Sender<McpReply>,
) {
    let _ = response.send(McpReply::Err(
        "Async DOM extraction is currently available only on Windows/WebView2".to_string(),
    ));
}

#[cfg(target_os = "windows")]
fn execute_script_for_local_ai(
    webview: &WebView,
    script: &str,
    request_id: u64,
    prompt: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::ExecuteScriptCompletedHandler;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;

    let js = HSTRING::from(script);
    let err_proxy = proxy.clone();
    let err_prompt = prompt.clone();
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw| {
        let context = if hr.is_err() {
            String::new()
        } else {
            match serde_json::from_str::<serde_json::Value>(&raw) {
                Ok(serde_json::Value::String(inner)) => {
                    serde_json::from_str::<serde_json::Value>(&inner)
                        .ok()
                        .and_then(|v| v.get("text").and_then(serde_json::Value::as_str).map(String::from))
                        .unwrap_or(inner)
                }
                Ok(other) => other
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .map(String::from)
                    .unwrap_or_default(),
                Err(_) => String::new(),
            }
        };
        let _ = proxy.send_event(AppEvent::LocalAiContextCaptured {
            request_id,
            prompt: prompt.clone(),
            context,
        });
        Ok(())
    }));

    let result = unsafe {
        webview
            .controller()
            .CoreWebView2()
            .and_then(|core| core.ExecuteScript(&js, &handler))
    };
    if result.is_err() {
        let _ = err_proxy.send_event(AppEvent::LocalAiContextCaptured {
            request_id,
            prompt: err_prompt,
            context: String::new(),
        });
    }
}

#[cfg(not(target_os = "windows"))]
fn execute_script_for_local_ai(
    _webview: &WebView,
    _script: &str,
    request_id: u64,
    prompt: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    let _ = proxy.send_event(AppEvent::LocalAiContextCaptured {
        request_id,
        prompt,
        context: String::new(),
    });
}

fn ensure_profile_subdir(name: &str) -> PathBuf {
    if let Some(root) = addons::navito_root() {
        let dir = root.join(name);
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }
    let fallback = std::env::temp_dir().join(format!("navito_{name}"));
    let _ = fs::create_dir_all(&fallback);
    fallback
}

fn build_child_webview(
    builder: WebViewBuilder<'_>,
    window: &Window,
    #[cfg(target_os = "linux")] fixed_container: &gtk::Fixed,
) -> wry::Result<WebView> {
    #[cfg(not(target_os = "linux"))]
    {
        builder.build_as_child(window)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = window;
        builder.build_gtk(fixed_container)
    }
}

pub fn load_window_icon() -> Option<Icon> {
    let image = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).ok()
}

fn send_event_to_webview(webview: &WebView, event: &HostEvent) {
    if let Ok(script) = event.to_script() {
        let _ = webview.evaluate_script(&script);
    }
}

fn percent_decode_simple(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn shift_rect_y_physical(rect: Rect, dy: i32) -> Rect {
    if dy == 0 {
        return rect;
    }
    let pos = rect.position.to_physical::<i32>(1.0);
    let size = rect.size.to_physical::<u32>(1.0);
    PhysRect {
        x: pos.x,
        y: pos.y + dy,
        width: size.width,
        height: size.height,
    }
    .to_wry_rect()
}

fn toggle_webview_devtools(webview: &WebView) {
    if webview.is_devtools_open() {
        webview.close_devtools();
    } else {
        webview.open_devtools();
    }
}

#[cfg(target_os = "windows")]
fn hard_reload_webview(webview: &WebView) {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;

    let method = HSTRING::from("Page.reload");
    let params = HSTRING::from("{\"ignoreCache\":true}");
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    let ok = unsafe {
        webview
            .webview()
            .CallDevToolsProtocolMethod(&method, &params, &handler)
            .is_ok()
    };
    if !ok {
        let _ = webview.reload();
    }
}

#[cfg(not(target_os = "windows"))]
fn hard_reload_webview(webview: &WebView) {
    if webview.evaluate_script("location.reload();").is_err() {
        let _ = webview.reload();
    }
}

#[cfg(target_os = "windows")]
fn stop_webview_loading(webview: &WebView) {
    use wry::WebViewExtWindows;
    unsafe {
        let _ = webview.webview().Stop();
    }
}

#[cfg(not(target_os = "windows"))]
fn stop_webview_loading(webview: &WebView) {
    let _ = webview.evaluate_script("window.stop();");
}

fn spawn_https_probe(
    tab_id: TabId,
    original_url: String,
    upgraded_url: String,
    host: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    std::thread::spawn(move || {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_millis(1500)))
            .build()
            .new_agent();
        let https_ok = agent.head(&upgraded_url).call().is_ok();
        let _ = proxy.send_event(AppEvent::HttpFallbackCheckResult {
            tab_id,
            original_url,
            upgraded_url,
            host,
            https_ok,
        });
    });
}

#[cfg(target_os = "windows")]
fn attach_certificate_handler(
    webview: &WebView,
    tab_id: TabId,
    exceptions: security::SecurityExceptions,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW,
        COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL, ICoreWebView2_14,
    };
    use webview2_com::ServerCertificateErrorDetectedEventHandler;
    use windows_core::{Interface, PWSTR};
    use wry::WebViewExtWindows;

    let Ok(core14) = webview.webview().cast::<ICoreWebView2_14>() else {
        return;
    };

    unsafe {
        let handler =
            ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut uri_ptr = PWSTR::null();
                if args.RequestUri(&mut uri_ptr).is_err() {
                    return Ok(());
                }
                let uri = uri_ptr.to_string().unwrap_or_default();
                let host = adblock_engine::extract_domain(&uri);
                if exceptions.is_host_allowed(&host, crate::ipc::UnsafeExceptionKind::InvalidCert) {
                    let _ =
                        args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW);
                } else {
                    let _ = args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL);
                    let warning_url = format!(
                        "{APP_UNSAFE_WARNING_URL}?reason=cert&target={}&host={}",
                        security::encode_blocked_url_query(&uri),
                        security::encode_blocked_url_query(&host)
                    );
                    let _ = proxy.send_event(AppEvent::RedirectToUrl {
                        tab_id,
                        url: warning_url,
                    });
                }
                Ok(())
            }));
        let mut token = 0_i64;
        let _ = core14.add_ServerCertificateErrorDetected(&handler, &mut token);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_certificate_handler(
    _webview: &WebView,
    _tab_id: TabId,
    _exceptions: security::SecurityExceptions,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

#[cfg(target_os = "windows")]
fn win32_cursor_pos() -> Option<(i32, i32)> {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    unsafe extern "system" {
        fn GetCursorPos(lp_point: *mut Point) -> i32;
    }
    let mut point = Point { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut point) } != 0 {
        Some((point.x, point.y))
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn win32_is_lbutton_down() -> bool {
    unsafe extern "system" {
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }
    unsafe { (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0 }
}

#[cfg(target_os = "windows")]
fn win32_client_size_dpi_scale(window: &Window) -> (PhysicalSize<u32>, u32, f64) {
    use tao::platform::windows::WindowExtWindows;

    unsafe extern "system" {
        fn GetClientRect(hwnd: isize, lp_rect: *mut windows::Win32::Foundation::RECT) -> i32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
    }

    let hwnd = window.hwnd();
    let mut client_rect = windows::Win32::Foundation::RECT::default();
    let size = if unsafe { GetClientRect(hwnd, &mut client_rect) } != 0 {
        let w = (client_rect.right - client_rect.left).max(1) as u32;
        let h = (client_rect.bottom - client_rect.top).max(1) as u32;
        PhysicalSize::new(w, h)
    } else {
        window.inner_size()
    };
    let raw_dpi = unsafe { GetDpiForWindow(hwnd) };
    let (dpi, scale) = if raw_dpi > 0 {
        (raw_dpi, (raw_dpi as f64) / 96.0)
    } else {
        let fallback_scale = window.scale_factor().max(0.5);
        ((fallback_scale * 96.0).round() as u32, fallback_scale)
    };
    (size, dpi, scale.max(0.5))
}

#[cfg(target_os = "windows")]
fn win32_client_size_and_scale(window: &Window) -> (PhysicalSize<u32>, f64) {
    let (size, _dpi, scale) = win32_client_size_dpi_scale(window);
    (size, scale)
}

#[cfg(not(target_os = "windows"))]
fn win32_client_size_dpi_scale(window: &Window) -> (PhysicalSize<u32>, u32, f64) {
    let scale = window.scale_factor().max(0.5);
    let dpi = (scale * 96.0).round() as u32;
    (window.inner_size(), dpi, scale)
}

#[cfg(not(target_os = "windows"))]
fn win32_client_size_and_scale(window: &Window) -> (PhysicalSize<u32>, f64) {
    (window.inner_size(), window.scale_factor().max(0.5))
}

#[cfg(target_os = "windows")]
fn win32_monitor_handle(window: &Window) -> isize {
    use tao::platform::windows::WindowExtWindows;

    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    unsafe extern "system" {
        fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
    }
    unsafe { MonitorFromWindow(window.hwnd(), MONITOR_DEFAULTTONEAREST) }
}

#[cfg(not(target_os = "windows"))]
fn win32_monitor_handle(_window: &Window) -> isize {
    0
}

#[cfg(target_os = "windows")]
fn win32_bring_chrome_webview_to_top(chrome_ui: &WebView) {
    use wry::WebViewExtWindows;

    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_NOOWNERZORDER: u32 = 0x0200;

    unsafe extern "system" {
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }

    let mut child_hwnd = windows::Win32::Foundation::HWND::default();
    unsafe {
        if chrome_ui.controller().ParentWindow(&mut child_hwnd).is_ok() && !child_hwnd.0.is_null() {
            let _ = SetWindowPos(
                child_hwnd.0 as isize,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn win32_bring_chrome_webview_to_top(_chrome_ui: &WebView) {}

#[cfg(target_os = "windows")]
fn win32_os_build() -> u32 {
    #[repr(C)]
    struct OsVersionInfoW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(version_info: *mut OsVersionInfoW) -> i32;
    }
    let mut info = OsVersionInfoW {
        dw_os_version_info_size: std::mem::size_of::<OsVersionInfoW>() as u32,
        dw_major_version: 0,
        dw_minor_version: 0,
        dw_build_number: 0,
        dw_platform_id: 0,
        sz_csd_version: [0; 128],
    };
    if unsafe { RtlGetVersion(&mut info) } == 0 {
        info.dw_build_number
    } else {
        0
    }
}

#[cfg(target_os = "windows")]
fn backdrop_label(mode: BackdropMode) -> &'static str {
    match mode {
        BackdropMode::Solid => "dwm_none",
        BackdropMode::FrostedAcrylic => {
            if win32_os_build() >= 22621 {
                "dwm_acrylic"
            } else {
                "accent_acrylic"
            }
        }
        BackdropMode::PureTransparent => "dwm_pure_transparent",
    }
}

#[cfg(target_os = "windows")]
fn win32_set_dwm_blur_behind(hwnd: isize, empty_transparent_region: bool) -> bool {
    const DWM_BB_ENABLE: u32 = 0x1;
    const DWM_BB_BLURREGION: u32 = 0x2;

    #[repr(C)]
    struct DwmBlurBehind {
        dw_flags: u32,
        f_enable: i32,
        h_rgn_blur: isize,
        f_transition_on_maximized: i32,
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmEnableBlurBehindWindow(hwnd: isize, p_blur_behind: *const DwmBlurBehind) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> isize;
        fn DeleteObject(ho: isize) -> i32;
    }

    unsafe {
        if empty_transparent_region {
            let region = CreateRectRgn(0, 0, -1, -1);
            let bb = DwmBlurBehind {
                dw_flags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                f_enable: 1,
                h_rgn_blur: region,
                f_transition_on_maximized: 0,
            };
            let hr = DwmEnableBlurBehindWindow(hwnd, &bb);
            if region != 0 {
                let _ = DeleteObject(region);
            }
            if hr != 0 {
                eprintln!(
                    "[NavIto] DWM DwmEnableBlurBehindWindow(empty_transparent_region=true) failed: 0x{hr:08x}"
                );
                return false;
            }
            true
        } else {
            let bb = DwmBlurBehind {
                dw_flags: DWM_BB_ENABLE,
                f_enable: 0,
                h_rgn_blur: 0,
                f_transition_on_maximized: 0,
            };
            let hr = DwmEnableBlurBehindWindow(hwnd, &bb);
            if hr != 0 {
                eprintln!(
                    "[NavIto] DWM DwmEnableBlurBehindWindow(empty_transparent_region=false) failed: 0x{hr:08x}"
                );
                return false;
            }
            true
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn set_win32_accent_policy(
    hwnd: isize,
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
) -> bool {
    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attribute: u32,
        data: *mut std::ffi::c_void,
        size_of_data: usize,
    }

    type SetWcaFn = unsafe extern "system" fn(isize, *mut WindowCompositionAttribData) -> i32;

    const WCA_ACCENT_POLICY: u32 = 19;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(module_name: *const std::ffi::c_char) -> isize;
        fn GetProcAddress(
            module: isize,
            proc_name: *const std::ffi::c_char,
        ) -> *const std::ffi::c_void;
    }

    let user32 = unsafe { GetModuleHandleA(c"user32.dll".as_ptr()) };
    if user32 == 0 {
        eprintln!("[NavIto] DWM user32.dll handle unavailable for accent policy");
        return false;
    }
    let proc = unsafe { GetProcAddress(user32, c"SetWindowCompositionAttribute".as_ptr()) };
    if proc.is_null() {
        eprintln!("[NavIto] DWM SetWindowCompositionAttribute unavailable");
        return false;
    }
    let set_wca: SetWcaFn = unsafe { std::mem::transmute(proc) };
    let mut policy = AccentPolicy {
        accent_state,
        accent_flags,
        gradient_color,
        animation_id: 0,
    };
    let mut attrib = WindowCompositionAttribData {
        attribute: WCA_ACCENT_POLICY,
        data: (&mut policy as *mut AccentPolicy).cast(),
        size_of_data: std::mem::size_of::<AccentPolicy>(),
    };
    let ok = unsafe { set_wca(hwnd, &mut attrib) };
    if ok == 0 {
        eprintln!(
            "[NavIto] DWM SetWindowCompositionAttribute(state={accent_state}, flags={accent_flags}, color=0x{gradient_color:08x}) failed for hwnd {hwnd}"
        );
        return false;
    }
    true
}

#[cfg(target_os = "windows")]
thread_local! {
    static LAST_APPLIED_BACKDROP: std::cell::RefCell<HashMap<isize, BackdropMode>> =
        std::cell::RefCell::new(HashMap::new());
}

#[cfg(target_os = "windows")]
fn forget_window_backdrop(hwnd: isize) {
    LAST_APPLIED_BACKDROP.with(|cache| {
        cache.borrow_mut().remove(&hwnd);
    });
}

#[cfg(target_os = "windows")]
fn win32_rect_covers_monitor(hwnd: isize, rc: &windows::Win32::Foundation::RECT) -> bool {
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: windows::Win32::Foundation::RECT,
        rc_work: windows::Win32::Foundation::RECT,
        dw_flags: u32,
    }
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    unsafe extern "system" {
        fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(h_monitor: isize, lpmi: *mut MonitorInfo) -> i32;
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if hmon == 0 {
        return false;
    }
    let mut info = MonitorInfo {
        cb_size: std::mem::size_of::<MonitorInfo>() as u32,
        rc_monitor: windows::Win32::Foundation::RECT::default(),
        rc_work: windows::Win32::Foundation::RECT::default(),
        dw_flags: 0,
    };
    if unsafe { GetMonitorInfoW(hmon, &mut info) } == 0 {
        return false;
    }
    rc.left <= info.rc_monitor.left
        && rc.top <= info.rc_monitor.top
        && rc.right >= info.rc_monitor.right
        && rc.bottom >= info.rc_monitor.bottom
}

#[cfg(target_os = "windows")]
fn win32_set_fullscreen_dwm(hwnd: isize, fullscreen: bool) {
    if hwnd == 0 || win32_os_build() < 22000 {
        return;
    }
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_DONOTROUND: i32 = 1;
    const DWMWCP_ROUND: i32 = 2;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            dw_attribute: u32,
            pv_attribute: *const i32,
            cb_attribute: u32,
        ) -> i32;
    }
    let corner_pref: i32 = if fullscreen {
        DWMWCP_DONOTROUND
    } else {
        DWMWCP_ROUND
    };
    let border_color: i32 = DWMWA_COLOR_NONE as i32;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref,
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_color,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

#[cfg(target_os = "windows")]
fn apply_window_backdrop(
    hwnd: isize,
    mode: BackdropMode,
    force: bool,
) -> (&'static str, Option<i32>, Option<bool>, Option<bool>) {
    if !force {
        let unchanged = LAST_APPLIED_BACKDROP.with(|cache| {
            let mut map = cache.borrow_mut();
            if map.get(&hwnd) == Some(&mode) {
                true
            } else {
                map.insert(hwnd, mode);
                false
            }
        });
        if unchanged {
            return ("cached", None, None, None);
        }
    } else {
        LAST_APPLIED_BACKDROP.with(|cache| {
            cache.borrow_mut().insert(hwnd, mode);
        });
    }

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWA_COLOR_NONE: i32 = 0xFFFF_FFFE_u32 as i32;
    const DWMWCP_ROUND: i32 = 2;
    const DWMSBT_NONE: i32 = 1;
    const DWMSBT_TRANSIENTWINDOW: i32 = 3;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    #[repr(C)]
    struct Margins {
        cx_left_width: i32,
        cx_right_width: i32,
        cy_top_height: i32,
        cy_bottom_height: i32,
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            dw_attribute: u32,
            pv_attribute: *const i32,
            cb_attribute: u32,
        ) -> i32;
        fn DwmExtendFrameIntoClientArea(hwnd: isize, p_mar_inset: *const Margins) -> i32;
    }

    let build = win32_os_build();
    let dark_enabled: i32 = 1;
    let i32_size = std::mem::size_of::<i32>() as u32;

    unsafe {
        let hr_dark =
            DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark_enabled, i32_size);
        if hr_dark != 0 {
            eprintln!("[NavIto] DWM DWMWA_USE_IMMERSIVE_DARK_MODE failed: 0x{hr_dark:08x}");
        }

        if build >= 22000 {
            let border_color = DWMWA_COLOR_NONE;
            let hr_border =
                DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border_color, i32_size);
            if hr_border != 0 {
                eprintln!("[NavIto] DWM DWMWA_BORDER_COLOR failed: 0x{hr_border:08x}");
            }
            let corner_pref = DWMWCP_ROUND;
            let hr_corner =
                DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner_pref, i32_size);
            if hr_corner != 0 {
                eprintln!("[NavIto] DWM DWMWA_WINDOW_CORNER_PREFERENCE failed: 0x{hr_corner:08x}");
            }
        }

        let _ = set_win32_accent_policy(hwnd, ACCENT_DISABLED, 0, 0);

        match mode {
            BackdropMode::Solid => {
                let hr_sbt = if build >= 22621 {
                    let none_backdrop = DWMSBT_NONE;
                    let hr = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_SYSTEMBACKDROP_TYPE,
                        &none_backdrop,
                        i32_size,
                    );
                    if hr != 0 {
                        eprintln!(
                            "[NavIto] DWM reset DWMWA_SYSTEMBACKDROP_TYPE failed: 0x{hr:08x}"
                        );
                    }
                    Some(hr)
                } else {
                    None
                };
                let margins = Margins {
                    cx_left_width: 0,
                    cx_right_width: 0,
                    cy_top_height: 0,
                    cy_bottom_height: 0,
                };
                let hr_ext = DwmExtendFrameIntoClientArea(hwnd, &margins);
                if hr_ext != 0 {
                    eprintln!(
                        "[NavIto] DWM ExtendFrameIntoClientArea(solid) failed: 0x{hr_ext:08x}"
                    );
                }
                ("dwm_none", hr_sbt, None, None)
            }
            BackdropMode::FrostedAcrylic => {
                let bb_disabled = win32_set_dwm_blur_behind(hwnd, false);
                let margins = Margins {
                    cx_left_width: -1,
                    cx_right_width: -1,
                    cy_top_height: -1,
                    cy_bottom_height: -1,
                };
                let hr_ext = DwmExtendFrameIntoClientArea(hwnd, &margins);
                if hr_ext != 0 {
                    eprintln!(
                        "[NavIto] DWM ExtendFrameIntoClientArea(acrylic) failed: 0x{hr_ext:08x}"
                    );
                }
                if build >= 22621 {
                    let acrylic_backdrop = DWMSBT_TRANSIENTWINDOW;
                    let hr = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_SYSTEMBACKDROP_TYPE,
                        &acrylic_backdrop,
                        i32_size,
                    );
                    if hr == 0 {
                        ("dwm_acrylic", Some(hr), None, Some(bb_disabled))
                    } else {
                        eprintln!(
                            "[NavIto] DWM DWMWA_SYSTEMBACKDROP_TYPE(DWMSBT_TRANSIENTWINDOW) failed: 0x{hr:08x}, falling back to ACCENT_ENABLE_ACRYLICBLURBEHIND"
                        );
                        let wca_ok = set_win32_accent_policy(
                            hwnd,
                            ACCENT_ENABLE_ACRYLICBLURBEHIND,
                            2,
                            0xCC121216,
                        );
                        if wca_ok {
                            ("accent_acrylic", Some(hr), Some(true), Some(bb_disabled))
                        } else {
                            let _ = set_win32_accent_policy(hwnd, ACCENT_DISABLED, 0, 0);
                            let none_backdrop = DWMSBT_NONE;
                            let hr_reset = DwmSetWindowAttribute(
                                hwnd,
                                DWMWA_SYSTEMBACKDROP_TYPE,
                                &none_backdrop,
                                i32_size,
                            );
                            if hr_reset != 0 {
                                eprintln!(
                                    "[NavIto] DWM reset DWMWA_SYSTEMBACKDROP_TYPE failed: 0x{hr_reset:08x}"
                                );
                            }
                            let solid_margins = Margins {
                                cx_left_width: 0,
                                cx_right_width: 0,
                                cy_top_height: 0,
                                cy_bottom_height: 0,
                            };
                            let hr_solid = DwmExtendFrameIntoClientArea(hwnd, &solid_margins);
                            if hr_solid != 0 {
                                eprintln!(
                                    "[NavIto] DWM ExtendFrameIntoClientArea(solid_dark_fallback) failed: 0x{hr_solid:08x}"
                                );
                            }
                            (
                                "solid_dark_fallback",
                                Some(hr),
                                Some(false),
                                Some(bb_disabled),
                            )
                        }
                    }
                } else {
                    let wca_ok = set_win32_accent_policy(
                        hwnd,
                        ACCENT_ENABLE_ACRYLICBLURBEHIND,
                        2,
                        0xCC121216,
                    );
                    if wca_ok {
                        ("accent_acrylic", None, Some(true), Some(bb_disabled))
                    } else {
                        let _ = set_win32_accent_policy(hwnd, ACCENT_DISABLED, 0, 0);
                        let solid_margins = Margins {
                            cx_left_width: 0,
                            cx_right_width: 0,
                            cy_top_height: 0,
                            cy_bottom_height: 0,
                        };
                        let hr_solid = DwmExtendFrameIntoClientArea(hwnd, &solid_margins);
                        if hr_solid != 0 {
                            eprintln!(
                                "[NavIto] DWM ExtendFrameIntoClientArea(solid_dark_fallback) failed: 0x{hr_solid:08x}"
                            );
                        }
                        ("solid_dark_fallback", None, Some(false), Some(bb_disabled))
                    }
                }
            }
            BackdropMode::PureTransparent => {
                let hr_sbt = if build >= 22621 {
                    let none_backdrop = DWMSBT_NONE;
                    let hr = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_SYSTEMBACKDROP_TYPE,
                        &none_backdrop,
                        i32_size,
                    );
                    if hr != 0 {
                        eprintln!(
                            "[NavIto] DWM reset DWMWA_SYSTEMBACKDROP_TYPE failed: 0x{hr:08x}"
                        );
                    }
                    Some(hr)
                } else {
                    None
                };
                let margins = Margins {
                    cx_left_width: -1,
                    cx_right_width: -1,
                    cy_top_height: -1,
                    cy_bottom_height: -1,
                };
                let hr_ext = DwmExtendFrameIntoClientArea(hwnd, &margins);
                if hr_ext != 0 {
                    eprintln!(
                        "[NavIto] DWM ExtendFrameIntoClientArea(pure_transparent) failed: 0x{hr_ext:08x}"
                    );
                }
                let _ = win32_set_dwm_blur_behind(hwnd, true);
                ("dwm_pure_transparent", hr_sbt, None, None)
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn win32_redraw_window(hwnd: isize) {
    const RDW_INVALIDATE: u32 = 0x0001;
    const RDW_ALLCHILDREN: u32 = 0x0080;
    const RDW_UPDATENOW: u32 = 0x0100;

    unsafe extern "system" {
        fn RedrawWindow(
            hwnd: isize,
            lprc_update: *const std::ffi::c_void,
            hrgn_update: isize,
            flags: u32,
        ) -> i32;
    }

    unsafe {
        let _ = RedrawWindow(
            hwnd,
            std::ptr::null(),
            0,
            RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
        );
    }
}

#[cfg(target_os = "windows")]
fn win32_release_capture() {
    unsafe extern "system" {
        fn ReleaseCapture() -> i32;
    }
    unsafe {
        let _ = ReleaseCapture();
    }
}

#[cfg(not(target_os = "windows"))]
fn win32_release_capture() {}

#[cfg(target_os = "windows")]
fn win32_strip_sysmenu(hwnd: isize) {
    const GWL_STYLE: i32 = -16;
    const WS_SYSMENU: u32 = 0x0008_0000;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowLongW(hwnd: isize, n_index: i32) -> i32;
        fn SetWindowLongW(hwnd: isize, n_index: i32, dw_new_long: i32) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }

    unsafe {
        let current = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if current & WS_SYSMENU != 0 {
            let updated = current & !WS_SYSMENU;
            let _ = SetWindowLongW(hwnd, GWL_STYLE, updated as i32);
            let _ = SetWindowPos(
                hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

#[cfg(target_os = "windows")]
fn apply_window_background(window: &Window, mode: BackdropMode) {
    use tao::platform::windows::WindowExtWindows;

    let hwnd = window.hwnd();
    let (label, _hr_attr38, _wca_ok, _bb_disabled) = apply_window_backdrop(hwnd, mode, false);
    if label != "cached" {
        win32_redraw_window(hwnd);
    }
}

#[cfg(target_os = "windows")]
fn apply_window_background_forced(window: &Window, mode: BackdropMode) {
    use tao::platform::windows::WindowExtWindows;

    let hwnd = window.hwnd();
    let (_label, _hr_attr38, _wca_ok, _bb_disabled) = apply_window_backdrop(hwnd, mode, true);
    win32_redraw_window(hwnd);
}

fn clamp_window_width_to_monitor(window: &Window) -> bool {
    if window.is_maximized() {
        return false;
    }
    let Some(monitor) = window.current_monitor() else {
        return false;
    };
    let mon_size = monitor.size();
    let inner = window.inner_size();
    let outer = window.outer_size();
    if outer.width <= mon_size.width && inner.width <= mon_size.width {
        return false;
    }
    let frame_w = outer.width.saturating_sub(inner.width);
    let max_inner_w = mon_size.width.saturating_sub(frame_w).max(640);
    if inner.width > max_inner_w {
        window.set_inner_size(PhysicalSize::new(max_inner_w, inner.height));
        return true;
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PeekLayout {
    backdrop: PhysRect,
    header: PhysRect,
    webview: PhysRect,
}

fn effective_content_rect(content: PhysRect, scale: f64, ai_drawer_open: bool) -> PhysRect {
    if ai_drawer_open {
        compute_ai_drawer_rect(content, scale).0
    } else {
        content
    }
}

fn build_zapper_apply_script(selectors: &[String]) -> String {
    let mut css = String::new();
    for sel in selectors {
        if storage::is_valid_zapper_selector(sel) {
            css.push_str(sel.trim());
            css.push_str(" { display: none !important; }\n");
        }
    }
    let json_css = serde_json::to_string(&css).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const id = 'navito-zapper-rules';
  const css = {json_css};
  let el = document.getElementById(id);
  if (!css) {{
    if (el) el.remove();
    return;
  }}
  if (!el) {{
    el = document.createElement('style');
    el.id = id;
    (document.head || document.documentElement).appendChild(el);
  }}
  el.textContent = css;
}})();"#
    )
}

const ELEMENT_ZAPPER_JS: &str = r#"(() => {
  if (typeof window.__navitoZapperCleanup === 'function') {
    window.__navitoZapperCleanup();
  }
  const FORBIDDEN = new Set(['HTML', 'BODY', 'HEAD', 'SCRIPT', 'STYLE']);
  const overlay = document.createElement('div');
  overlay.id = 'navito-zapper-overlay';
  overlay.style.cssText = 'position:fixed;pointer-events:none;z-index:2147483647;background:rgba(99,102,241,0.22);border:2px solid rgba(129,140,248,0.95);border-radius:4px;box-sizing:border-box;display:none;transition:all 60ms ease;';

  const badge = document.createElement('div');
  badge.id = 'navito-zapper-badge';
  badge.style.cssText = 'position:fixed;pointer-events:none;z-index:2147483647;top:12px;left:50%;transform:translateX(-50%);padding:6px 12px;border-radius:999px;background:rgba(18,18,22,0.92);border:1px solid rgba(255,255,255,0.16);color:#f3f4f6;font:500 12px/1.3 system-ui,sans-serif;white-space:nowrap;max-width:90vw;overflow:hidden;text-overflow:ellipsis;';
  badge.textContent = 'Click: hide · ↑↓: parent/child · Esc: cancel';

  (document.documentElement || document.body).appendChild(overlay);
  (document.documentElement || document.body).appendChild(badge);

  let currentEl = null;
  let childStack = [];

  function isForbidden(el) {
    if (!el || el.nodeType !== 1) return true;
    if (el === overlay || el === badge || el.id === 'navito-zapper-overlay' || el.id === 'navito-zapper-badge' || el.id === 'navito-zapper-rules') return true;
    return FORBIDDEN.has(el.tagName);
  }

  function escapeIdent(s) {
    if (typeof CSS !== 'undefined' && typeof CSS.escape === 'function') {
      return CSS.escape(s);
    }
    return String(s).replace(/([^a-zA-Z0-9_-])/g, '\\$1');
  }

  function buildSelector(el) {
    if (isForbidden(el)) return '';
    if (el.id && !/^\d/.test(el.id) && el.id.length <= 64) {
      return '#' + escapeIdent(el.id);
    }
    const stableAttrs = ['data-testid', 'data-test-id', 'aria-label'];
    for (const attr of stableAttrs) {
      const val = el.getAttribute(attr);
      if (val && val.length <= 64 && !/[\{\}<>;\n\r]/.test(val)) {
        return el.tagName.toLowerCase() + '[' + attr + '="' + val.replace(/"/g, '\\"') + '"]';
      }
    }
    const parts = [];
    let cur = el;
    let depth = 0;
    while (cur && !isForbidden(cur) && depth < 4) {
      let part = cur.tagName.toLowerCase();
      if (cur.id && !/^\d/.test(cur.id) && cur.id.length <= 64) {
        parts.unshift('#' + escapeIdent(cur.id));
        break;
      }
      const cls = Array.from(cur.classList || []).filter((c) => c && c.length <= 32 && !/[:\[\]\/]/.test(c)).slice(0, 2);
      if (cls.length > 0) {
        part += '.' + cls.map(escapeIdent).join('.');
      }
      parts.unshift(part);
      cur = cur.parentElement;
      depth += 1;
    }
    const sel = parts.join(' > ').trim();
    if (!sel || sel.length > 256) return '';
    return sel;
  }

  function highlight(el) {
    if (isForbidden(el)) {
      overlay.style.display = 'none';
      currentEl = null;
      return;
    }
    currentEl = el;
    const r = el.getBoundingClientRect();
    overlay.style.display = 'block';
    overlay.style.left = Math.max(0, r.left) + 'px';
    overlay.style.top = Math.max(0, r.top) + 'px';
    overlay.style.width = Math.max(0, r.width) + 'px';
    overlay.style.height = Math.max(0, r.height) + 'px';
    const sel = buildSelector(el);
    badge.textContent = (sel ? sel + '  ·  ' : '') + 'Click: hide · ↑↓: parent/child · Esc: cancel';
  }

  function cleanup(sendCancel) {
    window.removeEventListener('mousemove', onMove, true);
    window.removeEventListener('click', onClick, true);
    window.removeEventListener('contextmenu', onCancel, true);
    window.removeEventListener('keydown', onKey, true);
    overlay.remove();
    badge.remove();
    delete window.__navitoZapperCleanup;
    if (sendCancel && window.ipc && window.ipc.postMessage) {
      window.ipc.postMessage(JSON.stringify({ type: 'CancelElementZapper' }));
    }
  }

  function onMove(e) {
    const el = document.elementFromPoint(e.clientX, e.clientY);
    if (!isForbidden(el) && el !== currentEl) {
      childStack = [];
      highlight(el);
    }
  }

  function onClick(e) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const target = currentEl || document.elementFromPoint(e.clientX, e.clientY);
    const sel = buildSelector(target);
    cleanup(false);
    if (!sel) {
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify({ type: 'CancelElementZapper' }));
      }
      return;
    }
    let style = document.getElementById('navito-zapper-rules');
    if (!style) {
      style = document.createElement('style');
      style.id = 'navito-zapper-rules';
      (document.head || document.documentElement).appendChild(style);
    }
    style.textContent += '\n' + sel + ' { display: none !important; }\n';
    if (window.ipc && window.ipc.postMessage) {
      window.ipc.postMessage(JSON.stringify({ type: 'SaveZappedElement', selector: sel }));
    }
  }

  function onCancel(e) {
    e.preventDefault();
    e.stopPropagation();
    cleanup(true);
  }

  function onKey(e) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      cleanup(true);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      e.stopPropagation();
      if (currentEl && currentEl.parentElement && !isForbidden(currentEl.parentElement)) {
        childStack.push(currentEl);
        highlight(currentEl.parentElement);
      }
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      e.stopPropagation();
      if (childStack.length > 0) {
        const prev = childStack.pop();
        highlight(prev);
      }
    }
  }

  window.__navitoZapperCleanup = () => cleanup(false);
  window.addEventListener('mousemove', onMove, true);
  window.addEventListener('click', onClick, true);
  window.addEventListener('contextmenu', onCancel, true);
  window.addEventListener('keydown', onKey, true);
})();"#;

fn compute_ai_drawer_rect(content: PhysRect, scale: f64) -> (PhysRect, PhysRect) {
    let desired_w = (360.0 * scale.max(0.1)).round().max(0.0) as i64;
    let content_w = i64::from(content.width);
    let max_drawer_w = (content_w - 320).max(0);
    let drawer_w = desired_w.min(max_drawer_w);
    let new_content_w = (content_w - drawer_w).max(0) as u32;
    let adjusted_content = PhysRect {
        x: content.x,
        y: content.y,
        width: new_content_w,
        height: content.height,
    };
    let drawer_rect = PhysRect {
        x: content.x.saturating_add(new_content_w as i32),
        y: content.y,
        width: drawer_w as u32,
        height: content.height,
    };
    (adjusted_content, drawer_rect)
}

fn compute_peek_layout(content: PhysRect, scale: f64) -> PeekLayout {
    let safe_scale = scale.max(0.1);
    let avail_w = content.width.max(1);
    let avail_h = content.height.max(1);
    let pad_x = ((24.0 * safe_scale).round() as u32).min(avail_w / 6);
    let pad_y = ((20.0 * safe_scale).round() as u32).min(avail_h / 6);
    let min_w = ((240.0 * safe_scale).round() as u32).min(avail_w);
    let min_h = ((160.0 * safe_scale).round() as u32).min(avail_h);
    let card_w = ((avail_w as f64 * 0.82).round() as u32)
        .min(avail_w.saturating_sub(pad_x.saturating_mul(2)))
        .max(min_w);
    let card_h = ((avail_h as f64 * 0.80).round() as u32)
        .min(avail_h.saturating_sub(pad_y.saturating_mul(2)))
        .max(min_h);
    let card_x = content
        .x
        .saturating_add((avail_w.saturating_sub(card_w) / 2) as i32);
    let card_y = content
        .y
        .saturating_add((avail_h.saturating_sub(card_h) / 2) as i32);
    let header_h = ((40.0 * safe_scale).round() as u32).min(card_h);
    PeekLayout {
        backdrop: content,
        header: PhysRect {
            x: card_x,
            y: card_y,
            width: card_w,
            height: header_h.max(1),
        },
        webview: PhysRect {
            x: card_x,
            y: card_y.saturating_add(header_h as i32),
            width: card_w,
            height: card_h.saturating_sub(header_h).max(1),
        },
    }
}

fn phys_to_logical_overlay_rect(rect: PhysRect, scale: f64) -> OverlayRect {
    let safe_scale = scale.max(0.1);
    OverlayRect {
        x: rect.x as f64 / safe_scale,
        y: rect.y as f64 / safe_scale,
        width: rect.width as f64 / safe_scale,
        height: rect.height as f64 / safe_scale,
    }
}

fn is_backdrop_covering_rect(rect: PhysRect, content: PhysRect) -> bool {
    let content_w = f64::from(content.width.max(1));
    let content_h = f64::from(content.height.max(1));
    f64::from(rect.width) >= content_w * 0.9 && f64::from(rect.height) >= content_h * 0.9
}

fn map_ipc_shortcut(action: &str, index: Option<usize>) -> Option<shortcuts::ShortcutAction> {
    match action {
        "new_tab" => Some(shortcuts::ShortcutAction::NewTab),
        "close_active_tab" => Some(shortcuts::ShortcutAction::CloseActiveTab),
        "reopen_closed_tab" => Some(shortcuts::ShortcutAction::ReopenClosedTab),
        "next_tab" => Some(shortcuts::ShortcutAction::NextTab),
        "prev_tab" => Some(shortcuts::ShortcutAction::PrevTab),
        "switch_tab_index" => index.map(shortcuts::ShortcutAction::SwitchTabIndex),
        "focus_omnibox" => Some(shortcuts::ShortcutAction::FocusOmnibox),
        "reload" => Some(shortcuts::ShortcutAction::Reload),
        "hard_reload" => Some(shortcuts::ShortcutAction::HardReload),
        "stop_loading" => Some(shortcuts::ShortcutAction::StopLoading),
        "open_find" => Some(shortcuts::ShortcutAction::OpenFind),
        "open_command_palette" => Some(shortcuts::ShortcutAction::OpenCommandPalette),
        "back" => Some(shortcuts::ShortcutAction::Back),
        "forward" => Some(shortcuts::ShortcutAction::Forward),
        "new_incognito_window" => Some(shortcuts::ShortcutAction::NewIncognitoWindow),
        "toggle_devtools" => Some(shortcuts::ShortcutAction::ToggleDevTools),
        "toggle_always_on_top" => Some(shortcuts::ShortcutAction::ToggleAlwaysOnTop),
        "copy_clean_url" => Some(shortcuts::ShortcutAction::CopyCleanUrl),
        "capture_screenshot" => Some(shortcuts::ShortcutAction::CaptureScreenshot),
        "toggle_sticky_notes" => Some(shortcuts::ShortcutAction::ToggleStickyNotes),
        "toggle_site_control" => Some(shortcuts::ShortcutAction::ToggleSiteControl),
        "toggle_mcp_panel" => Some(shortcuts::ShortcutAction::ToggleMcpPanel),
        "toggle_local_ai" => Some(shortcuts::ShortcutAction::ToggleLocalAi),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn clear_webview_browsing_data(
    webview: &WebView,
    cache: bool,
    cookies: bool,
    history: bool,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::ClearBrowsingDataCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_BROWSING_DATA_KINDS, COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY,
        COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE, COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES,
        COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, ICoreWebView2_13, ICoreWebView2Profile2,
    };
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    let mut raw_kinds = 0i32;
    if cache {
        raw_kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0;
        raw_kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
    }
    if cookies {
        raw_kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES.0;
    }
    if history {
        raw_kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0;
    }

    let ok = unsafe {
        if let Ok(core13) = webview.webview().cast::<ICoreWebView2_13>() {
            if let Ok(profile) = core13.Profile() {
                if let Ok(profile2) = profile.cast::<ICoreWebView2Profile2>() {
                    let done_proxy = proxy.clone();
                    let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |res| {
                        let _ = done_proxy.send_event(AppEvent::BrowsingDataCleared {
                            ok: res.is_ok(),
                            error: res.err().map(|e| e.to_string()),
                        });
                        Ok(())
                    }));
                    profile2
                        .ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS(raw_kinds), &handler)
                        .is_ok()
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        }
    };

    if !ok {
        let _ = proxy.send_event(AppEvent::BrowsingDataCleared {
            ok: false,
            error: Some("ICoreWebView2Profile2 no disponible".to_string()),
        });
    }
}

#[cfg(not(target_os = "windows"))]
fn clear_webview_browsing_data(
    _webview: &WebView,
    _cache: bool,
    _cookies: bool,
    _history: bool,
    proxy: EventLoopProxy<AppEvent>,
) {
    let _ = proxy.send_event(AppEvent::BrowsingDataCleared {
        ok: true,
        error: None,
    });
}

#[cfg(target_os = "windows")]
fn screen_content_rect(window: &Window, content_rect: PhysRect) -> PhysRect {
    use tao::platform::windows::WindowExtWindows;

    #[repr(C)]
    struct WinPoint {
        x: i32,
        y: i32,
    }
    unsafe extern "system" {
        fn ClientToScreen(hwnd: isize, lp_point: *mut WinPoint) -> i32;
    }

    let mut pt = WinPoint { x: 0, y: 0 };
    if unsafe { ClientToScreen(window.hwnd(), &mut pt) } != 0 {
        PhysRect {
            x: pt.x + content_rect.x,
            y: pt.y + content_rect.y,
            width: content_rect.width,
            height: content_rect.height,
        }
    } else if let Ok(origin) = window.outer_position() {
        PhysRect {
            x: origin.x + content_rect.x,
            y: origin.y + content_rect.y,
            width: content_rect.width,
            height: content_rect.height,
        }
    } else {
        content_rect
    }
}

#[cfg(not(target_os = "windows"))]
fn screen_content_rect(window: &Window, content_rect: PhysRect) -> PhysRect {
    if let Ok(origin) = window.outer_position() {
        PhysRect {
            x: origin.x + content_rect.x,
            y: origin.y + content_rect.y,
            width: content_rect.width,
            height: content_rect.height,
        }
    } else {
        content_rect
    }
}

fn win32_set_webview_visible_no_activate(webview: &WebView, visible: bool) {
    #[cfg(target_os = "windows")]
    {
        use wry::WebViewExtWindows;

        const SW_HIDE: i32 = 0;
        const SW_SHOWNOACTIVATE: i32 = 4;

        unsafe extern "system" {
            fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
        }

        let ctrl = webview.controller();
        let mut child_hwnd = windows::Win32::Foundation::HWND::default();
        unsafe {
            if ctrl.ParentWindow(&mut child_hwnd).is_ok() && !child_hwnd.0.is_null() {
                let _ = ShowWindow(
                    child_hwnd.0 as isize,
                    if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
                );
            }
            let _ = ctrl.SetIsVisible(visible);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = webview.set_visible(visible);
    }
}

fn build_settings_updated_event(settings: &crate::ipc::BrowserSettings) -> HostEvent {
    HostEvent::SettingsUpdated {
        settings: settings.clone(),
        current_version: updater::CURRENT_VERSION.to_string(),
        windows_transparency_enabled: read_windows_transparency_enabled(),
    }
}

#[cfg(target_os = "windows")]
fn read_windows_transparency_enabled() -> bool {
    use std::ffi::c_void;
    use std::ptr;

    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    const ERROR_SUCCESS: i32 = 0;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            hkey: isize,
            lp_sub_key: *const u16,
            lp_value: *const u16,
            dw_flags: u32,
            pdw_type: *mut u32,
            pv_data: *mut c_void,
            pcb_data: *mut u32,
        ) -> i32;
    }

    fn to_wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let sub_key = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = to_wide("EnableTransparency");
    let mut data: u32 = 1;
    let mut data_size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub_key.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut data as *mut u32).cast::<c_void>(),
            &mut data_size,
        )
    };
    if status == ERROR_SUCCESS {
        data != 0
    } else {
        true
    }
}

#[cfg(not(target_os = "windows"))]
fn read_windows_transparency_enabled() -> bool {
    true
}

fn open_windows_transparency_settings() {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Err(err) = std::process::Command::new("cmd")
            .raw_arg("/C start \"\" ms-settings:colors")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            eprintln!("[NavIto] Failed to open Windows transparency settings: {err}");
        }
    }
}

fn short_domain_for_pane(url: &str) -> String {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with(APP_NEWTAB_URL) || lower.starts_with("http://app.localhost/newtab") {
        return "New Tab".to_string();
    }
    if lower.starts_with(APP_SETTINGS_URL) || lower.starts_with("http://app.localhost/settings") {
        return "Settings".to_string();
    }
    if lower.starts_with(APP_DOWNLOADS_URL) || lower.starts_with("http://app.localhost/downloads") {
        return "Downloads".to_string();
    }
    let domain = adblock_engine::extract_domain(url);
    if !domain.is_empty() {
        return domain.strip_prefix("www.").unwrap_or(&domain).to_string();
    }
    "NavIto".to_string()
}

#[cfg(target_os = "windows")]
pub fn set_memory_usage_target_level(webview: &WebView, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    if let Ok(core19) = webview.webview().cast::<ICoreWebView2_19>() {
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        if let Err(err) = unsafe { core19.SetMemoryUsageTargetLevel(level) } {
            eprintln!("[NavIto] SetMemoryUsageTargetLevel(low={low}) failed: {err}");
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_memory_usage_target_level(_webview: &WebView, _low: bool) {}

#[cfg(target_os = "windows")]
fn try_suspend_webview(webview: &WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use webview2_com::TrySuspendCompletedHandler;
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    set_memory_usage_target_level(webview, true);
    if let Ok(core3) = webview.webview().cast::<ICoreWebView2_3>() {
        let handler = TrySuspendCompletedHandler::create(Box::new(|hr, _| {
            if let Err(err) = hr {
                eprintln!("[NavIto] TrySuspend completion failed: {err}");
            }
            Ok(())
        }));
        if let Err(err) = unsafe { core3.TrySuspend(&handler) } {
            eprintln!("[NavIto] TrySuspend failed: {err}");
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn try_suspend_webview(_webview: &WebView) {}

#[cfg(target_os = "windows")]
pub fn resume_webview(webview: &WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    set_memory_usage_target_level(webview, false);
    if let Ok(core3) = webview.webview().cast::<ICoreWebView2_3>()
        && let Err(err) = unsafe { core3.Resume() }
    {
        eprintln!("[NavIto] Resume failed: {err}");
    }
}

#[cfg(not(target_os = "windows"))]
pub fn resume_webview(_webview: &WebView) {}

#[cfg(target_os = "windows")]
fn attach_download_progress_handler(webview: &WebView, proxy: EventLoopProxy<AppEvent>) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_DOWNLOAD_STATE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, ICoreWebView2_4,
    };
    use webview2_com::{
        BytesReceivedChangedEventHandler, DownloadStartingEventHandler, StateChangedEventHandler,
        take_pwstr,
    };
    use windows_core::{Interface, PWSTR};
    use wry::WebViewExtWindows;

    let Ok(core4) = webview.webview().cast::<ICoreWebView2_4>() else {
        return;
    };
    unsafe {
        let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let Ok(op) = args.DownloadOperation() else {
                return Ok(());
            };
            let mut uri_ptr = PWSTR::null();
            if op.Uri(&mut uri_ptr).is_err() {
                return Ok(());
            }
            let url = take_pwstr(uri_ptr);

            let last_emit = Arc::new(Mutex::new(Option::<std::time::Instant>::None));
            let progress_last_emit = Arc::clone(&last_emit);
            let progress_proxy = proxy.clone();
            let progress_url = url.clone();
            let bytes_handler =
                BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
                    let Some(download_op) = sender else {
                        return Ok(());
                    };
                    let mut received = 0_i64;
                    let mut total = 0_i64;
                    let _ = download_op.BytesReceived(&mut received);
                    let total_opt =
                        if download_op.TotalBytesToReceive(&mut total).is_ok() && total > 0 {
                            Some(total as u64)
                        } else {
                            None
                        };
                    let received_u64 = received.max(0) as u64;
                    let reached_total = total_opt
                        .map(|t| t > 0 && received_u64 >= t)
                        .unwrap_or(false);
                    let now = std::time::Instant::now();
                    let allow = reached_total
                        || match progress_last_emit.lock() {
                            Ok(mut guard) => match *guard {
                                Some(prev)
                                    if now.duration_since(prev)
                                        < std::time::Duration::from_millis(180) =>
                                {
                                    false
                                }
                                _ => {
                                    *guard = Some(now);
                                    true
                                }
                            },
                            Err(_) => true,
                        };
                    if !allow {
                        return Ok(());
                    }
                    let _ = progress_proxy.send_event(AppEvent::DownloadProgress {
                        url: progress_url.clone(),
                        received_bytes: received_u64,
                        total_bytes: total_opt,
                        state: crate::ipc::DownloadProgressState::InProgress,
                    });
                    Ok(())
                }));
            let mut bytes_token = 0_i64;
            if let Err(err) = op.add_BytesReceivedChanged(&bytes_handler, &mut bytes_token) {
                eprintln!("[NavIto] add_BytesReceivedChanged failed: {err}");
            }

            let state_proxy = proxy.clone();
            let state_url = url;
            let state_handler = StateChangedEventHandler::create(Box::new(move |sender, _| {
                let Some(download_op) = sender else {
                    return Ok(());
                };
                let mut dl_state = COREWEBVIEW2_DOWNLOAD_STATE::default();
                if download_op.State(&mut dl_state).is_err() {
                    return Ok(());
                }
                let mapped_state = if dl_state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                    crate::ipc::DownloadProgressState::Completed
                } else if dl_state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                    crate::ipc::DownloadProgressState::Interrupted
                } else {
                    crate::ipc::DownloadProgressState::InProgress
                };
                let mut received = 0_i64;
                let mut total = 0_i64;
                let _ = download_op.BytesReceived(&mut received);
                let total_opt = if download_op.TotalBytesToReceive(&mut total).is_ok() && total > 0
                {
                    Some(total as u64)
                } else {
                    None
                };
                let _ = state_proxy.send_event(AppEvent::DownloadProgress {
                    url: state_url.clone(),
                    received_bytes: received.max(0) as u64,
                    total_bytes: total_opt,
                    state: mapped_state,
                });
                Ok(())
            }));
            let mut state_token = 0_i64;
            if let Err(err) = op.add_StateChanged(&state_handler, &mut state_token) {
                eprintln!("[NavIto] add_StateChanged failed: {err}");
            }
            Ok(())
        }));
        let mut token = 0_i64;
        if let Err(err) = core4.add_DownloadStarting(&handler, &mut token) {
            eprintln!("[NavIto] add_DownloadStarting failed: {err}");
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_download_progress_handler(_webview: &WebView, _proxy: EventLoopProxy<AppEvent>) {}

// --- Sincronización SPA (SourceChanged / HistoryChanged), Favicons y Foco ---

#[cfg(target_os = "windows")]
fn attach_spa_navigation_handlers(
    webview: &WebView,
    tab_id: TabId,
    window_id: Option<WindowId>,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::{HistoryChangedEventHandler, SourceChangedEventHandler, take_pwstr};
    use windows_core::{BOOL, PWSTR};
    use wry::WebViewExtWindows;

    let core = webview.webview();

    fn emit_url_state(
        view: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
        tab_id: TabId,
        window_id: Option<WindowId>,
        target_proxy: &EventLoopProxy<AppEvent>,
    ) {
        unsafe {
            let mut uri_ptr = PWSTR::null();
            if view.Source(&mut uri_ptr).is_err() {
                return;
            }
            let url = take_pwstr(uri_ptr);
            let mut can_back = BOOL(0);
            let mut can_forward = BOOL(0);
            let _ = view.CanGoBack(&mut can_back);
            let _ = view.CanGoForward(&mut can_forward);
            let event = match window_id {
                Some(win_id) => AppEvent::DetachedTabUrlUpdated {
                    window_id: win_id,
                    tab_id,
                    url,
                    can_go_back: can_back.as_bool(),
                    can_go_forward: can_forward.as_bool(),
                },
                None => AppEvent::TabUrlUpdated {
                    tab_id,
                    url,
                    can_go_back: can_back.as_bool(),
                    can_go_forward: can_forward.as_bool(),
                },
            };
            let _ = target_proxy.send_event(event);
        }
    }

    let src_proxy = proxy.clone();
    let src_handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(view) = sender {
            emit_url_state(&view, tab_id, window_id, &src_proxy);
        }
        Ok(())
    }));
    let mut src_token = 0_i64;
    unsafe {
        if let Err(err) = core.add_SourceChanged(&src_handler, &mut src_token) {
            eprintln!("[NavIto] add_SourceChanged failed: {err}");
        }
    }

    let hist_proxy = proxy;
    let hist_handler = HistoryChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(view) = sender {
            emit_url_state(&view, tab_id, window_id, &hist_proxy);
        }
        Ok(())
    }));
    let mut hist_token = 0_i64;
    unsafe {
        if let Err(err) = core.add_HistoryChanged(&hist_handler, &mut hist_token) {
            eprintln!("[NavIto] add_HistoryChanged failed: {err}");
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_spa_navigation_handlers(
    _webview: &WebView,
    _tab_id: TabId,
    _window_id: Option<WindowId>,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

#[cfg(target_os = "windows")]
const MAX_FAVICON_BYTES: usize = 512 * 1024;

#[cfg(target_os = "windows")]
fn read_istream_limited(
    stream: &windows::Win32::System::Com::IStream,
    max_bytes: usize,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0_u8; 8192];
    loop {
        if out.len() >= max_bytes {
            return Vec::new();
        }
        let to_read = buf.len().min(max_bytes - out.len()) as u32;
        let mut read = 0_u32;
        let hr = unsafe {
            stream.Read(
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                to_read,
                Some(&mut read),
            )
        };
        if hr.is_err() || read == 0 {
            break;
        }
        out.extend_from_slice(&buf[..read as usize]);
    }
    out
}

#[cfg(target_os = "windows")]
fn attach_favicon_handler(
    webview: &WebView,
    tab_id: TabId,
    window_id: Option<WindowId>,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, ICoreWebView2_15,
    };
    use webview2_com::{FaviconChangedEventHandler, GetFaviconCompletedHandler};
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    let Ok(core15) = webview.webview().cast::<ICoreWebView2_15>() else {
        return;
    };

    let handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
        let Some(view) = sender else {
            return Ok(());
        };
        let Ok(view15) = view.cast::<ICoreWebView2_15>() else {
            return Ok(());
        };
        let completed_proxy = proxy.clone();
        let completed = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
            let favicon = if hr.is_ok()
                && let Some(icon_stream) = stream
            {
                let bytes = read_istream_limited(&icon_stream, MAX_FAVICON_BYTES);
                if bytes.is_empty() {
                    String::new()
                } else {
                    format!("data:image/png;base64,{}", encode_base64(&bytes))
                }
            } else {
                String::new()
            };
            let event = match window_id {
                Some(win_id) => AppEvent::DetachedTabFaviconUpdated {
                    window_id: win_id,
                    tab_id,
                    favicon,
                },
                None => AppEvent::TabFaviconUpdated { tab_id, favicon },
            };
            let _ = completed_proxy.send_event(event);
            Ok(())
        }));
        unsafe {
            if let Err(err) = view15.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &completed) {
                eprintln!("[NavIto] GetFavicon failed: {err}");
            }
        }
        Ok(())
    }));

    let mut token = 0_i64;
    unsafe {
        if let Err(err) = core15.add_FaviconChanged(&handler, &mut token) {
            eprintln!("[NavIto] add_FaviconChanged failed: {err}");
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_favicon_handler(
    _webview: &WebView,
    _tab_id: TabId,
    _window_id: Option<WindowId>,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

#[cfg(target_os = "windows")]
pub fn focus_webview_safe(webview: &WebView) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows_core::BOOL;
    use wry::WebViewExtWindows;

    unsafe extern "system" {
        fn IsWindow(hwnd: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
    }

    let controller = webview.controller();
    unsafe {
        let mut parent_hwnd = HWND::default();
        if controller.ParentWindow(&mut parent_hwnd).is_err() || parent_hwnd.0.is_null() {
            return false;
        }
        let parent = parent_hwnd.0 as isize;
        if IsWindow(parent) == 0 || IsWindowVisible(parent) == 0 {
            return false;
        }
        let mut is_visible = BOOL::default();
        if controller.IsVisible(&mut is_visible).is_err() || !is_visible.as_bool() {
            return false;
        }
        let mut bounds = RECT::default();
        if controller.Bounds(&mut bounds).is_err()
            || bounds.right <= bounds.left
            || bounds.bottom <= bounds.top
        {
            return false;
        }
        if let Err(err) = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) {
            eprintln!("[NavIto] MoveFocus failed: {err}");
            return false;
        }
    }
    true
}

#[cfg(not(target_os = "windows"))]
pub fn focus_webview_safe(webview: &WebView) -> bool {
    webview.focus().is_ok()
}

fn move_webview_focus_programmatic(webview: &WebView) {
    let _ = focus_webview_safe(webview);
}

#[cfg(target_os = "windows")]
fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    unsafe extern "system" {
        fn OpenClipboard(hwnd_new_owner: isize) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: isize) -> isize;
        fn CloseClipboard() -> i32;
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> isize;
        fn GlobalLock(h_mem: isize) -> *mut u8;
        fn GlobalUnlock(h_mem: isize) -> i32;
        fn GlobalFree(h_mem: isize) -> isize;
    }

    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16
        .len()
        .checked_mul(std::mem::size_of::<u16>())
        .ok_or_else(|| "clipboard buffer overflow".to_string())?;

    unsafe {
        if OpenClipboard(0) == 0 {
            return Err("OpenClipboard failed".to_string());
        }
        if EmptyClipboard() == 0 {
            let _ = CloseClipboard();
            return Err("EmptyClipboard failed".to_string());
        }
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem == 0 {
            let _ = CloseClipboard();
            return Err("GlobalAlloc failed".to_string());
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            return Err("GlobalLock failed".to_string());
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr() as *const u8, ptr, byte_len);
        let _ = GlobalUnlock(hmem);
        if SetClipboardData(CF_UNICODETEXT, hmem) == 0 {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            return Err("SetClipboardData failed".to_string());
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn copy_text_to_clipboard(_text: &str) -> Result<(), String> {
    Err("Clipboard helper is only implemented on Windows".to_string())
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = if chunk.len() > 1 {
            chunk[1] as usize
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            chunk[2] as usize
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18) & 0x3F] as char);
        out.push(TABLE[(n >> 12) & 0x3F] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(n >> 6) & 0x3F] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[n & 0x3F] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(target_os = "windows")]
fn win32_clear_webview_region(webview: &WebView) {
    use wry::WebViewExtWindows;

    unsafe extern "system" {
        fn SetWindowRgn(hwnd: isize, hrgn: isize, b_redraw: i32) -> i32;
    }

    let mut child_hwnd = windows::Win32::Foundation::HWND::default();
    unsafe {
        if webview.controller().ParentWindow(&mut child_hwnd).is_ok() && !child_hwnd.0.is_null() {
            let _ = SetWindowRgn(child_hwnd.0 as isize, 0, 1);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn win32_clear_webview_region(_webview: &WebView) {}

#[cfg(target_os = "windows")]
fn win32_set_chrome_overlay_region(
    webview: &WebView,
    chrome: PhysRect,
    size: PhysicalSize<u32>,
    extra_rects: &[PhysRect],
) {
    win32_set_chrome_overlay_region_with_cutout(webview, chrome, size, &[], None, extra_rects);
}

#[cfg(target_os = "windows")]
fn win32_set_chrome_overlay_region_with_cutout(
    webview: &WebView,
    chrome: PhysRect,
    size: PhysicalSize<u32>,
    base_rects: &[PhysRect],
    cutout_rect: Option<PhysRect>,
    floating_rects: &[PhysRect],
) {
    use wry::WebViewExtWindows;

    const RGN_OR: i32 = 2;
    const RGN_DIFF: i32 = 4;

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> isize;
        fn CombineRgn(dst: isize, src1: isize, src2: isize, mode: i32) -> i32;
        fn DeleteObject(obj: isize) -> i32;
    }
    unsafe extern "system" {
        fn SetWindowRgn(hwnd: isize, hrgn: isize, b_redraw: i32) -> i32;
    }

    let mut child_hwnd = windows::Win32::Foundation::HWND::default();
    let ok = unsafe {
        webview.controller().ParentWindow(&mut child_hwnd).is_ok() && !child_hwnd.0.is_null()
    };
    if !ok {
        return;
    }

    let combined = unsafe { CreateRectRgn(0, 0, 0, 0) };
    if combined == 0 {
        return;
    }

    let combine_rect = |rect: PhysRect, mode: i32| unsafe {
        let Some((cl, ct, cr, cb)) = clamp_rect_edges(rect, size.width, size.height) else {
            return;
        };
        let part = CreateRectRgn(cl, ct, cr, cb);
        if part != 0 {
            let _ = CombineRgn(combined, combined, part, mode);
            let _ = DeleteObject(part);
        }
    };

    combine_rect(chrome, RGN_OR);
    for rect in base_rects {
        combine_rect(*rect, RGN_OR);
    }
    if let Some(hole) = cutout_rect {
        combine_rect(hole, RGN_DIFF);
    }
    for rect in floating_rects {
        combine_rect(*rect, RGN_OR);
    }

    unsafe {
        if SetWindowRgn(child_hwnd.0 as isize, combined, 1) == 0 {
            let _ = DeleteObject(combined);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn win32_set_chrome_overlay_region(
    _webview: &WebView,
    _chrome: PhysRect,
    _size: PhysicalSize<u32>,
    _extra_rects: &[PhysRect],
) {
}

#[cfg(not(target_os = "windows"))]
fn win32_set_chrome_overlay_region_with_cutout(
    _webview: &WebView,
    _chrome: PhysRect,
    _size: PhysicalSize<u32>,
    _base_rects: &[PhysRect],
    _cutout_rect: Option<PhysRect>,
    _floating_rects: &[PhysRect],
) {
}

#[cfg(target_os = "windows")]
fn win32_set_tiled_overlay_region(
    overlay: &WebView,
    panes: &[PhysRect],
    content: PhysRect,
    header_px: i32,
) {
    use wry::WebViewExtWindows;

    const RGN_OR: i32 = 2;

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> isize;
        fn CombineRgn(dst: isize, src1: isize, src2: isize, mode: i32) -> i32;
        fn DeleteObject(obj: isize) -> i32;
    }
    unsafe extern "system" {
        fn SetWindowRgn(hwnd: isize, hrgn: isize, b_redraw: i32) -> i32;
    }

    let mut child_hwnd = windows::Win32::Foundation::HWND::default();
    let ok = unsafe {
        overlay.controller().ParentWindow(&mut child_hwnd).is_ok() && !child_hwnd.0.is_null()
    };
    if !ok {
        return;
    }
    let border = 2_i32;
    let combined = unsafe { CreateRectRgn(0, 0, 0, 0) };
    if combined == 0 {
        return;
    }
    let add_rect = |l: i32, t: i32, r: i32, b: i32| unsafe {
        let part = CreateRectRgn(l, t, r, b);
        if part != 0 {
            let _ = CombineRgn(combined, combined, part, RGN_OR);
            let _ = DeleteObject(part);
        }
    };
    for pane in panes {
        let l = pane.x - content.x;
        let t = pane.y - content.y;
        let r = l + pane.width as i32;
        let b = t + pane.height as i32;
        add_rect(l, t, r, t + header_px.max(border));
        add_rect(l, t, l + border, b);
        add_rect(r - border, t, r, b);
        add_rect(l, b - border, r, b);
    }
    unsafe {
        if SetWindowRgn(child_hwnd.0 as isize, combined, 1) == 0 {
            let _ = DeleteObject(combined);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn win32_set_tiled_overlay_region(
    _overlay: &WebView,
    _panes: &[PhysRect],
    _content: PhysRect,
    _header_px: i32,
) {
}

fn show_tile_overlay(
    overlay: &WebView,
    chrome_ui: &WebView,
    content: PhysRect,
    preview: PhysRect,
    zone_label: &str,
    scale: f64,
) {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    apply_webview_bounds_with_scale(overlay, content, s);
    apply_tab_surface(overlay, true);
    win32_clear_webview_region(overlay);
    win32_set_webview_visible_no_activate(overlay, true);
    win32_bring_chrome_webview_to_top(overlay);
    win32_bring_chrome_webview_to_top(chrome_ui);
    send_event_to_webview(
        overlay,
        &HostEvent::TilePreview {
            visible: true,
            x: (preview.x - content.x) as f64 / s,
            y: (preview.y - content.y) as f64 / s,
            width: preview.width as f64 / s,
            height: preview.height as f64 / s,
            zone_label: zone_label.to_string(),
        },
    );
}

fn show_pane_drag_overlay(
    overlay: &WebView,
    chrome_ui: &WebView,
    content: PhysRect,
    preview: Option<(PhysRect, &str)>,
    scale: f64,
) {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    apply_webview_bounds_with_scale(overlay, content, s);
    apply_tab_surface(overlay, true);
    win32_clear_webview_region(overlay);
    win32_set_webview_visible_no_activate(overlay, true);
    win32_bring_chrome_webview_to_top(overlay);
    win32_bring_chrome_webview_to_top(chrome_ui);
    if let Some((rect, label)) = preview {
        send_event_to_webview(
            overlay,
            &HostEvent::TilePreview {
                visible: true,
                x: (rect.x - content.x) as f64 / s,
                y: (rect.y - content.y) as f64 / s,
                width: rect.width as f64 / s,
                height: rect.height as f64 / s,
                zone_label: label.to_string(),
            },
        );
    } else {
        send_event_to_webview(
            overlay,
            &HostEvent::TilePreview {
                visible: false,
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
                zone_label: String::new(),
            },
        );
    }
}

fn hide_tile_overlay(overlay: &WebView) {
    send_event_to_webview(
        overlay,
        &HostEvent::TilePreview {
            visible: false,
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            zone_label: String::new(),
        },
    );
    win32_set_webview_visible_no_activate(overlay, false);
}

#[cfg(target_os = "windows")]
fn attach_zoom_factor_handler(
    webview: &WebView,
    window_id: WindowId,
    tab_id: TabId,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::ZoomFactorChangedEventHandler;
    use wry::WebViewExtWindows;

    let ctrl = webview.controller();
    let handler = ZoomFactorChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(c) = sender {
            let mut factor = 1.0_f64;
            if unsafe { c.ZoomFactor(&mut factor) }.is_ok() {
                let _ = proxy.send_event(AppEvent::TabZoomFactorChanged {
                    window_id,
                    tab_id,
                    factor,
                });
            }
        }
        Ok(())
    }));
    let mut token = 0_i64;
    unsafe {
        let _ = ctrl.add_ZoomFactorChanged(&handler, &mut token);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_zoom_factor_handler(
    _webview: &WebView,
    _window_id: WindowId,
    _tab_id: TabId,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

#[cfg(target_os = "windows")]
fn attach_tab_focus_handler(
    webview: &WebView,
    window_id: WindowId,
    tab_id: TabId,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::FocusChangedEventHandler;
    use wry::WebViewExtWindows;

    let ctrl = webview.controller();
    let handler = FocusChangedEventHandler::create(Box::new(move |_, _| {
        let _ = proxy.send_event(AppEvent::TabFocused { window_id, tab_id });
        Ok(())
    }));
    let mut token = 0_i64;
    unsafe {
        let _ = ctrl.add_GotFocus(&handler, &mut token);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_tab_focus_handler(
    _webview: &WebView,
    _window_id: WindowId,
    _tab_id: TabId,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

#[cfg(target_os = "windows")]
fn attach_tab_media_and_fullscreen(
    webview: &WebView,
    tab_id: TabId,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use webview2_com::{
        ContainsFullScreenElementChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
        IsMutedChangedEventHandler,
    };
    use windows_core::{BOOL, Interface};
    use wry::WebViewExtWindows;

    let core = webview.webview();

    unsafe {
        let fs_proxy = proxy.clone();
        let fs_handler =
            ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(view) = sender {
                    let mut is_fs = BOOL::default();
                    if view.ContainsFullScreenElement(&mut is_fs).is_ok() {
                        let _ = fs_proxy.send_event(AppEvent::FullscreenChanged {
                            fullscreen: is_fs.as_bool(),
                        });
                    }
                }
                Ok(())
            }));
        let mut token = 0_i64;
        let _ = core.add_ContainsFullScreenElementChanged(&fs_handler, &mut token);

        if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
            let play_proxy = proxy.clone();
            let play_handler =
                IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(view) = sender.and_then(|v| v.cast::<ICoreWebView2_8>().ok()) {
                        let mut playing = BOOL::default();
                        let mut muted = BOOL::default();
                        let _ = view.IsDocumentPlayingAudio(&mut playing);
                        let _ = view.IsMuted(&mut muted);
                        let _ = play_proxy.send_event(AppEvent::TabAudioChanged {
                            tab_id,
                            is_playing: playing.as_bool(),
                            is_muted: muted.as_bool(),
                        });
                    }
                    Ok(())
                }));
            let mut play_token = 0_i64;
            let _ = core8.add_IsDocumentPlayingAudioChanged(&play_handler, &mut play_token);

            let mute_proxy = proxy;
            let mute_handler = IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(view) = sender.and_then(|v| v.cast::<ICoreWebView2_8>().ok()) {
                    let mut playing = BOOL::default();
                    let mut muted = BOOL::default();
                    let _ = view.IsDocumentPlayingAudio(&mut playing);
                    let _ = view.IsMuted(&mut muted);
                    let _ = mute_proxy.send_event(AppEvent::TabAudioChanged {
                        tab_id,
                        is_playing: playing.as_bool(),
                        is_muted: muted.as_bool(),
                    });
                }
                Ok(())
            }));
            let mut mute_token = 0_i64;
            let _ = core8.add_IsMutedChanged(&mute_handler, &mut mute_token);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_tab_media_and_fullscreen(
    _webview: &WebView,
    _tab_id: TabId,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

#[cfg(target_os = "windows")]
fn toggle_tab_mute_platform(webview: &WebView, currently_muted: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    if let Ok(core8) = webview.webview().cast::<ICoreWebView2_8>() {
        unsafe {
            let _ = core8.SetIsMuted(!currently_muted);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn toggle_tab_mute_platform(_webview: &WebView, _currently_muted: bool) {}

// --- Pruebas de invariantes multimonitor ---

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::compute_window_rects_physical;

    fn assert_invariants(
        layout_mode: UiLayoutMode,
        sidebar_collapsed: bool,
        show_bookmarks_bar: bool,
        w: u32,
        h: u32,
        scale: f64,
    ) {
        let (chrome, content) = compute_window_rects_physical(
            layout_mode,
            sidebar_collapsed,
            show_bookmarks_bar,
            w,
            h,
            scale,
        );
        assert!(chrome.width > 0 && chrome.height > 0);
        assert!(chrome.width <= w && chrome.height <= h);
        match layout_mode {
            UiLayoutMode::TopBar | UiLayoutMode::CompactTop => {
                assert_eq!(chrome.x, 0);
                assert_eq!(chrome.y, 0);
                assert_eq!(chrome.width, w);
                assert_eq!(content.x, 0);
                assert_eq!(content.y, chrome.height as i32);
                assert_eq!(content.width, w);
                assert_eq!(chrome.height + content.height, h);
            }
            UiLayoutMode::SidebarLeft => {
                assert_eq!(chrome.x, 0);
                assert_eq!(chrome.y, 0);
                assert_eq!(chrome.height, h);
                assert_eq!(content.x, chrome.width as i32);
                assert_eq!(content.y, 0);
                assert_eq!(content.height, h);
                assert_eq!(chrome.width + content.width, w);
            }
        }
    }

    #[test]
    fn multimonitor_layout_transitions_cover_full_client_without_overlap() {
        let monitors = [
            (2560, 1440, 1.0),
            (2560, 1440, 1.25),
            (1080, 1920, 1.0),
            (1080, 1920, 1.5),
        ];
        let layouts = [
            (UiLayoutMode::TopBar, false, false),
            (UiLayoutMode::TopBar, false, true),
            (UiLayoutMode::CompactTop, false, false),
            (UiLayoutMode::CompactTop, false, true),
            (UiLayoutMode::SidebarLeft, false, false),
            (UiLayoutMode::SidebarLeft, true, false),
        ];
        for (w, h, scale) in monitors {
            for (mode, collapsed, bookmarks) in layouts {
                assert_invariants(mode, collapsed, bookmarks, w, h, scale);
            }
        }
    }

    #[test]
    fn encodes_base64_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_base64(&[0x89, 0x50, 0x4E, 0x47]), "iVBORw==");
    }

    #[test]
    fn sanitizes_and_clamps_overlay_rects_without_overflow() {
        let sanitized = sanitize_overlay_rects(vec![
            OverlayRect {
                x: -1.0,
                y: 10.0,
                width: 100.0,
                height: 50.0,
            },
            OverlayRect {
                x: 10.0,
                y: 20.0,
                width: f64::INFINITY,
                height: 50.0,
            },
            OverlayRect {
                x: 12.0,
                y: 84.0,
                width: 248.0,
                height: 360.0,
            },
            OverlayRect {
                x: 40_000.0,
                y: 84.0,
                width: 248.0,
                height: 360.0,
            },
        ]);
        assert_eq!(sanitized.len(), 1);
        assert_eq!(sanitized[0].x, 12.0);

        let scaled = scale_overlay_rect(sanitized[0], 1.5, PhysicalSize::new(1920, 1080)).unwrap();
        assert_eq!(scaled.x, 18);
        assert_eq!(scaled.y, 126);
        assert_eq!(scaled.width, 372);
        assert_eq!(scaled.height, 540);

        let overflowing = PhysRect {
            x: 10,
            y: 20,
            width: u32::MAX,
            height: u32::MAX,
        };
        assert_eq!(
            clamp_rect_edges(overflowing, 1920, 1080),
            Some((10, 20, 1920, 1080))
        );
        assert_eq!(
            clamp_rect_edges(overflowing, u32::MAX, u32::MAX),
            Some((10, 20, i32::MAX, i32::MAX))
        );
    }

    #[test]
    fn embeds_reader_exit_token_safely() {
        let js = build_reader_mode_toggle_js("tok\"with'chars");
        assert!(js.contains("})(\"tok\\\"with'chars\");"));
        assert!(!js.contains("__NAVITO_READER_TOKEN__"));
    }

    #[test]
    fn computes_peek_layout_for_hidpi_and_sidebar() {
        let content_sidebar = PhysRect {
            x: 330,
            y: 60,
            width: 1590,
            height: 1020,
        };
        let layout = compute_peek_layout(content_sidebar, 1.5);
        assert_eq!(layout.backdrop, content_sidebar);
        assert_eq!(layout.header.height, 60);
        assert_eq!(layout.header.x, layout.webview.x);
        assert_eq!(layout.header.width, layout.webview.width);
        assert_eq!(
            layout.header.y + layout.header.height as i32,
            layout.webview.y
        );
        let logical_hdr = phys_to_logical_overlay_rect(layout.header, 1.5);
        assert!((logical_hdr.height - 40.0).abs() < 0.01);

        let small = PhysRect {
            x: 0,
            y: 78,
            width: 300,
            height: 220,
        };
        let small_layout = compute_peek_layout(small, 1.5);
        assert!(small_layout.webview.width <= small.width);
        assert!(small_layout.header.height + small_layout.webview.height <= small.height);

        assert!(is_backdrop_covering_rect(content_sidebar, content_sidebar));
        assert!(!is_backdrop_covering_rect(layout.header, content_sidebar));
    }
}
