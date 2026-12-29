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
pub const SETTING_ADBLOCK_MODE: &str = "adblock_mode";
pub const SETTING_ADBLOCK_UPDATED_AT: &str = "adblock_lists_updated_at";
pub const ADBLOCK_AUTO_REFRESH_SECS: i64 = 7 * 24 * 60 * 60;
const ENGINE_CACHE_FILE: &str = "engine.dat";
const MAX_DOMAIN_COSMETIC_SELECTORS: usize = 250;
const YOUTUBE_COMPANION_COSMETIC_RULE: &str = "#player-ads, ytd-companion-slot-renderer, ytd-action-companion-ad-renderer, ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-promoted-sparkles-web-renderer, ytd-engagement-panel-section-list-renderer[target-id=\"engagement-panel-ads\"], .ytp-ad-overlay-container, .ytp-ad-image-overlay, #masthead-ad { display: none !important; }";

const TRANSPARENT_1X1_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3B,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdblockMode {
    #[default]
    Standard,
    Aggressive,
}

impl AdblockMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Aggressive => "aggressive",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "aggressive" => Self::Aggressive,
            _ => Self::Standard,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockDecision {
    Allow,
    Block,
    Redirect { mime: &'static str, body: Vec<u8> },
}

pub fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn last_updated_at(storage: &Storage) -> i64 {
    storage
        .get_setting(SETTING_ADBLOCK_UPDATED_AT)
        .ok()
        .flatten()
        .and_then(|val| val.trim().parse::<i64>().ok())
        .filter(|&ts| ts > 0)
        .unwrap_or(0)
}

pub fn needs_list_refresh(storage: &Storage, now_secs: i64) -> bool {
    let updated_at = last_updated_at(storage);
    if updated_at <= 0 {
        return true;
    }
    now_secs.saturating_sub(updated_at) >= ADBLOCK_AUTO_REFRESH_SECS
}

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
  if (window !== window.top) return;
  const host = (location.hostname || '').toLowerCase();
  if (host !== 'youtube.com' && !host.endsWith('.youtube.com')) {
    return;
  }
  if (window.__navitoYtShieldLoaded) {
    return;
  }
  window.__navitoYtShieldLoaded = true;

  const AD_KEYS = ['adPlacements', 'playerAds', 'adSlots', 'adBreakParams', 'adBreakHeartbeatParams'];

  function pruneAds(obj, seen, depth) {
    if (!obj || typeof obj !== 'object' || (depth || 0) > 8) {
      return obj;
    }
    const visited = seen || new WeakSet();
    if (visited.has(obj)) {
      return obj;
    }
    visited.add(obj);
    if (Array.isArray(obj)) {
      for (let i = 0; i < obj.length; i += 1) {
        pruneAds(obj[i], visited, (depth || 0) + 1);
      }
      return obj;
    }
    for (const key of AD_KEYS) {
      if (key in obj) {
        delete obj[key];
      }
    }
    const nextDepth = (depth || 0) + 1;
    if (obj.playerResponse && typeof obj.playerResponse === 'object') {
      pruneAds(obj.playerResponse, visited, nextDepth);
    }
    if (obj.responseContext && typeof obj.responseContext === 'object') {
      pruneAds(obj.responseContext, visited, nextDepth);
    }
    return obj;
  }

  function hasAdKeys(raw) {
    return typeof raw === 'string' && (
      raw.includes('"adPlacements"') ||
      raw.includes('"playerAds"') ||
      raw.includes('"adSlots"') ||
      raw.includes('"adBreakHeartbeatParams"') ||
      raw.includes('"adBreakParams"')
    );
  }

  function objHasAdKeys(data) {
    return Boolean(
      data && typeof data === 'object' && (
        'adPlacements' in data ||
        'playerAds' in data ||
        'adSlots' in data ||
        'adBreakHeartbeatParams' in data ||
        'adBreakParams' in data ||
        (data.playerResponse && typeof data.playerResponse === 'object')
      )
    );
  }

  const origJsonParse = JSON.parse;
  JSON.parse = function (text, reviver) {
    const result = origJsonParse.call(this, text, reviver);
    try {
      if (objHasAdKeys(result)) {
        pruneAds(result);
      }
    } catch (_) {}
    return result;
  };

  if (typeof Response === 'function' && Response.prototype) {
    if (typeof Response.prototype.json === 'function') {
      const origRespJson = Response.prototype.json;
      Response.prototype.json = async function () {
        const data = await origRespJson.call(this);
        try {
          if (objHasAdKeys(data)) {
            pruneAds(data);
          }
        } catch (_) {}
        return data;
      };
    }
    if (typeof Response.prototype.text === 'function') {
      const origRespText = Response.prototype.text;
      Response.prototype.text = async function () {
        const text = await origRespText.call(this);
        try {
          const rurl = this.url || '';
          if ((rurl.includes('/youtubei/v1/player') || rurl.includes('/youtubei/v1/next')) && hasAdKeys(text)) {
            const data = origJsonParse.call(JSON, text);
            pruneAds(data);
            return JSON.stringify(data);
          }
        } catch (_) {}
        return text;
      };
    }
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
    this.__navitoUrl = typeof url === 'string'
      ? url
      : (url && typeof url.toString === 'function' ? url.toString() : '');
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
      '#player-ads',
      'ytd-companion-slot-renderer',
      'ytd-action-companion-ad-renderer',
      'ytd-ad-slot-renderer',
      'ytd-in-feed-ad-layout-renderer',
      'ytd-promoted-sparkles-web-renderer',
      'ytd-banner-promo-renderer',
      'ytd-statement-banner-renderer',
      'ytd-display-ad-renderer',
      'ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"]',
      '#masthead-ad',
      '.ytp-ad-overlay-container',
      '.ytp-ad-image-overlay',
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

  let wasAdShowing = false;
  let prevMuted = false;

  function handlePlaybackAndEnforcement() {
    injectYoutubeCss();
    const path = location.pathname || '';
    const onVideoPage = path.startsWith('/watch') || path.startsWith('/shorts');
    const adPlayer = onVideoPage
      ? document.querySelector('#movie_player.ad-showing, #movie_player.ad-interrupting')
      : null;
    const video = document.querySelector('#movie_player video') || document.querySelector('video');
    const adShowing = Boolean(adPlayer);
    if (adShowing) {
      if (video) {
        if (!wasAdShowing) {
          prevMuted = Boolean(video.muted);
        }
        video.muted = true;
        try {
          video.playbackRate = 16;
        } catch (_) {}
        if (Number.isFinite(video.duration) && video.duration > 0) {
          video.currentTime = video.duration;
        }
      }
      wasAdShowing = true;
      clickSkipAdButton();
    } else {
      if (wasAdShowing && video) {
        try {
          video.playbackRate = 1;
        } catch (_) {}
        video.muted = prevMuted;
      }
      wasAdShowing = false;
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

  let playerObserver = null;
  let observedPlayer = null;
  function attachPlayerObserver() {
    const player = document.getElementById('movie_player');
    if (!player || player === observedPlayer || typeof MutationObserver !== 'function') {
      return;
    }
    if (playerObserver) {
      playerObserver.disconnect();
    }
    observedPlayer = player;
    playerObserver = new MutationObserver(() => {
      handlePlaybackAndEnforcement();
    });
    playerObserver.observe(player, { attributes: true, attributeFilter: ['class'] });
  }

  injectYoutubeCss();
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => {
      handlePlaybackAndEnforcement();
      attachPlayerObserver();
    }, { once: true });
  } else {
    handlePlaybackAndEnforcement();
    attachPlayerObserver();
  }
  window.addEventListener('yt-navigate-finish', () => {
    injectYoutubeCss();
    attachPlayerObserver();
    handlePlaybackAndEnforcement();
  });
  if (!window.__navitoYtFallbackTimer) {
    window.__navitoYtFallbackTimer = window.setInterval(() => {
      const path = location.pathname || '';
      if (!path.startsWith('/watch') && !path.startsWith('/shorts')) {
        return;
      }
      attachPlayerObserver();
      handlePlaybackAndEnforcement();
    }, 250);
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
    "youtube.com##ytd-companion-slot-renderer",
    "youtube.com##ytd-action-companion-ad-renderer",
    "youtube.com##ytd-in-feed-ad-layout-renderer",
    "youtube.com##ytd-promoted-sparkles-web-renderer",
    "youtube.com##ytd-banner-promo-renderer",
    "youtube.com##ytd-engagement-panel-section-list-renderer[target-id=\"engagement-panel-ads\"]",
    "youtube.com###player-ads",
    "youtube.com###masthead-ad",
    "youtube.com##.ytp-ad-overlay-container",
    "youtube.com##.ytp-ad-image-overlay",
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
    pub mode: AdblockMode,
    pub rules_count: usize,
    pub whitelisted_domains: HashSet<String>,
}

#[derive(Debug, Clone, Copy, Default)]
struct ResourceFilterState {
    filter_active: bool,
    #[allow(dead_code)]
    token: i64,
}

#[derive(Clone)]
pub struct AdblockShields {
    state: Arc<RwLock<AdblockState>>,
    blocked_counts: Arc<Mutex<HashMap<TabId, u64>>>,
    yt_script_tokens: Arc<Mutex<HashMap<TabId, String>>>,
    resource_filters: Arc<Mutex<HashMap<TabId, ResourceFilterState>>>,
    global_enabled_fast: Arc<AtomicBool>,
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

        let mode = storage
            .get_setting(SETTING_ADBLOCK_MODE)
            .ok()
            .flatten()
            .map(|val| AdblockMode::parse(&val))
            .unwrap_or(AdblockMode::Standard);

        let whitelisted_domains = storage.load_adblock_whitelist().unwrap_or_default();
        let (engine, rules_count) = load_cached_or_compile_engine();

        Self {
            state: Arc::new(RwLock::new(AdblockState {
                engine,
                global_enabled,
                mode,
                rules_count,
                whitelisted_domains,
            })),
            blocked_counts: Arc::new(Mutex::new(HashMap::new())),
            yt_script_tokens: Arc::new(Mutex::new(HashMap::new())),
            resource_filters: Arc::new(Mutex::new(HashMap::new())),
            global_enabled_fast: Arc::new(AtomicBool::new(global_enabled)),
            block_local_scan: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn set_block_local_scan(&self, enabled: bool) {
        self.block_local_scan.store(enabled, Ordering::Relaxed);
    }

    pub fn should_block_local_scan(&self, uri: &str, source_url: &str) -> bool {
        if is_loopback_http_url(uri) || is_internal_or_local(uri) {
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

    pub fn mode(&self) -> AdblockMode {
        self.state
            .read()
            .map(|guard| guard.mode)
            .unwrap_or(AdblockMode::Standard)
    }

    pub fn set_mode(&self, storage: &Storage, mode: AdblockMode) -> AdblockMode {
        if let Ok(mut guard) = self.state.write() {
            guard.mode = mode;
        }
        if let Err(err) = storage.set_setting(SETTING_ADBLOCK_MODE, mode.as_str()) {
            eprintln!("[NavIto] Failed to persist adblock mode: {err}");
        }
        mode
    }

    pub fn rules_count(&self) -> usize {
        self.state
            .read()
            .map(|guard| guard.rules_count)
            .unwrap_or(DEFAULT_FILTER_RULES.len())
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
        self.global_enabled_fast.store(enabled, Ordering::Relaxed);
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
        if let Ok(mut filters) = self.resource_filters.lock() {
            filters.remove(&tab_id);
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

    pub fn check_request(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
        method: &str,
    ) -> BlockDecision {
        if !self.global_enabled_fast.load(Ordering::Relaxed) {
            return BlockDecision::Allow;
        }
        if is_loopback_http_url(url)
            || is_internal_or_local(url)
            || is_media_or_drm_bypass_url(url)
            || is_drm_streaming_url(source_url)
        {
            return BlockDecision::Allow;
        }
        if is_youtube_player_control_url(url) {
            return BlockDecision::Allow;
        }
        let target_domain = extract_domain(url);
        let source_domain = extract_domain(source_url);
        let Ok(guard) = self.state.read() else {
            return BlockDecision::Allow;
        };
        if !guard.global_enabled {
            return BlockDecision::Allow;
        }
        if !source_domain.is_empty() && guard.whitelisted_domains.contains(&source_domain) {
            return BlockDecision::Allow;
        }
        let Ok(request) = Request::new(url, source_url, request_type, method) else {
            return BlockDecision::Allow;
        };
        let blocker = guard.engine.check_network_request(&request);
        if !blocker.should_block() {
            return BlockDecision::Allow;
        }
        if guard.mode == AdblockMode::Standard
            && same_site_domain(&target_domain, &source_domain)
            && !is_known_first_party_ad_url(url)
        {
            return BlockDecision::Allow;
        }
        if let Some(redirect_url) = blocker.redirect.as_deref()
            && let Some((mime, body)) = decode_data_redirect(redirect_url, request_type)
        {
            return BlockDecision::Redirect { mime, body };
        }
        if let Some((mime, body)) = neutral_redirect_for_type(request_type) {
            return BlockDecision::Redirect { mime, body };
        }
        BlockDecision::Block
    }

    pub fn should_block(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
        method: &str,
    ) -> bool {
        self.check_request(url, source_url, request_type, method) != BlockDecision::Allow
    }

    // --- Filtros cosméticos y scriptlets ---

    pub fn build_cosmetic_script(&self, url: &str) -> Option<String> {
        if is_loopback_http_url(url) || is_internal_or_local(url) || is_drm_streaming_url(url) {
            return None;
        }
        if !self.global_enabled_fast.load(Ordering::Relaxed) {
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
            let mut specific_selectors: Vec<String> =
                resources.hide_selectors.into_iter().collect();
            specific_selectors.sort();
            specific_selectors.truncate(MAX_DOMAIN_COSMETIC_SELECTORS);
            let mut rules: Vec<String> = specific_selectors
                .into_iter()
                .map(|sel| format!("{sel} {{ display: none !important; }}"))
                .collect();
            if is_youtube_domain(&domain) {
                rules.push(YOUTUBE_COMPANION_COSMETIC_RULE.to_string());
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
                "(() => {{ if (window !== window.top) return; let el = document.getElementById('navito-adblock-cosmetic'); if (!el) {{ el = document.createElement('style'); el.id = 'navito-adblock-cosmetic'; (document.head || document.documentElement).appendChild(el); }} el.textContent = {css_json}; }})();"
            ));
        }
        if !injected_script.is_empty() {
            script.push_str(&format!(
                "\n(() => {{ if (window !== window.top) return; try {{ {injected_script}\n }} catch (_) {{}} }})();"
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
                        guard.rules_count = rules_count;
                    }
                    if let Err(err) = proxy.send_event(AppEvent::AdblockListsUpdated {
                        ok: true,
                        rules_count,
                        error: None,
                    }) {
                        eprintln!("[NavIto] Failed to deliver AdblockListsUpdated event: {err}");
                    }
                }
                Err(err) => {
                    if let Err(send_err) = proxy.send_event(AppEvent::AdblockListsUpdated {
                        ok: false,
                        rules_count: 0,
                        error: Some(err),
                    }) {
                        eprintln!(
                            "[NavIto] Failed to deliver AdblockListsUpdated error event: {send_err}"
                        );
                    }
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
        simple_resource("noopjs", MimeType::ApplicationJavascript, "Lyogbm9vcCAqLw=="),
        simple_resource("noopcss", MimeType::TextCss, ""),
        simple_resource("nooptxt", MimeType::TextPlain, ""),
        simple_resource("noopjson", MimeType::ApplicationJson, "e30="),
        simple_resource(
            "1x1.gif",
            MimeType::ImageGif,
            "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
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

fn count_disk_rules() -> usize {
    let mut rules_count = DEFAULT_FILTER_RULES.len();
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
            }
        }
    }
    rules_count
}

fn load_cached_or_compile_engine() -> (Engine, usize) {
    if let Some(cache_path) = engine_cache_path()
        && let Ok(bytes) = fs::read(&cache_path)
    {
        let mut engine = Engine::default();
        if engine.deserialize(&bytes).is_ok() {
            engine.use_resources(default_resources());
            return (engine, count_disk_rules());
        }
    }

    let (mut engine, rules_count) = compile_from_disk_and_baseline();
    engine.use_resources(default_resources());
    save_engine_cache(&engine);
    (engine, rules_count)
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
    let dir = adblock_dir().ok_or_else(|| "Failed to resolve ~/.navito/adblock".to_string())?;
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;

    let mut downloaded_any = false;
    for (filename, url) in FILTER_LISTS {
        let fetched = ureq::get(url).call().and_then(|mut resp| {
            resp.body_mut()
                .with_config()
                .limit(32 * 1024 * 1024)
                .read_to_string()
        });
        match fetched {
            Ok(text) => {
                if let Err(err) = fs::write(dir.join(filename), text) {
                    eprintln!("[NavIto] Failed to write filter list '{filename}': {err}");
                } else {
                    downloaded_any = true;
                }
            }
            Err(err) => {
                eprintln!("[NavIto] Failed to download filter list '{filename}': {err}");
            }
        }
    }

    if !downloaded_any {
        return Err("Failed to download any filter lists".to_string());
    }

    let (engine, rules_count) = compile_from_disk_and_baseline();
    save_engine_cache(&engine);
    Ok((engine, rules_count))
}

fn save_engine_cache(engine: &Engine) {
    let Some(dir) = adblock_dir() else {
        return;
    };
    if let Err(err) = fs::create_dir_all(&dir) {
        eprintln!("[NavIto] Failed to create adblock cache directory: {err}");
        return;
    }
    let cache_path = dir.join(ENGINE_CACHE_FILE);
    let serialized = engine.serialize();
    if let Err(err) = fs::write(cache_path, serialized) {
        eprintln!("[NavIto] Failed to write adblock engine cache: {err}");
    }
}

fn neutral_redirect_for_type(req_type: &str) -> Option<(&'static str, Vec<u8>)> {
    match req_type.trim().to_ascii_lowercase().as_str() {
        "script" => Some(("application/javascript; charset=utf-8", b"/* noop */".to_vec())),
        "xmlhttprequest" | "fetch" => Some(("application/json; charset=utf-8", b"{}".to_vec())),
        "image" => Some(("image/gif", TRANSPARENT_1X1_GIF.to_vec())),
        "stylesheet" => Some(("text/css; charset=utf-8", Vec::new())),
        _ => None,
    }
}

fn static_mime_for_redirect(raw_mime: &str, req_type: &str) -> &'static str {
    let base = raw_mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match base.as_str() {
        "application/javascript" | "text/javascript" => "application/javascript; charset=utf-8",
        "application/json" => "application/json; charset=utf-8",
        "image/gif" => "image/gif",
        "image/png" => "image/png",
        "image/svg+xml" => "image/svg+xml",
        "text/css" => "text/css; charset=utf-8",
        "text/plain" => "text/plain; charset=utf-8",
        "text/html" => "text/html; charset=utf-8",
        _ => neutral_redirect_for_type(req_type)
            .map(|(m, _)| m)
            .unwrap_or("text/plain; charset=utf-8"),
    }
}

fn decode_data_redirect(redirect_url: &str, req_type: &str) -> Option<(&'static str, Vec<u8>)> {
    let rest = redirect_url.trim().strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = static_mime_for_redirect(meta, req_type);
    let is_base64 = meta
        .split(';')
        .any(|part| part.trim().eq_ignore_ascii_case("base64"));
    let body = if is_base64 {
        decode_base64(payload)?
    } else {
        payload.as_bytes().to_vec()
    };
    if body.is_empty()
        && let Some((fallback_mime, fallback_body)) = neutral_redirect_for_type(req_type)
    {
        return Some((fallback_mime, fallback_body));
    }
    Some((mime, body))
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk.len() > 2 && chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk.len() > 3 && chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

// --- Interceptación de subrecursos en WebView2 (Windows) ---

#[cfg(target_os = "windows")]
fn create_memory_stream(body: &[u8]) -> Option<windows::Win32::System::Com::IStream> {
    use std::ffi::c_void;
    use std::ptr;
    use windows::Win32::System::Com::IStream;
    use windows_core::Interface;

    const GMEM_MOVEABLE: u32 = 0x0002;
    const GMEM_ZEROINIT: u32 = 0x0040;

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CreateStreamOnHGlobal(
            hglobal: isize,
            f_delete_on_release: i32,
            ppstm: *mut *mut c_void,
        ) -> i32;
    }

    unsafe extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> isize;
        fn GlobalLock(h_mem: isize) -> *mut u8;
        fn GlobalUnlock(h_mem: isize) -> i32;
        fn GlobalFree(h_mem: isize) -> isize;
    }

    if body.is_empty() {
        return None;
    }

    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, body.len()) };
    if hmem == 0 {
        return None;
    }
    let ptr = unsafe { GlobalLock(hmem) };
    if ptr.is_null() {
        unsafe {
            let _ = GlobalFree(hmem);
        }
        return None;
    }
    unsafe {
        ptr::copy_nonoverlapping(body.as_ptr(), ptr, body.len());
        let _ = GlobalUnlock(hmem);
    }

    let mut raw_stream: *mut c_void = ptr::null_mut();
    let hr = unsafe { CreateStreamOnHGlobal(hmem, 1, &mut raw_stream) };
    if hr < 0 || raw_stream.is_null() {
        unsafe {
            let _ = GlobalFree(hmem);
        }
        return None;
    }
    let stream = unsafe { IStream::from_raw(raw_stream) };
    if let Err(err) = unsafe { stream.SetSize(body.len() as u64) } {
        eprintln!("[NavIto] Failed to set redirect IStream size: {err}");
        return None;
    }
    Some(stream)
}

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
    let want_filter = shields.global_enabled_fast.load(Ordering::Relaxed)
        || shields.block_local_scan.load(Ordering::Relaxed);
    let mut filter_active = false;

    let resource_filters_ref = Arc::clone(&shields.resource_filters);
    unsafe {
        if want_filter
            && core_webview
                .AddWebResourceRequestedFilter(&all_filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)
                .is_ok()
        {
            filter_active = true;
        }

        let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let global_on = shields.global_enabled_fast.load(Ordering::Relaxed);
            let local_scan_on = shields.block_local_scan.load(Ordering::Relaxed);
            if !global_on && !local_scan_on {
                return Ok(());
            }
            let Some(args) = args else {
                return Ok(());
            };
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            let has_ctx = args.ResourceContext(&mut ctx).is_ok();
            if has_ctx && ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
                return Ok(());
            }

            let Ok(request) = args.Request() else {
                return Ok(());
            };

            let mut uri_ptr = PWSTR::null();
            if request.Uri(&mut uri_ptr).is_err() {
                return Ok(());
            }
            let uri = take_pwstr(uri_ptr);

            if is_loopback_http_url(&uri) {
                return Ok(());
            }

            let is_media = has_ctx && ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA;
            let media_fast_bypass = is_media && !is_known_first_party_ad_url(&uri);
            if media_fast_bypass && !local_scan_on {
                return Ok(());
            }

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

            if local_scan_on && shields.should_block_local_scan(&uri, &source_url) {
                let reason = HSTRING::from("Forbidden");
                let headers = HSTRING::from("");
                if let Ok(response) = env.CreateWebResourceResponse(None, 403, &reason, &headers)
                    && let Err(err) = args.SetResponse(&response)
                {
                    eprintln!("[NavIto] Failed to set 403 local-scan response: {err}");
                }
                return Ok(());
            }

            if !global_on
                || media_fast_bypass
                || is_internal_or_local(&uri)
                || is_media_or_drm_bypass_url(&uri)
                || is_drm_streaming_url(&source_url)
            {
                return Ok(());
            }

            let mut method_ptr = PWSTR::null();
            let method = if request.Method(&mut method_ptr).is_ok() {
                take_pwstr(method_ptr)
            } else {
                "GET".to_string()
            };

            let req_type = if has_ctx {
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

            match shields.check_request(&uri, &source_url, req_type, &method) {
                BlockDecision::Allow => {}
                BlockDecision::Block => {
                    let reason = HSTRING::from("Blocked");
                    let headers = HSTRING::from("");
                    if let Ok(response) =
                        env.CreateWebResourceResponse(None, 204, &reason, &headers)
                        && let Err(err) = args.SetResponse(&response)
                    {
                        eprintln!("[NavIto] Failed to set 204 blocked response: {err}");
                    }
                    let blocked_count = shields.record_block(tab_id);
                    let domain = extract_domain(&source_url);
                    let _ = proxy.send_event(AppEvent::ResourceBlocked {
                        tab_id,
                        domain,
                        blocked_count,
                    });
                }
                BlockDecision::Redirect { mime, body } => {
                    let reason = HSTRING::from("OK");
                    let headers = HSTRING::from(format!(
                        "Content-Type: {mime}\r\nCache-Control: no-store"
                    ));
                    let stream = create_memory_stream(&body);
                    if let Ok(response) =
                        env.CreateWebResourceResponse(stream.as_ref(), 200, &reason, &headers)
                        && let Err(err) = args.SetResponse(&response)
                    {
                        eprintln!("[NavIto] Failed to set 200 redirect response: {err}");
                    }
                    let blocked_count = shields.record_block(tab_id);
                    let domain = extract_domain(&source_url);
                    let _ = proxy.send_event(AppEvent::ResourceBlocked {
                        tab_id,
                        domain,
                        blocked_count,
                    });
                }
            }

            Ok(())
        }));

        let mut token = 0_i64;
        if core_webview
            .add_WebResourceRequested(&handler, &mut token)
            .is_ok()
            && let Ok(mut filters) = resource_filters_ref.lock()
        {
            filters.insert(
                tab_id,
                ResourceFilterState {
                    filter_active,
                    token,
                },
            );
        } else if filter_active {
            let _ = core_webview
                .RemoveWebResourceRequestedFilter(&all_filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
        }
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
pub fn sync_resource_blocker_filter(webview: &WebView, tab_id: TabId, shields: &AdblockShields) {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;

    let want_active = shields.global_enabled_fast.load(Ordering::Relaxed)
        || shields.block_local_scan.load(Ordering::Relaxed);
    let Ok(mut filters) = shields.resource_filters.lock() else {
        return;
    };
    let Some(state) = filters.get_mut(&tab_id) else {
        return;
    };
    if state.filter_active == want_active {
        return;
    }
    let core_webview = webview.webview();
    let all_filter = HSTRING::from("*");
    unsafe {
        if want_active {
            if core_webview
                .AddWebResourceRequestedFilter(&all_filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)
                .is_ok()
            {
                state.filter_active = true;
            }
        } else if core_webview
            .RemoveWebResourceRequestedFilter(&all_filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)
            .is_ok()
        {
            state.filter_active = false;
        }
    }
}

#[cfg(target_os = "windows")]
pub fn sync_youtube_script(webview: &WebView, tab_id: TabId, shields: &AdblockShields) {
    use webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;

    sync_resource_blocker_filter(webview, tab_id, shields);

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

pub fn is_media_or_drm_bypass_url(uri: &str) -> bool {
    if is_known_first_party_ad_url(uri) {
        return false;
    }
    if is_drm_streaming_url(uri) {
        return true;
    }
    let domain = extract_domain(uri);
    if matches_domain_suffix(&domain, "crunchyroll.com")
        || matches_domain_suffix(&domain, "vrv.co")
        || matches_domain_suffix(&domain, "dlvr1.net")
        || matches_domain_suffix(&domain, "ttvnw.net")
        || matches_domain_suffix(&domain, "googlevideo.com")
    {
        return true;
    }
    let lower = uri.trim().to_ascii_lowercase();
    if lower.contains("widevine") || lower.contains("drm") {
        return true;
    }
    let path_only = lower.split(['?', '#']).next().unwrap_or(&lower);
    [
        ".m4s", ".ts", ".m3u8", ".mpd", ".mp4", ".webm", ".vtt", ".ass",
    ]
    .iter()
    .any(|ext| path_only.ends_with(ext))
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

fn same_site_domain(a: &str, b: &str) -> bool {
    let na = normalize_domain(a);
    let nb = normalize_domain(b);
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    na == nb || matches_domain_suffix(&na, &nb) || matches_domain_suffix(&nb, &na)
}

fn is_known_first_party_ad_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.contains("/api/stats/ads")
        || lower.contains("/pagead/")
        || lower.contains("/ptracking")
        || lower.contains("?oad=")
        || lower.contains("&oad=")
}

fn has_host_prefix(lower_url: &str, prefix: &str) -> bool {
    lower_url.strip_prefix(prefix).is_some_and(|rest| {
        rest.is_empty()
            || rest.starts_with(':')
            || rest.starts_with('/')
            || rest.starts_with('?')
            || rest.starts_with('#')
    })
}

fn is_loopback_http_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    has_host_prefix(&lower, "http://127.0.0.1") || has_host_prefix(&lower, "http://localhost")
}

fn is_internal_or_local(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("app://")
        || has_host_prefix(&lower, "http://app.localhost")
        || has_host_prefix(&lower, "https://app.localhost")
        || lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
}

// --- Pruebas unitarias de adblock ---

#[cfg(test)]
mod tests {
    use super::*;

    fn test_shields_with_rules(rules: &[&str]) -> (Storage, AdblockShields) {
        let storage = Storage::open_in_memory().unwrap();
        let mut filter_set = FilterSet::new(true);
        filter_set.add_filter_list(rules.join("\n"), ParseOptions::default());
        let mut engine = Engine::new_with_filter_set(filter_set);
        engine.use_resources(default_resources());
        let shields = AdblockShields {
            state: Arc::new(RwLock::new(AdblockState {
                engine,
                global_enabled: true,
                mode: AdblockMode::Standard,
                rules_count: rules.len(),
                whitelisted_domains: HashSet::new(),
            })),
            blocked_counts: Arc::new(Mutex::new(HashMap::new())),
            yt_script_tokens: Arc::new(Mutex::new(HashMap::new())),
            resource_filters: Arc::new(Mutex::new(HashMap::new())),
            global_enabled_fast: Arc::new(AtomicBool::new(true)),
            block_local_scan: Arc::new(AtomicBool::new(true)),
        };
        (storage, shields)
    }

    fn test_shields() -> (Storage, AdblockShields) {
        test_shields_with_rules(DEFAULT_FILTER_RULES)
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
        for url in [
            "http://127.0.0.1:61069/callback?state=abc&code=123",
            "http://localhost:3000/api/health",
        ] {
            assert!(!shields.should_block_local_scan(
                url,
                "https://accounts.google.com/o/oauth2/v2/auth",
            ));
            assert!(!shields.should_block(url, "https://example.com/", "script", "GET"));
            assert_eq!(
                shields.check_request(url, "https://example.com/", "xmlhttprequest", "GET"),
                BlockDecision::Allow
            );
            assert!(shields.build_cosmetic_script(url).is_none());
        }
        assert!(is_loopback_http_url(
            "http://127.0.0.1:61069/callback?state=abc&code=123"
        ));
        assert!(is_loopback_http_url("HTTP://LOCALHOST:5173/"));
        assert!(!is_loopback_http_url("http://localhost.evil.example/"));
        assert!(is_internal_or_local("http://app.localhost/settings"));
        assert!(is_internal_or_local("https://app.localhost/newtab"));
        assert!(!is_internal_or_local("https://app.localhost.evil.example/"));
        assert!(!is_internal_or_local("http://app.localhost.evil.example/"));
    }

    #[test]
    fn blocks_analytics_and_respects_whitelist_and_cosmetic_id() {
        let (storage, shields) = test_shields();
        assert!(shields.should_block(
            "https://www.google-analytics.com/analytics.js",
            "https://example.com/",
            "script",
            "GET"
        ));
        assert!(shields.should_block(
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
            "https://example.com/",
            "script",
            "GET"
        ));
        assert!(shields.should_block(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://example.com/",
            "script",
            "GET"
        ));

        let cosmetic = shields
            .build_cosmetic_script("https://www.youtube.com/watch?v=123")
            .unwrap();
        assert!(cosmetic.contains("navito-adblock-cosmetic"));

        shields.toggle_site(&storage, "example.com");
        assert_eq!(
            shields.check_request(
                "https://www.google-analytics.com/analytics.js",
                "https://example.com/",
                "script",
                "GET"
            ),
            BlockDecision::Allow
        );
        assert!(
            shields
                .build_cosmetic_script("https://example.com/")
                .is_none()
        );
    }

    #[test]
    fn returns_neutral_redirects_and_respects_standard_vs_aggressive_mode() {
        let mut rules = DEFAULT_FILTER_RULES.to_vec();
        rules.push("||example.com/promo-banner.js");
        let (storage, shields) = test_shields_with_rules(&rules);

        match shields.check_request(
            "https://www.google-analytics.com/analytics.js",
            "https://example.org/",
            "script",
            "GET",
        ) {
            BlockDecision::Redirect { mime, body } => {
                assert_eq!(mime, "application/javascript; charset=utf-8");
                assert_eq!(body, b"/* noop */");
            }
            other => panic!("expected script redirect, got {other:?}"),
        }

        match shields.check_request(
            "https://www.google-analytics.com/collect",
            "https://example.org/",
            "xmlhttprequest",
            "POST",
        ) {
            BlockDecision::Redirect { mime, body } => {
                assert_eq!(mime, "application/json; charset=utf-8");
                assert_eq!(body, b"{}");
            }
            other => panic!("expected xhr redirect, got {other:?}"),
        }

        match shields.check_request(
            "https://stats.g.doubleclick.net/r/collect",
            "https://example.org/",
            "image",
            "GET",
        ) {
            BlockDecision::Redirect { mime, body } => {
                assert_eq!(mime, "image/gif");
                assert_eq!(body, TRANSPARENT_1X1_GIF);
            }
            other => panic!("expected image redirect, got {other:?}"),
        }

        assert_eq!(shields.mode(), AdblockMode::Standard);
        assert_eq!(
            shields.check_request(
                "https://example.com/promo-banner.js",
                "https://example.com/",
                "script",
                "GET",
            ),
            BlockDecision::Allow
        );

        shields.set_mode(&storage, AdblockMode::Aggressive);
        assert_eq!(shields.mode(), AdblockMode::Aggressive);
        assert_eq!(
            storage.get_setting(SETTING_ADBLOCK_MODE).unwrap().as_deref(),
            Some("aggressive")
        );
        assert!(matches!(
            shields.check_request(
                "https://example.com/promo-banner.js",
                "https://example.com/",
                "script",
                "GET",
            ),
            BlockDecision::Redirect { .. }
        ));
    }

    #[test]
    fn checks_list_refresh_schedule_correctly() {
        let storage = Storage::open_in_memory().unwrap();
        let now = 1_750_000_000_i64;
        assert!(needs_list_refresh(&storage, now));
        assert_eq!(last_updated_at(&storage), 0);

        storage
            .set_setting(SETTING_ADBLOCK_UPDATED_AT, &(now - 100).to_string())
            .unwrap();
        assert!(!needs_list_refresh(&storage, now));

        storage
            .set_setting(
                SETTING_ADBLOCK_UPDATED_AT,
                &(now - ADBLOCK_AUTO_REFRESH_SECS + 1).to_string(),
            )
            .unwrap();
        assert!(!needs_list_refresh(&storage, now));

        storage
            .set_setting(
                SETTING_ADBLOCK_UPDATED_AT,
                &(now - ADBLOCK_AUTO_REFRESH_SECS).to_string(),
            )
            .unwrap();
        assert!(needs_list_refresh(&storage, now));
    }

    #[test]
    fn bypasses_media_and_drm_without_breaking_youtube_ad_blocks() {
        for bypass_url in [
            "https://www.crunchyroll.com/watch/G123/episode",
            "https://static.vrv.co/assets/player.js",
            "https://pl.crunchyroll.dlvr1.net/video/master.m3u8?token=abc",
            "https://video-weaver.iad05.hls.ttvnw.net/v1/segment/1.ts",
            "https://rr1---sn-abc.googlevideo.com/videoplayback?itag=251",
            "https://cdn.example.org/streams/chunk_001.m4s?sig=xyz",
            "https://cdn.example.org/streams/manifest.mpd",
            "https://cdn.example.org/subs/en.vtt",
            "https://cdn.example.org/subs/es.ass",
            "https://license.example.org/widevine/v1/get",
            "https://license.example.org/drm/challenge",
            "https://example.com/video.mp4?download=1",
            "https://example.com/video.mp4?preload=true",
        ] {
            assert!(
                is_media_or_drm_bypass_url(bypass_url),
                "expected bypass for {bypass_url}"
            );
        }

        for ad_url in [
            "https://www.youtube.com/api/stats/ads?adformat=15_2_1",
            "https://www.youtube.com/pagead/viewthroughconversion/123",
            "https://www.youtube.com/ptracking?html5=1",
            "https://r1.googlevideo.com/videoplayback?oad=1",
            "https://rr1---sn-abc.googlevideo.com/videoplayback?itag=18&oad=1&ctier=L",
            "https://example.org/script.js",
        ] {
            assert!(
                !is_media_or_drm_bypass_url(ad_url),
                "must NOT bypass ad/normal url {ad_url}"
            );
        }

        let (storage, shields) = test_shields();
        assert!(shields.global_enabled_fast.load(Ordering::Relaxed));
        shields.set_global(&storage, false);
        assert!(!shields.global_enabled_fast.load(Ordering::Relaxed));
        shields.toggle_global(&storage);
        assert!(shields.global_enabled_fast.load(Ordering::Relaxed));
    }

    #[test]
    fn enforces_top_frame_guard_companion_ads_and_cosmetic_cap() {
        assert!(YOUTUBE_ADBLOCK_JS.contains("if (window !== window.top) return;"));
        assert!(!YOUTUBE_ADBLOCK_JS.contains(".ytp-ad-module"));
        assert!(YOUTUBE_ADBLOCK_JS.contains("ytInitialPlayerResponse"));
        assert!(YOUTUBE_ADBLOCK_JS.contains("Object.defineProperty(window, 'ytInitialPlayerResponse'"));
        assert!(YOUTUBE_ADBLOCK_JS.contains("JSON.parse = function"));
        assert!(YOUTUBE_ADBLOCK_JS.contains("playbackRate = 16"));
        assert!(YOUTUBE_ADBLOCK_JS.contains("video.currentTime = video.duration"));
        assert!(YOUTUBE_ADBLOCK_JS.contains("ad-interrupting"));
        assert!(YOUTUBE_ADBLOCK_JS.contains("MutationObserver"));
        assert!(YOUTUBE_ADBLOCK_JS.contains("Response.prototype.json"));

        let (_storage, shields) = test_shields();
        let yt_cosmetic = shields
            .build_cosmetic_script("https://www.youtube.com/watch?v=123")
            .unwrap();
        assert!(yt_cosmetic.contains("if (window !== window.top) return;"));
        assert!(!yt_cosmetic.contains(".ytp-ad-module"));
        for selector in [
            "#player-ads",
            "ytd-companion-slot-renderer",
            "ytd-action-companion-ad-renderer",
            "ytd-ad-slot-renderer",
            "ytd-in-feed-ad-layout-renderer",
            "ytd-promoted-sparkles-web-renderer",
            "ytd-engagement-panel-section-list-renderer[target-id=\\\"engagement-panel-ads\\\"]",
            ".ytp-ad-overlay-container",
            ".ytp-ad-image-overlay",
        ] {
            assert!(
                yt_cosmetic.contains(selector),
                "missing YouTube cosmetic selector {selector}"
            );
        }

        let mut many_rules: Vec<String> = Vec::with_capacity(400);
        for i in 0..400 {
            many_rules.push(format!("heavynews.example##.ad-slot-{i}"));
        }
        let rule_refs: Vec<&str> = many_rules.iter().map(String::as_str).collect();
        let (_storage2, shields2) = test_shields_with_rules(&rule_refs);
        let portal_cosmetic = shields2
            .build_cosmetic_script("https://heavynews.example/article/1")
            .unwrap();
        assert!(portal_cosmetic.contains("if (window !== window.top) return;"));
        let rule_count = portal_cosmetic.matches("display: none !important;").count();
        assert!(
            rule_count <= MAX_DOMAIN_COSMETIC_SELECTORS,
            "expected <= {MAX_DOMAIN_COSMETIC_SELECTORS} rules, got {rule_count}"
        );
    }
}
