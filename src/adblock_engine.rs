// --- Motor Brave Shields con adblock-rust y caché binaria ---

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use adblock::engine::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use tao::event_loop::EventLoopProxy;
use wry::WebView;

use crate::ipc::{AppEvent, TabId};
use crate::storage::Storage;

// --- Constantes y listas predeterminadas ---

pub const SETTING_ADBLOCK_ENABLED: &str = "adblock_enabled";
const ENGINE_CACHE_FILE: &str = "engine.dat";

const FILTER_LISTS: [(&str, &str); 6] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    (
        "easyprivacy.txt",
        "https://easylist.to/easylist/easyprivacy.txt",
    ),
    (
        "ublock-filters.txt",
        "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt",
    ),
    (
        "peter-lowe.txt",
        "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
    ),
    (
        "urlhaus.txt",
        "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-online.txt",
    ),
    (
        "phishing-army.txt",
        "https://phishing.army/download/phishing_army_blocklist.txt",
    ),
];

const DEFAULT_FILTER_RULES: &[&str] = &[
    "||doubleclick.net^",
    "||googlesyndication.com^",
    "||google-analytics.com^",
    "||googletagmanager.com^",
    "||googleadservices.com^",
    "||adservice.google.com^",
    "||ads.yahoo.com^",
    "||adnxs.com^",
    "||scorecardresearch.com^",
    "||taboola.com^",
    "||outbrain.com^",
    "||criteo.com^",
    "||hotjar.com^",
    "||clarity.ms^",
    "||connect.facebook.net/en_US/fbevents.js",
    "||youtube.com/api/stats/ads",
    "||youtube.com/pagead/",
    "||youtube.com/ptracking",
    "||googlevideo.com/videoplayback?*oad=",
    "||s.ytimg.com/yts/jsbin/player_ias",
    "youtube.com##ytd-ad-slot-renderer",
    "youtube.com##ytd-in-feed-ad-layout-renderer",
    "youtube.com##ytd-promoted-sparkles-web-renderer",
    "youtube.com##ytd-banner-promo-renderer",
    "youtube.com##.ytp-ad-module",
    "youtube.com###masthead-ad",
];

// --- Directorios locales ~/.navito/adblock/ ---

pub fn adblock_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .map(|home| home.join(".navito").join("adblock"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join(".navito").join("adblock"))
    }
}

pub fn engine_cache_path() -> Option<PathBuf> {
    adblock_dir().map(|dir| dir.join(ENGINE_CACHE_FILE))
}

// --- Estado compartido entre pestañas ---

pub struct AdblockState {
    pub engine: Engine,
    pub global_enabled: bool,
    pub whitelisted_domains: HashSet<String>,
}

#[derive(Clone)]
pub struct AdblockShields {
    state: Arc<RwLock<AdblockState>>,
    blocked_counts: Arc<Mutex<HashMap<TabId, u64>>>,
    block_local_scan: Arc<AtomicBool>,
}

impl AdblockShields {
    // --- Inicialización desde caché binaria ---

