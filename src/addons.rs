// --- Tiendas compatibles, userscripts, userstyles y CRX ---

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use tao::event_loop::EventLoopProxy;

use crate::ipc::{AddonKind, AddonMetadata, AppEvent, InstalledAddon};
use crate::storage::Storage;

// --- Directorios locales ~/.navito/ ---

pub fn navito_root() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .map(|home| home.join(".navito"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join(".navito"))
    }
}

pub fn userscripts_dir() -> Option<PathBuf> {
    navito_root().map(|root| root.join("userscripts"))
}

pub fn userstyles_dir() -> Option<PathBuf> {
    navito_root().map(|root| root.join("userstyles"))
}

pub fn extensions_dir() -> Option<PathBuf> {
    navito_root().map(|root| root.join("extensions"))
}

// --- Gestor de addons ---

pub struct AddonManager {
    pending: HashMap<String, (AddonMetadata, String)>,
}

impl Default for AddonManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AddonManager {
    pub fn new() -> Self {
        Self {
            pending: HashMap::new(),
        }
    }

    pub fn stage_pending(&mut self, addon: AddonMetadata, content: String) {
        self.pending.insert(addon.id.clone(), (addon, content));
    }

    pub fn cancel_pending(&mut self, id: &str) {
        self.pending.remove(id);
    }

    pub fn confirm_install(
        &mut self,
        id: &str,
        storage: &Storage,
    ) -> Result<InstalledAddon, String> {
        let (meta, content) = self
            .pending
            .remove(id)
            .ok_or_else(|| "Addon pendiente no encontrado".to_string())?;

        let (dir, ext) = match meta.kind {
            AddonKind::UserScript => (
                userscripts_dir()
                    .ok_or_else(|| "No se pudo resolver ~/.navito/userscripts".to_string())?,
                "user.js",
            ),
            AddonKind::UserStyle => (
                userstyles_dir()
                    .ok_or_else(|| "No se pudo resolver ~/.navito/userstyles".to_string())?,
                "user.css",
            ),
            AddonKind::Crx => {
                return Err("Las extensiones CRX se instalan vía InstallCrx".to_string());
            }
        };

        fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        let file_path = dir.join(format!("{}.{}", sanitize_slug(&meta.id), ext));
        fs::write(&file_path, content).map_err(|err| err.to_string())?;

        let installed = InstalledAddon {
            id: meta.id,
            kind: meta.kind,
            name: meta.name,
            version: meta.version,
            description: meta.description,
            match_patterns: meta.match_patterns,
            source_url: meta.source_url,
            file_path: file_path.to_string_lossy().to_string(),
            enabled: true,
        };

        storage
            .upsert_addon(&installed)
            .map_err(|err| err.to_string())?;
        Ok(installed)
    }

    pub fn register_crx(&self, id: &str, path: &str, storage: &Storage) {
        let installed = InstalledAddon {
            id: id.to_string(),
            kind: AddonKind::Crx,
            name: id.to_string(),
            version: "0.0.0".to_string(),
            description: "Extensión CRX desempaquetada".to_string(),
            match_patterns: Vec::new(),
            source_url: String::new(),
            file_path: path.to_string(),
            enabled: true,
        };
        let _ = storage.upsert_addon(&installed);
    }

    pub fn delete_addon(&self, id: &str, storage: &Storage) -> Result<(), String> {
        let removed_path = storage.delete_addon(id).map_err(|err| err.to_string())?;
        if let (Some(raw_path), Some(root)) = (removed_path, navito_root()) {
            let target = PathBuf::from(raw_path);
            if target.starts_with(&root) {
                if target.is_dir() {
                    let _ = fs::remove_dir_all(target);
                } else if target.is_file() {
                    let _ = fs::remove_file(target);
                }
            }
        }
        Ok(())
    }

