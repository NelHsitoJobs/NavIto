// --- Motor Brave Shields con adblock-rust y caché binaria ---

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use adblock::engine::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::resources::{MimeType, PermissionMask, Resource, ResourceType};
use tao::event_loop::EventLoopProxy;
use wry::WebView;

use crate::ipc::{AppEvent, TabId};
use crate::storage::Storage;

// --- Constantes y listas predeterminadas ---

pub const SETTING_ADBLOCK_ENABLED: &str = "adblock_enabled";
const ENGINE_CACHE_FILE: &str = "engine.dat";

const FILTER_LISTS: [(&str, &str); 8] = [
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
        "ublock-quick-fixes.txt",
        "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/quick-fixes.txt",
    ),
    (
        "ublock-unbreak.txt",
        "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/unbreak.txt",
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

pub const YOUTUBE_ADBLOCK_JS: &str = r#"(() => {
  const host = (location.hostname || '').toLowerCase();
  if (host !== 'youtube.com' && !host.endsWith('.youtube.com')) {
    return;
  }
  if (window.__navitoYtShieldLoaded) {
    return;
  }
  window.__navitoYtShieldLoaded = true;

  const AD_KEYS = ['adPlacements', 'playerAds', 'adSlots', 'adBreakHeartbeatParams'];

  function pruneAds(obj) {
    if (!obj || typeof obj !== 'object') {
      return obj;
    }
    for (const key of AD_KEYS) {
      if (key in obj) {
        delete obj[key];
      }
    }
    if (obj.playerResponse && typeof obj.playerResponse === 'object') {
      pruneAds(obj.playerResponse);
    }
    return obj;
  }

  let currentPlayerResponse = pruneAds(window.ytInitialPlayerResponse);
  try {
    Object.defineProperty(window, 'ytInitialPlayerResponse', {
      configurable: true,
      enumerable: true,
      get() {
        return currentPlayerResponse;
      },
      set(value) {
        currentPlayerResponse = pruneAds(value);
      }
    });
  } catch (_) {}

  const origFetch = window.fetch;
  if (typeof origFetch === 'function') {
    window.fetch = async function (...args) {
      const req = args[0];
      const url = typeof req === 'string' ? req : (req && req.url ? req.url : '');
      const resp = await origFetch.apply(this, args);
      if (url.includes('/youtubei/v1/player') || url.includes('/youtubei/v1/next')) {
        try {
          const cloned = resp.clone();
          const data = await cloned.json();
          pruneAds(data);
          return new Response(JSON.stringify(data), {
            status: resp.status,
            statusText: resp.statusText,
            headers: resp.headers
          });
        } catch (_) {}
      }
      return resp;
    };
  }

  const origOpen = XMLHttpRequest.prototype.open;
  const origSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function (method, url, ...rest) {
    this.__navitoUrl = typeof url === 'string' ? url : '';
    return origOpen.call(this, method, url, ...rest);
  };
  XMLHttpRequest.prototype.send = function (...args) {
    const url = this.__navitoUrl || '';
    if (url.includes('/youtubei/v1/player') || url.includes('/youtubei/v1/next')) {
      this.addEventListener('readystatechange', function () {
        if (this.readyState === 4 && this.status >= 200 && this.status < 300) {
          try {
            if (!this.responseType || this.responseType === 'text') {
              const data = JSON.parse(this.responseText);
              pruneAds(data);
              const cleaned = JSON.stringify(data);
              Object.defineProperty(this, 'responseText', { configurable: true, value: cleaned });
              Object.defineProperty(this, 'response', { configurable: true, value: cleaned });
            } else if (this.responseType === 'json' && this.response) {
              pruneAds(this.response);
            }
          } catch (_) {}
        }
      });
    }
    return origSend.apply(this, args);
  };

  function injectYoutubeCss() {
    if (document.getElementById('navito-yt-cosmetic')) {
      return;
    }
    const style = document.createElement('style');
    style.id = 'navito-yt-cosmetic';
    style.textContent = [
      'ytd-ad-slot-renderer',
      'ytd-in-feed-ad-layout-renderer',
      'ytd-promoted-sparkles-web-renderer',
      'ytd-action-companion-ad-renderer',
      'ytd-banner-promo-renderer',
      'ytd-statement-banner-renderer',
      'ytd-display-ad-renderer',
      'ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"]',
      '#player-ads',
      '#masthead-ad',
      '.ytp-ad-overlay-container',
      '.ytd-merch-shelf-renderer'
    ].join(', ') + ' { display: none !important; }';
    (document.head || document.documentElement).appendChild(style);
  }

  function clickSkipAdButton() {
    const skipBtn = document.querySelector(
      '.ytp-skip-ad-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button'
    );
    if (skipBtn && typeof skipBtn.click === 'function') {
      skipBtn.click();
    }
  }

  function handlePlaybackAndEnforcement() {
    injectYoutubeCss();
    const player = document.getElementById('movie_player');
    const video = document.querySelector('#movie_player video') || document.querySelector('video');
    if (player && player.classList.contains('ad-showing')) {
      if (video) {
        video.muted = true;
        if (Number.isFinite(video.duration) && video.duration > 0) {
          video.currentTime = video.duration;
        }
      }
      clickSkipAdButton();
    } else {
      clickSkipAdButton();
    }

    const enforcement = document.querySelectorAll('ytd-enforcement-message-view-model');
    if (enforcement.length > 0) {
      enforcement.forEach((el) => el.remove());
      if (video && video.paused) {
        video.play().catch(() => {});
      }
    }

    const dialogs = document.querySelectorAll('tp-yt-paper-dialog');
    for (const dlg of dialogs) {
      const text = (dlg.innerText || '').toLowerCase();
      if (text.includes('ad blocker') || text.includes('adblocker') || text.includes('bloqueador de anuncios')) {
        dlg.remove();
        if (video && video.paused) {
          video.play().catch(() => {});
        }
      }
    }
  }

  injectYoutubeCss();
  const observer = new MutationObserver(() => handlePlaybackAndEnforcement());
  const startObserve = () => {
    if (document.documentElement) {
      observer.observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] });
    }
    handlePlaybackAndEnforcement();
  };
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', startObserve, { once: true });
  } else {
    startObserve();
  }
})();"#;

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
    "youtube.com##ytd-ad-slot-renderer",
    "youtube.com##ytd-in-feed-ad-layout-renderer",
    "youtube.com##ytd-promoted-sparkles-web-renderer",
    "youtube.com##ytd-banner-promo-renderer",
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
    yt_script_tokens: Arc<Mutex<HashMap<TabId, String>>>,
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
            yt_script_tokens: Arc::new(Mutex::new(HashMap::new())),
            block_local_scan: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn set_block_local_scan(&self, enabled: bool) {
        self.block_local_scan.store(enabled, Ordering::Relaxed);
    }

    pub fn should_block_local_scan(&self, uri: &str, source_url: &str) -> bool {
        if is_loopback_http_url(uri) {
            return false;
        }
        let enabled = self.block_local_scan.load(Ordering::Relaxed);
        crate::security::should_block_local_scan(uri, source_url, enabled)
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
        if let Err(err) = storage.set_setting(
            SETTING_ADBLOCK_ENABLED,
            if enabled { "true" } else { "false" },
        ) {
            eprintln!("[NavIto] Failed to persist adblock global state: {err}");
        }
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
        if let Err(err) = storage.set_adblock_whitelisted(&key, !site_enabled) {
            eprintln!("[NavIto] Failed to persist adblock whitelist for '{key}': {err}");
        }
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
        if let Ok(mut tokens) = self.yt_script_tokens.lock() {
            tokens.remove(&tab_id);
        }
    }

    pub fn should_inject_youtube_adblock(&self, url: &str) -> bool {
        let domain = extract_domain(url);
        if !is_youtube_domain(&domain) {
            return false;
        }
        self.is_global_enabled() && self.is_site_enabled(&domain)
    }

    pub fn is_youtube_shield_active(&self) -> bool {
        self.is_global_enabled() && self.is_site_enabled("youtube.com")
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
        let target_domain = extract_domain(url);
        let source_domain = extract_domain(source_url);
        if is_netflix_drm_domain(&target_domain) || is_netflix_drm_domain(&source_domain) {
            return false;
        }
        if is_youtube_player_control_url(url) {
            return false;
        }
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
        if is_netflix_drm_domain(&domain) {
            return None;
        }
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
                    "ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-promoted-sparkles-web-renderer, #masthead-ad { display: none !important; }".to_string(),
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

// --- Compilación, recursos y caché binaria ---

fn simple_resource(name: &str, kind: MimeType, content_b64: &str) -> Resource {
    Resource {
        name: name.to_string(),
        aliases: Vec::new(),
        kind: ResourceType::Mime(kind),
        content: content_b64.to_string(),
        dependencies: Vec::new(),
        permission: PermissionMask::default(),
    }
}

fn default_resources() -> Vec<Resource> {
    vec![
        simple_resource("noopjs", MimeType::ApplicationJavascript, ""),
        simple_resource("noopcss", MimeType::TextCss, ""),
        simple_resource("nooptxt", MimeType::TextPlain, ""),
        simple_resource("noopjson", MimeType::ApplicationJson, "e30="),
        simple_resource(
            "1x1.gif",
            MimeType::ImageGif,
            "R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==",
        ),
        simple_resource(
            "2x2.png",
            MimeType::ImagePng,
            "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAADElEQVQI12NgYGBgAAAABQABXvMqOgAAAABJRU5ErkJggg==",
        ),
        simple_resource(
            "set-constant.js",
            MimeType::ApplicationJavascript,
            "KCgpID0+IHt9KSgpOw==",
        ),
        simple_resource(
            "abort-on-property-read.js",
            MimeType::ApplicationJavascript,
            "KCgpID0+IHt9KSgpOw==",
        ),
        simple_resource(
            "json-prune.js",
            MimeType::ApplicationJavascript,
            "KCgpID0+IHt9KSgpOw==",
        ),
    ]
}

fn load_cached_or_compile_engine() -> Engine {
    if let Some(cache_path) = engine_cache_path()
        && let Ok(bytes) = fs::read(&cache_path)
    {
        let mut engine = Engine::default();
        if engine.deserialize(&bytes).is_ok() {
            engine.use_resources(default_resources());
            return engine;
        }
    }

    let (mut engine, _) = compile_from_disk_and_baseline();
    engine.use_resources(default_resources());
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

    let mut engine = Engine::new_with_filter_set(filter_set);
    engine.use_resources(default_resources());
    (engine, rules_count)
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

            if is_loopback_http_url(&uri) {
                return Ok(());
            }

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

// --- Sincronización de script temprano de YouTube (WebView2) ---

#[cfg(target_os = "windows")]
pub fn sync_youtube_script(webview: &WebView, tab_id: TabId, shields: &AdblockShields) {
    use webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;

    let want_enabled = shields.is_youtube_shield_active();
    let existing = shields
        .yt_script_tokens
        .lock()
        .ok()
        .and_then(|map| map.get(&tab_id).cloned());

    let core_webview = webview.webview();
    if !want_enabled {
        if let Some(token) = existing {
            let wide = HSTRING::from(token);
            unsafe {
                let _ = core_webview.RemoveScriptToExecuteOnDocumentCreated(&wide);
            }
            if let Ok(mut map) = shields.yt_script_tokens.lock() {
                map.remove(&tab_id);
            }
        }
        return;
    }

    if existing.is_some() {
        return;
    }

    let script = HSTRING::from(YOUTUBE_ADBLOCK_JS);
    let tokens_ref = Arc::clone(&shields.yt_script_tokens);
    let handler =
        AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |hr, id| {
            if hr.is_ok()
                && !id.is_empty()
                && let Ok(mut map) = tokens_ref.lock()
            {
                map.insert(tab_id, id);
            }
            Ok(())
        }));
    unsafe {
        let _ = core_webview.AddScriptToExecuteOnDocumentCreated(&script, &handler);
    }
}