    pub fn new(storage: &Storage) -> Self {
        let global_enabled = storage
            .get_setting(SETTING_ADBLOCK_ENABLED)
            .ok()
            .flatten()
            .map(|val| val != "false" && val != "0")
            .unwrap_or(true);

        let whitelisted_domains = storage.load_adblock_whitelist().unwrap_or_default();
        let engine = load_cached_or_compile_engine();

        Self {
            state: Arc::new(RwLock::new(AdblockState {
                engine,
                global_enabled,
                whitelisted_domains,
            })),
            blocked_counts: Arc::new(Mutex::new(HashMap::new())),
            block_local_scan: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn set_block_local_scan(&self, enabled: bool) {
        self.block_local_scan.store(enabled, Ordering::Relaxed);
    }

    pub fn should_block_local_scan(&self, uri: &str, source_url: &str) -> bool {
        let enabled = self.block_local_scan.load(Ordering::Relaxed);
        crate::security::should_block_local_scan(uri, source_url, enabled)
    }

    pub fn shared_state(&self) -> Arc<RwLock<AdblockState>> {
        Arc::clone(&self.state)
    }

    // --- Controles globales y por dominio ---

    pub fn is_global_enabled(&self) -> bool {
        self.state
            .read()
            .map(|guard| guard.global_enabled)
            .unwrap_or(true)
    }

    pub fn is_site_enabled(&self, domain: &str) -> bool {
        let key = normalize_domain(domain);
        if key.is_empty() {
            return true;
        }
        self.state
            .read()
            .map(|guard| !guard.whitelisted_domains.contains(&key))
            .unwrap_or(true)
    }

    pub fn toggle_global(&self, storage: &Storage) -> bool {
        let next = !self.is_global_enabled();
        self.set_global(storage, next)
    }

    pub fn set_global(&self, storage: &Storage, enabled: bool) -> bool {
        if let Ok(mut guard) = self.state.write() {
            guard.global_enabled = enabled;
        }
        let _ = storage.set_setting(
            SETTING_ADBLOCK_ENABLED,
            if enabled { "true" } else { "false" },
        );
        enabled
    }

    pub fn toggle_site(&self, storage: &Storage, domain: &str) -> bool {
        let key = normalize_domain(domain);
        if key.is_empty() {
            return true;
        }
        let mut site_enabled = true;
        if let Ok(mut guard) = self.state.write() {
            if guard.whitelisted_domains.contains(&key) {
                guard.whitelisted_domains.remove(&key);
                site_enabled = true;
            } else {
                guard.whitelisted_domains.insert(key.clone());
                site_enabled = false;
            }
        }
        let _ = storage.set_adblock_whitelisted(&key, !site_enabled);
        site_enabled
    }

    // --- Contadores por pestaña ---

    pub fn reset_tab_count(&self, tab_id: TabId) {
        if let Ok(mut counts) = self.blocked_counts.lock() {
            counts.insert(tab_id, 0);
        }
    }

    pub fn remove_tab_count(&self, tab_id: TabId) {
        if let Ok(mut counts) = self.blocked_counts.lock() {
            counts.remove(&tab_id);
        }
    }

    pub fn blocked_count(&self, tab_id: TabId) -> u64 {
        self.blocked_counts
            .lock()
            .ok()
            .and_then(|counts| counts.get(&tab_id).copied())
            .unwrap_or(0)
    }

    pub fn record_block(&self, tab_id: TabId) -> u64 {
        if let Ok(mut counts) = self.blocked_counts.lock() {
            let entry = counts.entry(tab_id).or_insert(0);
            *entry += 1;
            return *entry;
        }
        0
    }

    // --- Evaluación de red sin bloqueos de escritura ---

    pub fn should_block(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
        method: &str,
    ) -> bool {
        if is_internal_or_local(url) {
            return false;
        }
        let source_domain = extract_domain(source_url);
        let Ok(guard) = self.state.read() else {
            return false;
        };
        if !guard.global_enabled {
            return false;
        }
        if !source_domain.is_empty() && guard.whitelisted_domains.contains(&source_domain) {
            return false;
        }
        let Ok(request) = Request::new(url, source_url, request_type, method) else {
            return false;
        };
        guard.engine.check_network_request(&request).should_block()
    }

    // --- Filtros cosméticos y scriptlets ---

    pub fn build_cosmetic_script(&self, url: &str) -> Option<String> {
        if is_internal_or_local(url) {
            return None;
        }
        let domain = extract_domain(url);
        let (css, injected_script) = {
            let guard = self.state.read().ok()?;
            if !guard.global_enabled {
                return None;
            }
            if !domain.is_empty() && guard.whitelisted_domains.contains(&domain) {
                return None;
            }
            let resources = guard.engine.url_cosmetic_resources(url);
            let mut rules: Vec<String> = resources
                .hide_selectors
                .into_iter()
                .map(|sel| format!("{sel} {{ display: none !important; }}"))
                .collect();
            if domain == "youtube.com" || domain.ends_with(".youtube.com") {
                rules.push(
                    "ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-promoted-sparkles-web-renderer, .ytp-ad-module, #masthead-ad { display: none !important; }".to_string(),
                );
            }
            (rules.join("\n"), resources.injected_script)
        };

        if css.is_empty() && injected_script.is_empty() {
            return None;
        }

        let mut script = String::new();
        if !css.is_empty() {
            let css_json = serde_json::to_string(&css).ok()?;
            script.push_str(&format!(
                "(() => {{ let el = document.getElementById('navito-cosmetic'); if (!el) {{ el = document.createElement('style'); el.id = 'navito-cosmetic'; (document.head || document.documentElement).appendChild(el); }} el.textContent = {css_json}; }})();"
            ));
        }
        if !injected_script.is_empty() {
            script.push_str(&format!(
                "\n(() => {{ try {{ {injected_script}\n }} catch (_) {{}} }})();"
            ));
        }
        Some(script)
    }

    // --- Actualización en segundo plano de listas y caché .dat ---

    pub fn spawn_list_update(&self, proxy: EventLoopProxy<AppEvent>) {
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let result = download_and_compile_lists();
            match result {
                Ok((new_engine, rules_count)) => {
                    if let Ok(mut guard) = state.write() {
                        guard.engine = new_engine;
                    }
                    let _ = proxy.send_event(AppEvent::AdblockListsUpdated {
                        ok: true,
                        rules_count,
                        error: None,
                    });
                }
                Err(err) => {
                    let _ = proxy.send_event(AppEvent::AdblockListsUpdated {
                        ok: false,
                        rules_count: 0,
                        error: Some(err),
                    });
                }
            }
        });
    }
}