    pub fn build_injection_script(&self, url: &str, storage: &Storage) -> Option<String> {
        let addons = storage.list_addons().ok()?;
        let mut chunks = Vec::new();

        for addon in addons {
            if !addon.enabled || addon.kind == AddonKind::Crx {
                continue;
            }
            if !addon_matches_url(&addon.match_patterns, url) {
                continue;
            }
            let Ok(content) = fs::read_to_string(&addon.file_path) else {
                continue;
            };

            match addon.kind {
                AddonKind::UserStyle => {
                    let css_json = serde_json::to_string(&content).ok()?;
                    let id_json = serde_json::to_string(&addon.id).ok()?;
                    chunks.push(format!(
                        "(() => {{ const id = {id_json}; let el = document.querySelector('style[data-navito-addon=\"' + id + '\"]'); if (!el) {{ el = document.createElement('style'); el.setAttribute('data-navito-addon', id); (document.head || document.documentElement).appendChild(el); }} el.textContent = {css_json}; }})();"
                    ));
                }
                AddonKind::UserScript => {
                    let id_json = serde_json::to_string(&addon.id).ok()?;
                    let gm_map = storage.get_gm_values(&addon.id).unwrap_or_default();
                    let gm_json =
                        serde_json::to_string(&gm_map).unwrap_or_else(|_| "{}".to_string());
                    chunks.push(format!(
                        "(() => {{ const __id = {id_json}; const __store = {gm_json}; const GM_addStyle = (css) => {{ const s = document.createElement('style'); s.setAttribute('data-navito-addon', __id); s.textContent = String(css); (document.head || document.documentElement).appendChild(s); return s; }}; const GM_getValue = (k, d) => Object.prototype.hasOwnProperty.call(__store, k) ? __store[k] : d; const GM_setValue = (k, v) => {{ const s = String(v); __store[k] = s; if (window.ipc && window.ipc.postMessage) {{ window.ipc.postMessage(JSON.stringify({{ type: 'SetGmValue', addon_id: __id, key: String(k), value: s }})); }} }}; try {{ {content}\n }} catch (_) {{}} }})();"
                    ));
                }
                AddonKind::Crx => {}
            }
        }

        if chunks.is_empty() {
            None
        } else {
            Some(chunks.join("\n"))
        }
    }
}

// --- Interceptor y descarga de addons (.user.js / .user.css) ---

pub fn detect_addon_url(url: &str) -> Option<AddonKind> {
    let trimmed = url.trim();
    let base = trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    if base.ends_with(".user.js") {
        Some(AddonKind::UserScript)
    } else if base.ends_with(".user.css") {
        Some(AddonKind::UserStyle)
    } else {
        None
    }
}

pub fn spawn_addon_download(url: String, kind: AddonKind, proxy: EventLoopProxy<AppEvent>) {
    std::thread::spawn(move || {
        let result = ureq::get(&url)
            .call()
            .and_then(|mut resp| resp.body_mut().read_to_string());

        match result {
            Ok(content) => {
                let addon = parse_addon_metadata(&url, kind, &content);
                let _ = proxy.send_event(AppEvent::AddonFetched { addon, content });
            }
            Err(err) => {
                let _ = proxy.send_event(AppEvent::AddonError {
                    source_url: url,
                    error: err.to_string(),
                });
            }
        }
    });
}