#[cfg(target_os = "linux")]
pub fn sync_youtube_script(_webview: &WebView, _tab_id: TabId, _shields: &AdblockShields) {}

// --- Utilidades de dominio ---

pub fn is_youtube_domain(domain: &str) -> bool {
    let norm = normalize_domain(domain);
    norm == "youtube.com" || norm.ends_with(".youtube.com")
}

pub fn is_youtube_player_control_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let domain = extract_domain(&lower);
    if domain == "youtube.com" || domain.ends_with(".youtube.com") {
        if lower.contains("/api/stats/ads")
            || lower.contains("/pagead/")
            || lower.contains("/ptracking")
        {
            return false;
        }
        return lower.contains("/s/player/")
            || lower.contains("/yts/jsbin/player")
            || lower.contains("/youtubei/v1/player")
            || lower.contains("/youtubei/v1/next");
    }
    if domain == "ytimg.com" || domain.ends_with(".ytimg.com") {
        return lower.contains("/s/player/")
            || lower.contains("/yts/jsbin/player")
            || lower.contains("/www-player");
    }
    false
}

pub fn is_netflix_drm_domain(domain: &str) -> bool {
    let norm = normalize_domain(domain);
    matches_domain_suffix(&norm, "netflix.com")
        || matches_domain_suffix(&norm, "nflxvideo.net")
        || matches_domain_suffix(&norm, "nflximg.net")
        || matches_domain_suffix(&norm, "nflxext.com")
        || matches_domain_suffix(&norm, "nflxso.net")
}