// --- Compilación y caché binaria ---

fn load_cached_or_compile_engine() -> Engine {
    if let Some(cache_path) = engine_cache_path()
        && let Ok(bytes) = fs::read(&cache_path)
    {
        let mut engine = Engine::default();
        if engine.deserialize(&bytes).is_ok() {
            return engine;
        }
    }

    let (engine, _) = compile_from_disk_and_baseline();
    save_engine_cache(&engine);
    engine
}

fn compile_from_disk_and_baseline() -> (Engine, usize) {
    let mut filter_set = FilterSet::new(true);
    let mut rules_count = DEFAULT_FILTER_RULES.len();
    filter_set.add_filter_list(DEFAULT_FILTER_RULES.join("\n"), ParseOptions::default());

    if let Some(dir) = adblock_dir() {
        for (filename, _) in FILTER_LISTS {
            let path = dir.join(filename);
            if let Ok(content) = fs::read_to_string(path) {
                rules_count += content
                    .lines()
                    .filter(|line| {
                        let t = line.trim();
                        !t.is_empty() && !t.starts_with('!') && !t.starts_with('[')
                    })
                    .count();
                filter_set.add_filter_list(content, ParseOptions::default());
            }
        }
    }

    (Engine::new_with_filter_set(filter_set), rules_count)
}

fn download_and_compile_lists() -> Result<(Engine, usize), String> {
    let dir = adblock_dir().ok_or_else(|| "No se pudo resolver ~/.navito/adblock".to_string())?;
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;

    let mut downloaded_any = false;
    for (filename, url) in FILTER_LISTS {
        let fetched = ureq::get(url).call().and_then(|mut resp| {
            resp.body_mut()
                .with_config()
                .limit(32 * 1024 * 1024)
                .read_to_string()
        });
        if let Ok(text) = fetched
            && fs::write(dir.join(filename), text).is_ok()
        {
            downloaded_any = true;
        }
    }

    if !downloaded_any {
        return Err("No se pudo descargar ninguna lista de filtros".to_string());
    }

    let (engine, rules_count) = compile_from_disk_and_baseline();
    save_engine_cache(&engine);
    Ok((engine, rules_count))
}