pub fn parse_addon_metadata(source_url: &str, kind: AddonKind, content: &str) -> AddonMetadata {
    let fallback_name = source_url
        .split(['?', '#'])
        .next()
        .and_then(|s| s.rsplit('/').next())
        .unwrap_or("addon")
        .trim_end_matches(".user.js")
        .trim_end_matches(".user.css")
        .to_string();

    let mut name = String::new();
    let mut version = String::new();
    let mut description = String::new();
    let mut match_patterns = Vec::new();
    let mut in_block = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.contains("==UserScript==") || line.contains("==UserStyle==") {
            in_block = true;
            continue;
        }
        if line.contains("==/UserScript==") || line.contains("==/UserStyle==") {
            break;
        }
        if !in_block {
            continue;
        }

        let cleaned = line
            .trim_start_matches("//")
            .trim_start_matches("/*")
            .trim_start_matches('*')
            .trim_end_matches("*/")
            .trim();

        if !cleaned.starts_with('@') {
            continue;
        }

        let mut parts = cleaned.splitn(2, char::is_whitespace);
        let key = parts.next().unwrap_or_default().to_ascii_lowercase();
        let value = parts.next().unwrap_or_default().trim();
        if value.is_empty() {
            continue;
        }

        match key.as_str() {
            "@name" if name.is_empty() => name = value.to_string(),
            "@version" if version.is_empty() => version = value.to_string(),
            "@description" if description.is_empty() => description = value.to_string(),
            "@match" | "@include" => match_patterns.push(value.to_string()),
            "@domain" => match_patterns.push(format!("*://*.{value}/*")),
            _ => {}
        }
    }

    if name.is_empty() {
        name = fallback_name;
    }
    if version.is_empty() {
        version = "1.0.0".to_string();
    }
    if match_patterns.is_empty() {
        match_patterns.push("*://*/*".to_string());
    }

    let id = sanitize_slug(&name);
    AddonMetadata {
        id,
        kind,
        name,
        version,
        description,
        match_patterns,
        source_url: source_url.to_string(),
    }
}

// --- Coincidencia de patrones @match ---

fn addon_matches_url(patterns: &[String], url: &str) -> bool {
    patterns
        .iter()
        .any(|pattern| url_matches_pattern(pattern, url))
}

fn url_matches_pattern(pattern: &str, url: &str) -> bool {
    let pat = pattern.trim();
    if pat.is_empty() {
        return false;
    }
    if pat == "*" || pat == "<all_urls>" || pat == "*://*/*" {
        return true;
    }
    wildcard_match(&pat.to_lowercase(), &url.to_lowercase())
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0_usize, 0_usize);
    let mut star: Option<usize> = None;
    let mut match_pos = 0_usize;

    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            match_pos = ti;
            pi += 1;
        } else if let Some(star_idx) = star {
            pi = star_idx + 1;
            match_pos += 1;
            ti = match_pos;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn sanitize_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "addon".to_string()
    } else {
        trimmed
    }
}

// --- Soporte opcional CRX en Windows / WebView2 ---

#[cfg(target_os = "windows")]
pub fn windows_extension_browser_args() -> Option<String> {
    let dir = extensions_dir()?;
    let entries = fs::read_dir(dir).ok()?;
    let paths: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .map(|path| path.to_string_lossy().to_string())
        .collect();
    if paths.is_empty() {
        None
    } else {
        Some(format!("--load-extension={}", paths.join(",")))
    }
}

#[cfg(target_os = "windows")]
pub fn spawn_crx_install(raw_id_or_url: String, proxy: EventLoopProxy<AppEvent>) {
    std::thread::spawn(move || match install_crx_sync(&raw_id_or_url) {
        Ok((id, path)) => {
            let _ = proxy.send_event(AppEvent::CrxInstalled { id, path });
        }
        Err(err) => {
            let _ = proxy.send_event(AppEvent::AddonError {
                source_url: raw_id_or_url,
                error: err,
            });
        }
    });
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_crx_install(raw_id_or_url: String, proxy: EventLoopProxy<AppEvent>) {
    let _ = proxy.send_event(AppEvent::AddonError {
        source_url: raw_id_or_url,
        error: "La instalación de extensiones .crx solo está soportada en Windows/WebView2"
            .to_string(),
    });
}

#[cfg(target_os = "windows")]
fn install_crx_sync(raw_id_or_url: &str) -> Result<(String, String), String> {
    use std::io::Cursor;

    let (ext_id, is_edge) = extract_extension_id(raw_id_or_url)
        .ok_or_else(|| "ID de extensión CRX inválido".to_string())?;

    let download_url = if is_edge {
        format!(
            "https://edge.microsoft.com/extensionwebstorebase/v1/crx?response=redirect&x=id%3D{ext_id}%26installsource%3Dondemand%26uc"
        )
    } else {
        format!(
            "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=130.0&acceptformat=crx2,crx3&x=id%3D{ext_id}%26uc"
        )
    };

    let bytes = ureq::get(&download_url)
        .call()
        .and_then(|mut resp| {
            resp.body_mut()
                .with_config()
                .limit(50 * 1024 * 1024)
                .read_to_vec()
        })
        .map_err(|err| err.to_string())?;

    let zip_start = find_zip_magic(&bytes)
        .ok_or_else(|| "El archivo descargado no contiene un paquete ZIP válido".to_string())?;

    let dest_dir = extensions_dir()
        .ok_or_else(|| "No se pudo resolver ~/.navito/extensions".to_string())?
        .join(&ext_id);
    fs::create_dir_all(&dest_dir).map_err(|err| err.to_string())?;

    let cursor = Cursor::new(&bytes[zip_start..]);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|err| err.to_string())?;
    archive.extract(&dest_dir).map_err(|err| err.to_string())?;

    Ok((ext_id, dest_dir.to_string_lossy().to_string()))
}