pub fn is_drm_streaming_url(url: &str) -> bool {
    let domain = extract_domain(url);
    is_netflix_drm_domain(&domain)
        || matches_domain_suffix(&domain, "primevideo.com")
        || matches_domain_suffix(&domain, "disneyplus.com")
        || matches_domain_suffix(&domain, "max.com")
}

fn matches_domain_suffix(domain: &str, suffix: &str) -> bool {
    domain == suffix
        || (domain.len() > suffix.len()
            && domain.ends_with(suffix)
            && domain.as_bytes()[domain.len() - suffix.len() - 1] == b'.')
}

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
    let lower = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    lower.strip_prefix("www.").unwrap_or(&lower).to_string()
}

fn is_loopback_http_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://127.0.0.1:") || lower.starts_with("http://localhost:")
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

// --- Pruebas unitarias de adblock ---

#[cfg(test)]
mod tests {
    use super::*;

    fn test_shields() -> (Storage, AdblockShields) {
        let storage = Storage::open_in_memory().unwrap();
        let mut filter_set = FilterSet::new(true);
        filter_set.add_filter_list(DEFAULT_FILTER_RULES.join("\n"), ParseOptions::default());
        let mut engine = Engine::new_with_filter_set(filter_set);
        engine.use_resources(default_resources());
        let shields = AdblockShields {
            state: Arc::new(RwLock::new(AdblockState {
                engine,
                global_enabled: true,
                whitelisted_domains: HashSet::new(),
            })),
            blocked_counts: Arc::new(Mutex::new(HashMap::new())),
            yt_script_tokens: Arc::new(Mutex::new(HashMap::new())),
            block_local_scan: Arc::new(AtomicBool::new(true)),
        };
        (storage, shields)
    }