fn save_engine_cache(engine: &Engine) {
    let Some(dir) = adblock_dir() else {
        return;
    };
    let _ = fs::create_dir_all(&dir);
    let cache_path = dir.join(ENGINE_CACHE_FILE);
    let serialized = engine.serialize();
    let _ = fs::write(cache_path, serialized);
}

// --- Interceptación de subrecursos en WebView2 (Windows) ---

#[cfg(target_os = "windows")]
pub fn attach_resource_blocker(
    webview: &WebView,
    tab_id: TabId,
    shields: AdblockShields,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
    };
    use webview2_com::{WebResourceRequestedEventHandler, take_pwstr};
    use windows_core::{HSTRING, PWSTR};
    use wry::WebViewExtWindows;

    let core_webview = webview.webview();
    let env = webview.environment();
    let all_filter = HSTRING::from("*");

    unsafe {
        if core_webview
            .AddWebResourceRequestedFilter(&all_filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)
            .is_err()
        {
            return;
        }

        let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let Ok(request) = args.Request() else {
                return Ok(());
            };

            let mut uri_ptr = PWSTR::null();
            if request.Uri(&mut uri_ptr).is_err() {
                return Ok(());
            }
            let uri = take_pwstr(uri_ptr);

            let source_url = match sender {
                Some(view) => {
                    let mut src_ptr = PWSTR::null();
                    if view.Source(&mut src_ptr).is_ok() {
                        take_pwstr(src_ptr)
                    } else {
                        uri.clone()
                    }
                }
                None => uri.clone(),
            };

            if shields.should_block_local_scan(&uri, &source_url) {
                let reason = HSTRING::from("Forbidden");
                let headers = HSTRING::from("");
                if let Ok(response) = env.CreateWebResourceResponse(None, 403, &reason, &headers) {
                    let _ = args.SetResponse(&response);
                }
                return Ok(());
            }

            if is_internal_or_local(&uri) {
                return Ok(());
            }

            let mut method_ptr = PWSTR::null();
            let method = if request.Method(&mut method_ptr).is_ok() {
                take_pwstr(method_ptr)
            } else {
                "GET".to_string()
            };

            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            let req_type = if args.ResourceContext(&mut ctx).is_ok() {
                match ctx {
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "document",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST => "xmlhttprequest",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "fetch",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
                    _ => "other",
                }
            } else {
                "other"
            };

            if shields.should_block(&uri, &source_url, req_type, &method) {
                let reason = HSTRING::from("Blocked");
                let headers = HSTRING::from("");
                if let Ok(response) = env.CreateWebResourceResponse(None, 204, &reason, &headers) {
                    let _ = args.SetResponse(&response);
                }
                let blocked_count = shields.record_block(tab_id);
                let domain = extract_domain(&source_url);
                let _ = proxy.send_event(AppEvent::ResourceBlocked {
                    tab_id,
                    domain,
                    blocked_count,
                });
            }

            Ok(())
        }));

        let mut token = 0_i64;
        let _ = core_webview.add_WebResourceRequested(&handler, &mut token);
    }
}

// --- Gancho de interceptación en Linux (WebKitGTK) ---

#[cfg(target_os = "linux")]
pub fn attach_resource_blocker(
    _webview: &WebView,
    _tab_id: TabId,
    _shields: AdblockShields,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

// --- Utilidades de dominio ---

pub fn extract_domain(url: &str) -> String {
    let trimmed = url.trim();
    let without_scheme = match trimmed.split_once("://") {
        Some((_, rest)) => rest,
        None => trimmed,
    };
    let authority = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host_only = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);
    let no_port = host_only.split(':').next().unwrap_or(host_only);
    normalize_domain(no_port)
}

pub fn normalize_domain(domain: &str) -> String {
    let lower = domain.trim().to_ascii_lowercase();
    lower.strip_prefix("www.").unwrap_or(&lower).to_string()
}

fn is_internal_or_local(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("app://")
        || lower.starts_with("http://app.localhost")
        || lower.starts_with("https://app.localhost")
        || lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
}