#[cfg(target_os = "windows")]
fn find_zip_magic(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|w| w == [0x50, 0x4B, 0x03, 0x04])
}

#[cfg(target_os = "windows")]
fn extract_extension_id(input: &str) -> Option<(String, bool)> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    let is_edge = lower.contains("microsoftedge.microsoft.com");

    if is_crx_id(&lower) {
        return Some((lower, false));
    }

    for segment in lower.split(['/', '?', '&', '=', '#']) {
        if is_crx_id(segment) {
            return Some((segment.to_string(), is_edge));
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn is_crx_id(candidate: &str) -> bool {
    candidate.len() == 32 && candidate.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

// --- Pruebas unitarias de metadatos y patrones ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_userscript_metadata_block() {
        let src = "\
// ==UserScript==
// @name        Clean YouTube
// @version     2.4.1
// @description Oculta distracciones
// @match       https://www.youtube.com/*
// @match       https://m.youtube.com/*
// ==/UserScript==
console.log('ready');";

        let meta = parse_addon_metadata(
            "https://update.greasyfork.org/scripts/1/clean-youtube.user.js",
            AddonKind::UserScript,
            src,
        );

        assert_eq!(meta.id, "clean-youtube");
        assert_eq!(meta.kind, AddonKind::UserScript);
        assert_eq!(meta.name, "Clean YouTube");
        assert_eq!(meta.version, "2.4.1");
        assert_eq!(meta.description, "Oculta distracciones");
        assert_eq!(
            meta.match_patterns,
            vec!["https://www.youtube.com/*", "https://m.youtube.com/*"]
        );
    }

    #[test]
    fn parses_userstyle_metadata_and_domains() {
        let src = "\
/* ==UserStyle==
@name         Glass GitHub
@version      0.9.0
@description  Bordes suaves
@domain       github.com
==/UserStyle== */
body { background: #111; }";

        let meta = parse_addon_metadata(
            "https://userstyles.world/api/style/99.user.css",
            AddonKind::UserStyle,
            src,
        );

        assert_eq!(meta.id, "glass-github");
        assert_eq!(meta.kind, AddonKind::UserStyle);
        assert_eq!(meta.name, "Glass GitHub");
        assert_eq!(meta.version, "0.9.0");
        assert_eq!(meta.match_patterns, vec!["*://*.github.com/*"]);
        assert!(addon_matches_url(
            &meta.match_patterns,
            "https://www.github.com/rust-lang"
        ));
        assert!(!addon_matches_url(
            &meta.match_patterns,
            "https://example.com/"
        ));
    }

    #[test]
    fn detects_addon_urls_ignoring_query() {
        assert_eq!(
            detect_addon_url("https://greasyfork.org/scripts/1/foo.user.js?version=3"),
            Some(AddonKind::UserScript)
        );
        assert_eq!(
            detect_addon_url("https://userstyles.world/style/1/bar.user.css#top"),
            Some(AddonKind::UserStyle)
        );
        assert_eq!(detect_addon_url("https://example.com/page.html"), None);
    }
}