    #[test]
    fn toggles_site_whitelist_and_restores() {
        let (storage, shields) = test_shields();
        assert!(shields.is_site_enabled("www.youtube.com"));
        assert!(!shields.toggle_site(&storage, "www.youtube.com"));
        assert!(!shields.is_site_enabled("youtube.com"));
        assert!(shields.toggle_site(&storage, "youtube.com"));
        assert!(shields.is_site_enabled("youtube.com"));
    }

    #[test]
    fn excludes_youtube_script_when_whitelisted_or_disabled() {
        let (storage, shields) = test_shields();
        assert!(shields.should_inject_youtube_adblock("https://www.youtube.com/watch?v=abc"));
        assert!(shields.should_inject_youtube_adblock("https://m.youtube.com"));
        assert!(shields.should_inject_youtube_adblock("https://music.youtube.com"));
        assert!(!shields.should_inject_youtube_adblock("https://github.com"));

        shields.toggle_site(&storage, "youtube.com");
        assert!(!shields.should_inject_youtube_adblock("https://www.youtube.com/watch?v=abc"));
        assert!(!shields.is_youtube_shield_active());

        shields.toggle_site(&storage, "youtube.com");
        shields.set_global(&storage, false);
        assert!(!shields.should_inject_youtube_adblock("https://www.youtube.com/watch?v=abc"));
    }

    #[test]
    fn blocks_common_ad_urls_and_youtube_ads() {
        let (storage, shields) = test_shields();
        assert!(shields.should_block(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://example.com",
            "script",
            "GET"
        ));
        assert!(shields.should_block(
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
            "https://example.com",
            "script",
            "GET"
        ));
        assert!(shields.should_block(
            "https://www.youtube.com/api/stats/ads?adformat=15_2_1",
            "https://www.youtube.com/watch?v=123",
            "xmlhttprequest",
            "GET"
        ));

        shields.toggle_site(&storage, "youtube.com");
        assert!(!shields.should_block(
            "https://www.youtube.com/api/stats/ads?adformat=15_2_1",
            "https://www.youtube.com/watch?v=123",
            "xmlhttprequest",
            "GET"
        ));
    }

    #[test]
    fn preserves_netflix_drm_domains_and_skips_youtube_script() {
        let (_storage, shields) = test_shields();
        for url in [
            "https://www.netflix.com/watch/80057281",
            "https://ipv4-c001-mia001-ix.1.oca.nflxvideo.net/range/0-1000",
            "https://occ-0-100-100.1.nflxso.net/dnm/api/v6/image.jpg",
            "https://assets.nflxext.com/ffe/siteui/player.js",
            "https://cdn0.nflximg.net/images/poster.jpg",
        ] {
            assert!(!shields.should_block(
                url,
                "https://www.netflix.com/watch/80057281",
                "media",
                "GET"
            ));
            assert!(!shields.should_inject_youtube_adblock(url));
        }
        assert!(
            shields
                .build_cosmetic_script("https://www.netflix.com/browse")
                .is_none()
        );
        assert!(is_drm_streaming_url("https://www.netflix.com/browse"));
        assert!(is_drm_streaming_url("https://www.primevideo.com"));
        assert!(is_drm_streaming_url("https://www.disneyplus.com"));
        assert!(is_drm_streaming_url("https://play.max.com"));
        assert!(!is_drm_streaming_url("https://example.com"));
    }

    #[test]
    fn normalizes_domains_and_protects_youtube_player_controls() {
        assert_eq!(normalize_domain("  WWW.YouTube.COM. "), "youtube.com");
        assert_eq!(normalize_domain("m.youtube.com"), "m.youtube.com");
        assert!(is_youtube_domain("studio.youtube.com"));

        let (_storage, shields) = test_shields();
        assert!(!shields.should_block(
            "https://www.youtube.com/s/player/abc123/player_ias.vflset/en_US/base.js",
            "https://www.youtube.com/watch?v=123",
            "script",
            "GET"
        ));
        assert!(!shields.should_block(
            "https://s.ytimg.com/yts/jsbin/player_ias-vfl123/base.js",
            "https://www.youtube.com/watch?v=123",
            "script",
            "GET"
        ));
        assert!(!shields.should_block(
            "https://www.youtube.com/youtubei/v1/player?key=abc",
            "https://www.youtube.com/watch?v=123",
            "fetch",
            "POST"
        ));
        assert!(shields.should_block(
            "https://www.youtube.com/api/stats/ads?adformat=15_2_1",
            "https://www.youtube.com/watch?v=123",
            "xmlhttprequest",
            "GET"
        ));
    }

    #[test]
    fn loopback_oauth_callback_and_dev_servers_are_not_blocked() {
        let (_storage, shields) = test_shields();
        assert!(!shields.should_block_local_scan(
            "http://127.0.0.1:61069/callback?state=abc&code=123",
            "https://accounts.google.com/o/oauth2/v2/auth",
        ));
        assert!(!shields.should_block_local_scan(
            "http://localhost:3000/api/health",
            "https://example.com/",
        ));
        assert!(is_loopback_http_url(
            "http://127.0.0.1:61069/callback?state=abc&code=123"
        ));
        assert!(is_loopback_http_url("HTTP://LOCALHOST:5173/"));
    }
}
