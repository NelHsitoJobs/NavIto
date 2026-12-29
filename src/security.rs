// --- Blindaje de seguridad, aislamiento IPC y anti-escaneo LAN ---

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, RwLock};

use crate::adblock_engine::extract_domain;
use crate::ipc::{SecurityExceptionEntry, UiCommand, UnsafeExceptionKind, WebViewSource};
use crate::storage::Storage;

// --- Caché de excepciones por host (sesión + SQLite) ---

#[derive(Debug, Clone, Copy, Default)]
pub struct ExceptionFlags {
    pub allow_http: bool,
    pub allow_invalid_cert: bool,
}

impl ExceptionFlags {
    fn allows(self, kind: UnsafeExceptionKind) -> bool {
        match kind {
            UnsafeExceptionKind::Http => self.allow_http,
            UnsafeExceptionKind::InvalidCert => self.allow_invalid_cert,
        }
    }

    fn grant(&mut self, kind: UnsafeExceptionKind) {
        match kind {
            UnsafeExceptionKind::Http => self.allow_http = true,
            UnsafeExceptionKind::InvalidCert => self.allow_invalid_cert = true,
        }
    }
}

#[derive(Default)]
struct ExceptionsCache {
    session_exceptions: HashMap<String, ExceptionFlags>,
    persistent_exceptions: HashMap<String, ExceptionFlags>,
}

#[derive(Clone, Default)]
pub struct SecurityExceptions {
    cache: Arc<RwLock<ExceptionsCache>>,
}

impl SecurityExceptions {
    pub fn load(storage: &Storage) -> Self {
        let mut persistent = HashMap::new();
        if let Ok(entries) = storage.list_security_exceptions() {
            for entry in entries {
                persistent.insert(
                    entry.host.trim().to_ascii_lowercase(),
                    ExceptionFlags {
                        allow_http: entry.allow_http,
                        allow_invalid_cert: entry.allow_invalid_cert,
                    },
                );
            }
        }
        Self {
            cache: Arc::new(RwLock::new(ExceptionsCache {
                session_exceptions: HashMap::new(),
                persistent_exceptions: persistent,
            })),
        }
    }

    pub fn is_host_allowed(&self, raw_host: &str, kind: UnsafeExceptionKind) -> bool {
        let host = raw_host.trim().to_ascii_lowercase();
        if host.is_empty() {
            return false;
        }
        let Ok(guard) = self.cache.read() else {
            return false;
        };
        if let Some(flags) = guard.session_exceptions.get(&host)
            && flags.allows(kind)
        {
            return true;
        }
        guard
            .persistent_exceptions
            .get(&host)
            .map(|flags| flags.allows(kind))
            .unwrap_or(false)
    }

    pub fn allow_host(
        &self,
        storage: &Storage,
        raw_host: &str,
        kind: UnsafeExceptionKind,
        remember: bool,
    ) {
        let host = raw_host.trim().to_ascii_lowercase();
        if host.is_empty() {
            return;
        }
        if remember {
            let _ = storage.upsert_security_exception(&host, kind);
        }
        if let Ok(mut guard) = self.cache.write() {
            if remember {
                guard
                    .persistent_exceptions
                    .entry(host)
                    .or_default()
                    .grant(kind);
            } else {
                guard
                    .session_exceptions
                    .entry(host)
                    .or_default()
                    .grant(kind);
            }
        }
    }

    pub fn revoke_host(&self, storage: &Storage, raw_host: &str) {
        let host = raw_host.trim().to_ascii_lowercase();
        if host.is_empty() {
            return;
        }
        let _ = storage.revoke_security_exception(&host);
        if let Ok(mut guard) = self.cache.write() {
            guard.session_exceptions.remove(&host);
            guard.persistent_exceptions.remove(&host);
        }
    }

    pub fn list_persistent(&self, storage: &Storage) -> Vec<SecurityExceptionEntry> {
        storage.list_security_exceptions().unwrap_or_default()
    }
}

const DANGEROUS_EXTENSIONS: &[&str] = &[".exe", ".msi", ".bat", ".cmd", ".ps1", ".vbs", ".scr"];

// --- Detección de hosts y rangos IP locales / privados ---

pub fn is_local_host(raw_host: &str) -> bool {
    let cleaned = raw_host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if cleaned.is_empty() {
        return false;
    }
    if cleaned == "localhost" || cleaned.ends_with(".localhost") || cleaned == "0.0.0.0" {
        return true;
    }
    if let Ok(ip) = cleaned.parse::<IpAddr>() {
        return is_private_or_local_ip(ip);
    }
    false
}

pub fn is_private_or_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_ipv4(v4),
        IpAddr::V6(v6) => is_private_ipv6(v6),
    }
}

fn is_private_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 0
        || a == 10
        || a == 127
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
}

fn is_private_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() {
        return true;
    }
    let segments = ip.segments();
    (segments[0] & 0xfe00) == 0xfc00 || (segments[0] & 0xffc0) == 0xfe80
}

pub fn is_internal_app_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("app://") || lower.starts_with("http://app.localhost")
}

pub fn should_block_local_scan(request_url: &str, source_url: &str, enabled: bool) -> bool {
    if !enabled {
        return false;
    }
    let req_lower = request_url.trim().to_ascii_lowercase();
    let is_network_req = req_lower.starts_with("http://")
        || req_lower.starts_with("https://")
        || req_lower.starts_with("ws://")
        || req_lower.starts_with("wss://");
    if !is_network_req || is_internal_app_url(&req_lower) {
        return false;
    }
    let src_lower = source_url.trim().to_ascii_lowercase();
    if is_internal_app_url(&src_lower)
        || (!src_lower.starts_with("http://") && !src_lower.starts_with("https://"))
    {
        return false;
    }
    let src_host = extract_domain(&src_lower);
    if is_local_host(&src_host) {
        return false;
    }
    let req_host = extract_domain(&req_lower);
    is_local_host(&req_host)
}

// --- Lista blanca de protocolos y HTTPS-Only ---

pub fn is_allowed_local_file_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if !lower.starts_with("file:///") {
        return false;
    }
    let path_part = lower.split(['?', '#']).next().unwrap_or(&lower);
    [".pdf", ".html", ".htm", ".svg", ".webp"]
        .iter()
        .any(|ext| path_part.ends_with(ext))
}

pub fn is_allowed_navigation_scheme(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("app://")
        || lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || is_allowed_local_file_url(&lower)
}

pub fn upgrade_to_https_if_needed(url: &str, https_only_mode: bool) -> Option<String> {
    if !https_only_mode {
        return None;
    }
    let trimmed = url.trim();
    if trimmed.len() < 7 || !trimmed[..7].eq_ignore_ascii_case("http://") {
        return None;
    }
    if is_internal_app_url(trimmed) {
        return None;
    }
    let host = extract_domain(trimmed);
    if host.is_empty() || is_local_host(&host) {
        return None;
    }
    Some(format!("https://{}", &trimmed[7..]))
}

// --- Aislamiento estricto de IPC por origen ---

pub fn is_privileged_command(command: &UiCommand) -> bool {
    matches!(
        command,
        UiCommand::RevealPassword { .. }
            | UiCommand::AutofillPassword { .. }
            | UiCommand::GetVaultAuthState
            | UiCommand::LockVaultNow
            | UiCommand::SetRequireOsAuth { .. }
            | UiCommand::ListPasswords
            | UiCommand::SavePassword { .. }
            | UiCommand::UpdatePassword { .. }
            | UiCommand::DeletePassword { .. }
            | UiCommand::ExportPasswordsCsv
            | UiCommand::CleanPasswordVault
            | UiCommand::OpenDownloadedFile { .. }
            | UiCommand::ConfirmOpenDownloadedFile { .. }
            | UiCommand::ShowDownloadInFolder { .. }
            | UiCommand::ClearDownloads
            | UiCommand::OpenDownloadsFolder
            | UiCommand::ClearBrowsingData { .. }
            | UiCommand::ClearHistory { .. }
            | UiCommand::DeleteHistoryItem { .. }
            | UiCommand::UpdateSettings { .. }
            | UiCommand::SetBackdropMode { .. }
            | UiCommand::PickBackgroundFile
            | UiCommand::InstallCrx { .. }
            | UiCommand::ConfirmInstallAddon { .. }
            | UiCommand::CancelInstallAddon { .. }
            | UiCommand::ToggleAdblock { .. }
            | UiCommand::ToggleAdblockGlobal
            | UiCommand::ToggleAdblockSite { .. }
            | UiCommand::ToggleAdblockWhitelist { .. }
            | UiCommand::GetAdblockStatus { .. }
            | UiCommand::SetAdblockMode { .. }
            | UiCommand::ToggleAddon { .. }
            | UiCommand::DeleteAddon { .. }
            | UiCommand::UpdateAdblockLists
            | UiCommand::StartElementZapper
            | UiCommand::UndoLastZappedElement { .. }
            | UiCommand::ClearZappedElements { .. }
            | UiCommand::ImportChromeBookmarks
            | UiCommand::ImportBookmarksHtml
            | UiCommand::ExportBookmarksHtml
            | UiCommand::ImportPasswordsCsv
            | UiCommand::StartDownloadDrag { .. }
            | UiCommand::HibernateTab { .. }
            | UiCommand::HibernateAllInactive
            | UiCommand::ToggleEcoMode
            | UiCommand::TerminateProcess { .. }
            | UiCommand::AllowUnsafeHost { .. }
            | UiCommand::ListSecurityExceptions
            | UiCommand::RevokeSecurityException { .. }
            | UiCommand::GetMcpStatus
            | UiCommand::RegenerateMcpToken
            | UiCommand::SetMcpEnabled { .. }
            | UiCommand::ToggleMcpPanelAuth
            | UiCommand::SetLocalAiDrawerOpen { .. }
            | UiCommand::ToggleVerticalTabsCollapsed
            | UiCommand::LocalAiListModels { .. }
            | UiCommand::LocalAiChat { .. }
            | UiCommand::CheckForUpdates
            | UiCommand::ApplyUpdateAndRestart
            | UiCommand::RestorePreviousSession
            | UiCommand::DismissSessionRestore
            | UiCommand::CompleteOnboarding { .. }
            | UiCommand::OpenDefaultBrowserSettings
            | UiCommand::OpenWindowsTransparencySettings
            | UiCommand::ToggleReaderMode
            | UiCommand::NewWindow
            | UiCommand::SetChromeOverlayRects { .. }
            | UiCommand::ListWorkspaceSnapshots
            | UiCommand::SaveWorkspaceSnapshot { .. }
            | UiCommand::RestoreWorkspaceSnapshot { .. }
            | UiCommand::DeleteWorkspaceSnapshot { .. }
            | UiCommand::FocusActiveTab
            | UiCommand::ClosePeek
            | UiCommand::PromotePeekToTab
            | UiCommand::PromotePeekToSplit
            | UiCommand::CopyPeekCleanUrl
            | UiCommand::CaptureScreenshot
            | UiCommand::CopyPendingScreenshot
            | UiCommand::SavePendingScreenshot
            | UiCommand::DismissPendingScreenshot
            | UiCommand::GetProfileState
            | UiCommand::UpdateProfile { .. }
            | UiCommand::PickLocalAvatar
            | UiCommand::UpsertLinkedAccount { .. }
            | UiCommand::DeleteLinkedAccount { .. }
            | UiCommand::OpenLinkedAccount { .. }
            | UiCommand::SaveGoogleOAuthConfig { .. }
            | UiCommand::SignInGoogle
            | UiCommand::SignOutGoogle
            | UiCommand::SyncNowGoogle
            | UiCommand::OpenSettingsSection { .. }
            | UiCommand::SearchHistoryFts { .. }
            | UiCommand::GetDomainNote { .. }
            | UiCommand::SaveDomainNote { .. }
            | UiCommand::GetSiteScriptlets { .. }
            | UiCommand::SaveSiteScriptlets { .. }
            | UiCommand::ListNotes
            | UiCommand::ReadNoteFile { .. }
            | UiCommand::SaveNoteFile { .. }
            | UiCommand::CreateNoteFile { .. }
            | UiCommand::RenameNoteFile { .. }
            | UiCommand::DeleteNoteFile { .. }
            | UiCommand::PickNotesDir
            | UiCommand::OpenNotesDir
    )
}

pub fn is_valid_domain_key(domain: &str) -> bool {
    let trimmed = domain.trim();
    if trimmed.is_empty() || trimmed.len() > 253 {
        return false;
    }
    if trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.starts_with('-')
        || trimmed.ends_with('-')
        || trimmed.contains("..")
    {
        return false;
    }
    trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

pub fn is_valid_ring_mode(mode: &str) -> bool {
    matches!(mode.trim(), "auto" | "pro" | "accent" | "none")
}

pub fn is_valid_email(email: &str) -> bool {
    let trimmed = email.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.len() > 254 || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

pub fn is_valid_account_provider(provider: &str) -> bool {
    matches!(provider.trim(), "gmail" | "outlook" | "proton" | "custom")
}

pub fn is_valid_https_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return false;
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    !host.is_empty() && !host.starts_with(':')
}

pub fn is_valid_settings_section(section: &str) -> bool {
    matches!(
        section.trim(),
        "appearance" | "browsing" | "ai" | "profile" | "history" | "passwords" | "security" | "updates"
    )
}

pub fn is_valid_local_ai_endpoint(raw: &str) -> bool {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 256 {
        return false;
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://") else {
        return false;
    };
    if rest.contains(['@', '?', '#', '/']) {
        return false;
    }
    if let Some(port_str) = rest.strip_prefix("127.0.0.1:") {
        return port_str.parse::<u16>().is_ok_and(|p| p >= 1);
    }
    if rest == "127.0.0.1" || rest == "localhost" || rest == "[::1]" {
        return true;
    }
    if let Some(port_str) = rest.strip_prefix("localhost:") {
        return port_str.parse::<u16>().is_ok_and(|p| p >= 1);
    }
    if let Some(port_str) = rest.strip_prefix("[::1]:") {
        return port_str.parse::<u16>().is_ok_and(|p| p >= 1);
    }
    false
}

pub fn sanitize_extracted_context(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

pub const MIN_ZOOM_FACTOR: f64 = 0.25;
pub const MAX_ZOOM_FACTOR: f64 = 5.0;

pub fn validate_zoom_factor(factor: f64) -> f64 {
    if !factor.is_finite() {
        return 1.0;
    }
    factor.clamp(MIN_ZOOM_FACTOR, MAX_ZOOM_FACTOR)
}

pub fn is_valid_custom_search_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || !trimmed.contains("%s") {
        return false;
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let test_url = trimmed.replace("%s", "test");
    is_valid_https_url(&test_url)
}

const ALLOWED_LOCAL_EXTENSIONS: &[&str] = &[".pdf", ".html", ".htm", ".svg", ".webp"];

fn percent_encode_file_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'/' | b':' | b'-' | b'_' | b'.' | b'~')
        {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn parse_launch_target(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.chars().any(|c| c.is_control())
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        if trimmed.chars().any(|c| c.is_whitespace()) {
            return None;
        }
        let after_scheme = trimmed.split_once("://").map(|(_, rest)| rest).unwrap_or("");
        let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.starts_with(':') {
            return None;
        }
        return Some(trimmed.to_string());
    }
    if is_allowed_local_file_url(&lower) {
        return Some(trimmed.to_string());
    }
    if lower.contains("://")
        || lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("about:")
    {
        return None;
    }
    if is_dangerous_download(&lower) {
        return None;
    }
    if !ALLOWED_LOCAL_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        return None;
    }
    let path = std::path::Path::new(trimmed);
    if !path.is_file() {
        return None;
    }
    let abs = std::fs::canonicalize(path).ok()?;
    let mut normalized = abs.to_string_lossy().replace('\\', "/");
    if let Some(stripped) = normalized.strip_prefix("//?/") {
        normalized = stripped.to_string();
    }
    let encoded = percent_encode_file_path(&normalized);
    let prefix = if encoded.starts_with('/') {
        "file://"
    } else {
        "file:///"
    };
    Some(format!("{prefix}{encoded}"))
}

pub fn build_linked_account_url(account: &crate::ipc::LinkedAccount) -> Option<String> {
    let provider = account.provider.trim().to_ascii_lowercase();
    match provider.as_str() {
        "gmail" => {
            let email = account.email.trim();
            let continue_url = match account.google_slot {
                Some(slot) => format!("https://mail.google.com/mail/u/{slot}/"),
                None => "https://mail.google.com/mail/".to_string(),
            };
            if is_valid_email(email) && !email.is_empty() {
                Some(format!(
                    "https://accounts.google.com/AccountChooser?Email={}&continue={}",
                    encode_blocked_url_query(email),
                    encode_blocked_url_query(&continue_url),
                ))
            } else {
                Some(continue_url)
            }
        }
        "outlook" => {
            let email = account.email.trim();
            if is_valid_email(email) && !email.is_empty() {
                Some(format!(
                    "https://outlook.live.com/mail/0/?login_hint={}",
                    encode_blocked_url_query(email),
                ))
            } else {
                Some("https://outlook.live.com/mail/".to_string())
            }
        }
        "proton" => Some("https://mail.proton.me/".to_string()),
        "custom" => {
            let custom = account.custom_url.trim();
            if is_valid_https_url(custom) {
                Some(custom.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn is_allowed_peek_url(url: &str) -> bool {
    if url.is_empty() || url.len() > 2048 {
        return false;
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    !host.is_empty() && !host.starts_with(':')
}

pub const MAX_SNAPSHOT_NAME_CHARS: usize = 60;

pub fn is_allowed_snapshot_url(url: &str) -> bool {
    if url.is_empty() || url.len() > 2048 {
        return false;
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    {
        return !rest.is_empty() && !rest.starts_with('/');
    }
    if lower == "app://newtab"
        || lower.starts_with("app://newtab/")
        || lower.starts_with("app://newtab?")
        || lower.starts_with("app://newtab#")
    {
        return true;
    }
    if lower == "app://settings"
        || lower.starts_with("app://settings/")
        || lower.starts_with("app://settings?")
        || lower.starts_with("app://settings#")
    {
        return true;
    }
    false
}

pub fn sanitize_snapshot_name(raw: Option<&str>, fallback_index: usize) -> String {
    let cleaned: String = raw
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_SNAPSHOT_NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        format!("Workspace {fallback_index}")
    } else {
        trimmed.to_string()
    }
}

pub fn is_privileged_tab_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let base = lower.split(['?', '#']).next().unwrap_or(&lower);
    matches!(
        base,
        "app://settings"
            | "app://settings/"
            | "app://newtab"
            | "app://newtab/"
            | "app://unsafe-warning"
            | "app://unsafe-warning/"
            | "app://downloads"
            | "app://downloads/"
            | "http://app.localhost/settings"
            | "http://app.localhost/settings/"
            | "http://app.localhost/newtab"
            | "http://app.localhost/newtab/"
            | "http://app.localhost/unsafe-warning"
            | "http://app.localhost/unsafe-warning/"
            | "http://app.localhost/downloads"
            | "http://app.localhost/downloads/"
    )
}

pub fn is_command_allowed_from_origin(
    source: WebViewSource,
    tab_url: Option<&str>,
    command: &UiCommand,
) -> bool {
    match source {
        WebViewSource::ChromeUi | WebViewSource::AddonsPanel => true,
        WebViewSource::Tab(_) => {
            if tab_url.map(is_privileged_tab_url).unwrap_or(false) {
                return true;
            }
            if is_privileged_command(command) {
                return false;
            }
            matches!(
                command,
                UiCommand::NewTab { .. }
                    | UiCommand::SaveZappedElement { .. }
                    | UiCommand::CancelElementZapper
                    | UiCommand::CloseTab { .. }
                    | UiCommand::Reload
                    | UiCommand::HardReload
                    | UiCommand::StopLoading
                    | UiCommand::Back
                    | UiCommand::Forward
                    | UiCommand::ReopenClosedTab
                    | UiCommand::Shortcut { .. }
                    | UiCommand::SetZoom { .. }
                    | UiCommand::ResetZoom
                    | UiCommand::SetGmValue { .. }
                    | UiCommand::SplitTab { .. }
                    | UiCommand::ExitSplit
                    | UiCommand::UntileTab { .. }
                    | UiCommand::SetSplitRatio { .. }
                    | UiCommand::TileAttachTab { .. }
                    | UiCommand::TileGrid2x2
                    | UiCommand::NewIncognitoWindow
                    | UiCommand::ToggleDevTools
                    | UiCommand::ToggleAlwaysOnTop
                    | UiCommand::ToggleBookmarksBar
                    | UiCommand::OpenResourceMonitor
                    | UiCommand::CopyCleanUrl
                    | UiCommand::Navigate { .. }
                    | UiCommand::ExitReaderMode { .. }
            ) || matches!(command, UiCommand::OpenPeek { url } if is_allowed_peek_url(url))
        }
    }
}

pub fn should_accept_reader_exit(
    expected_token: Option<&str>,
    provided_token: &str,
    is_active_tab: bool,
) -> bool {
    if !is_active_tab || provided_token.is_empty() {
        return false;
    }
    expected_token.is_some_and(|expected| !expected.is_empty() && expected == provided_token)
}

// --- Limpieza de parámetros de rastreo en URLs ---

pub fn strip_tracking_params(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || is_internal_app_url(trimmed) {
        return trimmed.to_string();
    }
    let (without_fragment, fragment) = match trimmed.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (trimmed, None),
    };
    let (base, query) = match without_fragment.split_once('?') {
        Some((b, q)) => (b, q),
        None => return trimmed.to_string(),
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            if pair.is_empty() {
                return false;
            }
            let key = pair
                .split_once('=')
                .map(|(k, _)| k)
                .unwrap_or(pair)
                .to_ascii_lowercase();
            !(key.starts_with("utm_")
                || key == "fbclid"
                || key == "gclid"
                || key == "si"
                || key == "ref_src")
        })
        .collect();

    let mut result = String::with_capacity(trimmed.len());
    result.push_str(base);
    if !kept.is_empty() {
        result.push('?');
        result.push_str(&kept.join("&"));
    }
    if let Some(frag) = fragment {
        result.push('#');
        result.push_str(frag);
    }
    result
}

// --- Validación de descargas y argumentos WebView2 ---

pub fn is_dangerous_download(name_or_path: &str) -> bool {
    let lower = name_or_path.trim().to_ascii_lowercase();
    DANGEROUS_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
}

pub fn build_webview2_args(
    existing: Option<String>,
    hardware_acceleration: bool,
    webrtc_protection: bool,
    smartscreen_enabled: bool,
) -> String {
    let mut parts = Vec::new();
    let mut disable_features: Vec<String> = Vec::new();
    let mut push_disable = |feat: &str| {
        let trimmed = feat.trim();
        if !trimmed.is_empty() && !disable_features.iter().any(|f| f == trimmed) {
            disable_features.push(trimmed.to_string());
        }
    };

    if let Some(prev) = existing {
        for token in prev.split_whitespace() {
            if let Some(rest) = token.strip_prefix("--disable-features=") {
                for feat in rest.split(',') {
                    push_disable(feat);
                }
            } else {
                parts.push(token.to_string());
            }
        }
    }

    for feat in [
        "OptimizationHints",
        "OptimizationGuideModelDownloading",
        "MediaRouter",
        "DialMediaRouteProvider",
        "UseEcoQoSForBackgroundProcess",
        "HardwareSecureDecryption",
    ] {
        push_disable(feat);
    }

    if !smartscreen_enabled {
        push_disable("msSmartScreen");
    }

    parts.push(format!("--disable-features={}", disable_features.join(",")));
    parts.push("--enable-features=msPlayReady,PlatformHEVCDecoderSupport".to_string());
    parts.push("--enable-blink-features=AudioVideoTracks,PaymentRequest".to_string());
    parts.push("--disable-background-networking".to_string());
    parts.push("--no-pings".to_string());
    if hardware_acceleration {
        parts.push("--enable-gpu-rasterization".to_string());
        parts.push("--enable-zero-copy".to_string());
        parts.push("--use-angle=d3d11".to_string());
    } else {
        parts.push("--disable-gpu".to_string());
        parts.push("--disable-gpu-compositing".to_string());
    }
    if webrtc_protection {
        parts.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_string());
    }
    parts.join(" ")
}

#[cfg(target_os = "windows")]
pub fn build_windows_browser_args(
    existing: Option<String>,
    hardware_acceleration: bool,
    webrtc_ip_protection: bool,
    smartscreen_enabled: bool,
) -> Option<String> {
    Some(build_webview2_args(
        existing,
        hardware_acceleration,
        webrtc_ip_protection,
        smartscreen_enabled,
    ))
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
pub fn build_windows_browser_args(
    existing: Option<String>,
    hardware_acceleration: bool,
    webrtc_ip_protection: bool,
    smartscreen_enabled: bool,
) -> Option<String> {
    Some(build_webview2_args(
        existing,
        hardware_acceleration,
        webrtc_ip_protection,
        smartscreen_enabled,
    ))
}

// --- Pantalla interna de advertencia phishing / malware ---

pub fn encode_blocked_url_query(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for byte in url.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn blocked_page_html(raw_url: &str) -> String {
    let escaped = escape_html(raw_url);
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8" />
<title>Blocked Site — NavIto</title>
<style>
  * {{ box-sizing: border-box; margin: 0; padding: 0; }}
  body {{
    min-height: 100vh;
    display: grid;
    place-items: center;
    background: radial-gradient(circle at 50% 20%, rgba(225, 29, 72, 0.16), transparent 45%), #0f1117;
    color: #f3f5fa;
    font-family: "Segoe UI Variable", system-ui, sans-serif;
    padding: 24px;
  }}
  .card {{
    max-width: 520px;
    width: 100%;
    padding: 28px 32px;
    border-radius: 16px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(244, 63, 94, 0.38);
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.45);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }}
  h1 {{ font-size: 20px; color: #fda4af; }}
  p {{ font-size: 13.5px; line-height: 1.5; color: #cbd5e1; }}
  .url {{
    padding: 8px 12px;
    border-radius: 8px;
    background: rgba(0, 0, 0, 0.35);
    font-family: ui-monospace, Consolas, monospace;
    font-size: 12px;
    color: #fecdd3;
    word-break: break-all;
  }}
  button {{
    align-self: flex-start;
    margin-top: 6px;
    height: 36px;
    padding: 0 18px;
    border: none;
    border-radius: 10px;
    background: #8ab4f8;
    color: #0f1117;
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }}
  button:hover {{ filter: brightness(1.08); }}
</style>
</head>
<body>
  <main class="card">
    <h1>Dangerous site blocked</h1>
    <p>NavIto stopped this navigation because the domain matches known phishing or malware lists.</p>
    <div class="url">{escaped}</div>
    <button type="button" onclick="window.ipc && window.ipc.postMessage(JSON.stringify({{type:'Navigate',url:'app://newtab'}}))">Go back to safety</button>
  </main>
</body>
</html>"#
    )
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

// --- Pruebas unitarias de seguridad ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_private_and_local_hosts() {
        assert!(is_local_host("localhost"));
        assert!(is_local_host("api.localhost"));
        assert!(is_local_host("127.0.0.1"));
        assert!(is_local_host("10.20.30.40"));
        assert!(is_local_host("172.16.0.5"));
        assert!(is_local_host("172.31.255.254"));
        assert!(is_local_host("192.168.1.1"));
        assert!(is_local_host("169.254.10.2"));
        assert!(is_local_host("0.0.0.0"));
        assert!(is_local_host("::1"));
        assert!(!is_local_host("172.32.0.1"));
        assert!(!is_local_host("8.8.8.8"));
        assert!(!is_local_host("github.com"));
    }

    #[test]
    fn blocks_local_network_scan_from_public_origins_only() {
        assert!(should_block_local_scan(
            "http://192.168.1.1/status",
            "https://evil.example.com",
            true
        ));
        assert!(should_block_local_scan(
            "ws://127.0.0.1:9222/devtools",
            "https://tracker.example",
            true
        ));
        assert!(!should_block_local_scan(
            "http://127.0.0.1:3000/api",
            "http://localhost:3000",
            true
        ));
        assert!(!should_block_local_scan(
            "http://192.168.1.1/status",
            "https://evil.example.com",
            false
        ));
    }

    #[test]
    fn filters_ipc_commands_by_origin() {
        let reveal = UiCommand::RevealPassword { id: 1 };
        let clear = UiCommand::ClearBrowsingData {
            cache: true,
            cookies: true,
            history: true,
        };
        let reload = UiCommand::Reload;
        assert!(is_command_allowed_from_origin(
            WebViewSource::ChromeUi,
            None,
            &reveal
        ));
        assert!(is_command_allowed_from_origin(
            WebViewSource::Tab(1),
            Some("app://settings"),
            &reveal
        ));
        assert!(!is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://example.com"),
            &reveal
        ));
        assert!(!is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://example.com"),
            &clear
        ));
        assert!(is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://example.com"),
            &reload
        ));
    }

    #[test]
    fn enforces_protocol_whitelist_and_https_upgrade() {
        assert!(is_allowed_navigation_scheme("https://example.com"));
        assert!(is_allowed_navigation_scheme("http://localhost:8080"));
        assert!(is_allowed_navigation_scheme("app://newtab"));
        assert!(is_allowed_navigation_scheme("about:blank"));
        assert!(is_allowed_navigation_scheme("about:srcdoc"));
        assert!(is_allowed_navigation_scheme("data:text/html,<p>ok</p>"));
        assert!(is_allowed_navigation_scheme("blob:https://example.com/1"));
        assert!(!is_allowed_navigation_scheme("file:///C:/Windows/System32"));
        assert!(!is_allowed_navigation_scheme("javascript:alert(1)"));
        assert!(!is_allowed_navigation_scheme("ms-msdt:/id"));
        assert!(!is_allowed_navigation_scheme("ms-settings:privacy"));
        assert_eq!(
            upgrade_to_https_if_needed("http://example.com/a", true),
            Some("https://example.com/a".to_string())
        );
        assert_eq!(
            upgrade_to_https_if_needed("http://192.168.1.10/admin", true),
            None
        );
        assert_eq!(
            upgrade_to_https_if_needed("http://localhost:3000", true),
            None
        );
    }

    #[test]
    fn flags_dangerous_downloads_and_webrtc_args() {
        assert!(is_dangerous_download("setup.EXE"));
        assert!(is_dangerous_download("script.ps1"));
        assert!(!is_dangerous_download("report.pdf"));
        let args = build_windows_browser_args(
            Some("--load-extension=foo --disable-features=CustomFlag,UseEcoQoSForBackgroundProcess".to_string()),
            true,
            true,
            false,
        )
        .unwrap();
        assert!(args.contains("msSmartScreen"));
        assert!(args.contains("--load-extension=foo"));
        assert!(args.contains("--force-webrtc-ip-handling-policy=disable_non_proxied_udp"));
        assert_eq!(args.matches("--disable-features=").count(), 1);
        assert!(args.contains("CustomFlag"));
        assert!(args.contains("OptimizationGuideModelDownloading"));
        assert!(args.contains("UseEcoQoSForBackgroundProcess"));
        assert!(args.contains("HardwareSecureDecryption"));
        assert_eq!(args.matches("UseEcoQoSForBackgroundProcess").count(), 1);
        let enable_part = args
            .split_whitespace()
            .find(|t| t.starts_with("--enable-features="))
            .unwrap();
        assert_eq!(enable_part, "--enable-features=msPlayReady,PlatformHEVCDecoderSupport");
        assert!(!enable_part.contains("HardwareSecureDecryption"));
        assert!(args.contains("--enable-blink-features=AudioVideoTracks,PaymentRequest"));
        assert!(args.contains("--enable-gpu-rasterization"));
        assert!(args.contains("--enable-zero-copy"));
        assert!(args.contains("--use-angle=d3d11"));
        assert!(!args.contains("--disable-gpu"));
        assert!(!args.contains("--disable-accelerated-video-decode"));
        assert!(args.contains("--disable-background-networking"));
        assert!(args.contains("--no-pings"));

        let sw_args = build_webview2_args(None, false, false, true);
        assert!(!sw_args.contains("msSmartScreen"));
        assert!(sw_args.contains("--disable-gpu"));
        assert!(sw_args.contains("--disable-gpu-compositing"));
        assert!(sw_args.contains("MediaRouter"));
        assert!(!sw_args.contains("--enable-gpu-rasterization"));
        assert!(!sw_args.contains("--force-webrtc-ip-handling-policy="));
    }

    #[test]
    fn manages_session_and_sqlite_security_exceptions() {
        let storage = Storage::open_in_memory().unwrap();
        let manager = SecurityExceptions::load(&storage);

        assert!(!manager.is_host_allowed("nas.example.com", UnsafeExceptionKind::Http));
        manager.allow_host(
            &storage,
            "nas.example.com",
            UnsafeExceptionKind::Http,
            false,
        );
        assert!(manager.is_host_allowed("nas.example.com", UnsafeExceptionKind::Http));
        assert!(storage.list_security_exceptions().unwrap().is_empty());

        manager.allow_host(
            &storage,
            "homelab.internal",
            UnsafeExceptionKind::InvalidCert,
            true,
        );
        let reloaded = SecurityExceptions::load(&storage);
        assert!(reloaded.is_host_allowed("homelab.internal", UnsafeExceptionKind::InvalidCert));
        assert!(!reloaded.is_host_allowed("nas.example.com", UnsafeExceptionKind::Http));

        reloaded.revoke_host(&storage, "homelab.internal");
        assert!(!reloaded.is_host_allowed("homelab.internal", UnsafeExceptionKind::InvalidCert));
        assert!(storage.list_security_exceptions().unwrap().is_empty());
    }

    #[test]
    fn restricts_allow_unsafe_host_to_privileged_origins() {
        let cmd = UiCommand::AllowUnsafeHost {
            host: "example.com".to_string(),
            target_url: "http://example.com".to_string(),
            kind: UnsafeExceptionKind::Http,
            remember: true,
        };
        assert!(is_command_allowed_from_origin(
            WebViewSource::Tab(1),
            Some("app://unsafe-warning?reason=http"),
            &cmd
        ));
        assert!(!is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://evil.example"),
            &cmd
        ));
    }

    #[test]
    fn restricts_eco_and_terminate_commands_to_privileged_origins() {
        let eco = UiCommand::ToggleEcoMode;
        let kill = UiCommand::TerminateProcess { pid: 1234 };
        assert!(is_privileged_command(&eco));
        assert!(is_privileged_command(&kill));
        assert!(is_command_allowed_from_origin(
            WebViewSource::ChromeUi,
            None,
            &eco
        ));
        assert!(is_command_allowed_from_origin(
            WebViewSource::ChromeUi,
            None,
            &kill
        ));
        assert!(is_command_allowed_from_origin(
            WebViewSource::Tab(1),
            Some("app://settings"),
            &eco
        ));
        assert!(!is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://example.com"),
            &eco
        ));
        assert!(!is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://example.com"),
            &kill
        ));
    }

    #[test]
    fn strips_tracking_params_and_preserves_query_and_fragment() {
        assert_eq!(
            strip_tracking_params(
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ&si=abc123&t=42s#comments"
            ),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s#comments"
        );
        assert_eq!(
            strip_tracking_params(
                "https://example.com/article?utm_source=x&UTM_CAMPAIGN=y&fbclid=1&gclid=2&ref_src=tw"
            ),
            "https://example.com/article"
        );
        assert_eq!(
            strip_tracking_params("https://example.com/?si=xyz#top"),
            "https://example.com/#top"
        );
        assert_eq!(
            strip_tracking_params("https://example.com/search?q=rust&utm=keep&id=7"),
            "https://example.com/search?q=rust&utm=keep&id=7"
        );
        assert_eq!(
            strip_tracking_params("https://example.com/plain#section"),
            "https://example.com/plain#section"
        );
        assert_eq!(strip_tracking_params("app://newtab"), "app://newtab");
    }

    #[test]
    fn restricts_set_backdrop_mode_to_privileged_origins() {
        let cmd = UiCommand::SetBackdropMode {
            mode: crate::ipc::BackdropMode::PureTransparent,
        };
        assert!(is_privileged_command(&cmd));
        assert!(is_command_allowed_from_origin(
            WebViewSource::ChromeUi,
            None,
            &cmd
        ));
        assert!(is_command_allowed_from_origin(
            WebViewSource::Tab(1),
            Some("app://settings"),
            &cmd
        ));
        assert!(!is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://example.com"),
            &cmd
        ));
    }

    #[test]
    fn restricts_open_windows_transparency_settings_to_privileged_origins() {
        let cmd = UiCommand::OpenWindowsTransparencySettings;
        assert!(is_privileged_command(&cmd));
        assert!(is_command_allowed_from_origin(
            WebViewSource::ChromeUi,
            None,
            &cmd
        ));
        assert!(is_command_allowed_from_origin(
            WebViewSource::Tab(1),
            Some("app://settings"),
            &cmd
        ));
        assert!(!is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://example.com"),
            &cmd
        ));
    }

    #[test]
    fn restricts_reader_new_window_and_overlay_rects_to_privileged_origins() {
        let cases = [
            UiCommand::ToggleReaderMode,
            UiCommand::NewWindow,
            UiCommand::SetChromeOverlayRects {
                rects: vec![crate::ipc::OverlayRect {
                    x: 10.0,
                    y: 84.0,
                    width: 248.0,
                    height: 360.0,
                }],
            },
        ];
        for cmd in &cases {
            assert!(is_privileged_command(cmd));
            assert!(is_command_allowed_from_origin(
                WebViewSource::ChromeUi,
                None,
                cmd
            ));
            assert!(!is_command_allowed_from_origin(
                WebViewSource::Tab(2),
                Some("https://example.com"),
                cmd
            ));
        }
    }

    #[test]
    fn validates_exit_reader_mode_token_and_active_tab() {
        let exit_cmd = UiCommand::ExitReaderMode {
            token: "tok-abc".to_string(),
        };
        assert!(!is_privileged_command(&exit_cmd));
        assert!(is_command_allowed_from_origin(
            WebViewSource::Tab(5),
            Some("https://example.com/article"),
            &exit_cmd
        ));
        assert!(should_accept_reader_exit(Some("tok-abc"), "tok-abc", true));
        assert!(!should_accept_reader_exit(Some("tok-abc"), "wrong", true));
        assert!(!should_accept_reader_exit(Some("tok-abc"), "", true));
        assert!(!should_accept_reader_exit(None, "tok-abc", true));
        assert!(!should_accept_reader_exit(
            Some("tok-abc"),
            "tok-abc",
            false
        ));
    }

    #[test]
    fn restricts_import_and_download_drag_to_privileged_origins() {
        let cases = [
            UiCommand::ImportBookmarksHtml,
            UiCommand::ImportPasswordsCsv,
            UiCommand::StartDownloadDrag { download_id: 42 },
        ];
        for cmd in &cases {
            assert!(is_privileged_command(cmd));
            assert!(is_command_allowed_from_origin(
                WebViewSource::ChromeUi,
                None,
                cmd
            ));
            assert!(is_command_allowed_from_origin(
                WebViewSource::AddonsPanel,
                None,
                cmd
            ));
            assert!(is_command_allowed_from_origin(
                WebViewSource::Tab(1),
                Some("app://settings"),
                cmd
            ));
            assert!(!is_command_allowed_from_origin(
                WebViewSource::Tab(2),
                Some("https://example.com"),
                cmd
            ));
        }
    }

    #[test]
    fn restricts_workspace_snapshot_commands_to_privileged_origins() {
        let cases = [
            UiCommand::ListWorkspaceSnapshots,
            UiCommand::SaveWorkspaceSnapshot {
                name: Some("Work".to_string()),
            },
            UiCommand::RestoreWorkspaceSnapshot {
                id: "ws-1".to_string(),
            },
            UiCommand::DeleteWorkspaceSnapshot {
                id: "ws-1".to_string(),
            },
            UiCommand::FocusActiveTab,
        ];
        for cmd in &cases {
            assert!(is_privileged_command(cmd));
            assert!(is_command_allowed_from_origin(
                WebViewSource::ChromeUi,
                None,
                cmd
            ));
            assert!(is_command_allowed_from_origin(
                WebViewSource::Tab(1),
                Some("app://settings"),
                cmd
            ));
            assert!(!is_command_allowed_from_origin(
                WebViewSource::Tab(2),
                Some("https://example.com"),
                cmd
            ));
        }
    }

    #[test]
    fn validates_allowed_snapshot_urls() {
        assert!(is_allowed_snapshot_url("https://example.com"));
        assert!(is_allowed_snapshot_url("HTTP://localhost:3000/test"));
        assert!(is_allowed_snapshot_url("app://newtab"));
        assert!(is_allowed_snapshot_url("app://newtab/"));
        assert!(is_allowed_snapshot_url("app://newtab?foo=1"));
        assert!(is_allowed_snapshot_url("app://settings#privacy"));
        assert!(is_allowed_snapshot_url("APP://SETTINGS"));

        assert!(!is_allowed_snapshot_url(""));
        assert!(!is_allowed_snapshot_url("https://"));
        assert!(!is_allowed_snapshot_url("http:///no-host"));
        assert!(!is_allowed_snapshot_url("https://example.com/a b"));
        assert!(!is_allowed_snapshot_url("https://example.com/\n"));
        assert!(!is_allowed_snapshot_url("javascript:alert(1)"));
        assert!(!is_allowed_snapshot_url("data:text/html,<script>1</script>"));
        assert!(!is_allowed_snapshot_url("file:///C:/Windows/win.ini"));
        assert!(!is_allowed_snapshot_url("chrome://settings"));
        assert!(!is_allowed_snapshot_url("edge://flags"));
        assert!(!is_allowed_snapshot_url("about:blank"));
        assert!(!is_allowed_snapshot_url("app://newtab-evil"));
        assert!(!is_allowed_snapshot_url("app://settings2"));
        assert!(!is_allowed_snapshot_url("app://blocked?url=x"));
    }

    #[test]
    fn sanitizes_snapshot_names() {
        assert_eq!(sanitize_snapshot_name(None, 3), "Workspace 3");
        assert_eq!(sanitize_snapshot_name(Some("   "), 2), "Workspace 2");
        assert_eq!(sanitize_snapshot_name(Some("\n\t\r"), 1), "Workspace 1");
        assert_eq!(
            sanitize_snapshot_name(Some("  Dev\u{0007} Split  "), 4),
            "Dev Split"
        );
        let long = "a".repeat(120);
        assert_eq!(sanitize_snapshot_name(Some(&long), 1).chars().count(), 60);
    }

    #[test]
    fn validates_peek_urls_and_origin_permissions() {
        assert!(is_allowed_peek_url("https://example.com"));
        assert!(is_allowed_peek_url("HTTP://example.com:8080/path?q=1#top"));
        assert!(!is_allowed_peek_url(""));
        assert!(!is_allowed_peek_url("https://"));
        assert!(!is_allowed_peek_url("http:///no-host"));
        assert!(!is_allowed_peek_url("https://:443/path"));
        assert!(!is_allowed_peek_url("https://example.com/a b"));
        assert!(!is_allowed_peek_url("app://newtab"));
        assert!(!is_allowed_peek_url("javascript:alert(1)"));
        assert!(!is_allowed_peek_url("data:text/html,<p>x</p>"));
        assert!(!is_allowed_peek_url("file:///C:/Windows/win.ini"));
        assert!(!is_allowed_peek_url("about:blank"));
        assert!(!is_allowed_peek_url("blob:https://example.com/id"));

        let ok_open = UiCommand::OpenPeek {
            url: "https://rust-lang.org".to_string(),
        };
        assert!(!is_privileged_command(&ok_open));
        assert!(is_command_allowed_from_origin(
            WebViewSource::Tab(2),
            Some("https://example.com"),
            &ok_open
        ));

        for bad_url in [
            "app://settings",
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///C:/test.txt",
        ] {
            let cmd = UiCommand::OpenPeek {
                url: bad_url.to_string(),
            };
            assert!(!is_command_allowed_from_origin(
                WebViewSource::Tab(2),
                Some("https://example.com"),
                &cmd
            ));
        }

        let privileged = [
            UiCommand::ClosePeek,
            UiCommand::PromotePeekToTab,
            UiCommand::PromotePeekToSplit,
            UiCommand::CopyPeekCleanUrl,
            UiCommand::CaptureScreenshot,
            UiCommand::CopyPendingScreenshot,
            UiCommand::SavePendingScreenshot,
            UiCommand::DismissPendingScreenshot,
        ];
        for cmd in &privileged {
            assert!(is_privileged_command(cmd));
            assert!(is_command_allowed_from_origin(
                WebViewSource::ChromeUi,
                None,
                cmd
            ));
            assert!(!is_command_allowed_from_origin(
                WebViewSource::Tab(2),
                Some("https://example.com"),
                cmd
            ));
        }
    }

    #[test]
    fn restricts_profile_and_google_commands_to_privileged_origins() {
        let privileged = [
            UiCommand::GetProfileState,
            UiCommand::UpdateProfile {
                display_name: "Nel".to_string(),
                primary_email: "nel@example.com".to_string(),
                ring_mode: "auto".to_string(),
            },
            UiCommand::PickLocalAvatar,
            UiCommand::UpsertLinkedAccount {
                account: crate::ipc::LinkedAccount {
                    id: "a1".to_string(),
                    label: "Main".to_string(),
                    email: "nel@gmail.com".to_string(),
                    provider: "gmail".to_string(),
                    google_slot: Some(0),
                    custom_url: String::new(),
                    is_primary: true,
                    sort_order: 0,
                },
            },
            UiCommand::DeleteLinkedAccount {
                id: "a1".to_string(),
            },
            UiCommand::OpenLinkedAccount {
                id: "a1".to_string(),
            },
            UiCommand::SaveGoogleOAuthConfig {
                client_id: "id".to_string(),
                client_secret: "secret".to_string(),
            },
            UiCommand::SignInGoogle,
            UiCommand::SignOutGoogle,
            UiCommand::SyncNowGoogle,
            UiCommand::OpenSettingsSection {
                section: "profile".to_string(),
            },
        ];
        for cmd in &privileged {
            assert!(is_privileged_command(cmd));
            assert!(is_command_allowed_from_origin(
                WebViewSource::ChromeUi,
                None,
                cmd
            ));
            assert!(is_command_allowed_from_origin(
                WebViewSource::Tab(1),
                Some("app://settings"),
                cmd
            ));
            assert!(!is_command_allowed_from_origin(
                WebViewSource::Tab(2),
                Some("https://evil.example"),
                cmd
            ));
        }
    }

    #[test]
    fn validates_profile_fields_and_builds_account_urls() {
        assert!(is_valid_ring_mode("auto"));
        assert!(is_valid_ring_mode("pro"));
        assert!(is_valid_ring_mode("accent"));
        assert!(is_valid_ring_mode("none"));
        assert!(!is_valid_ring_mode("rainbow"));

        assert!(is_valid_email(""));
        assert!(is_valid_email("nel@example.com"));
        assert!(!is_valid_email("not-an-email"));
        assert!(!is_valid_email("bad@domain"));
        assert!(!is_valid_email("a b@example.com"));

        assert!(is_valid_account_provider("gmail"));
        assert!(is_valid_account_provider("outlook"));
        assert!(is_valid_account_provider("proton"));
        assert!(is_valid_account_provider("custom"));
        assert!(!is_valid_account_provider("yahoo"));

        assert!(is_valid_https_url("https://mail.example.com/inbox"));
        assert!(!is_valid_https_url("http://mail.example.com"));
        assert!(!is_valid_https_url("javascript:alert(1)"));
        assert!(!is_valid_https_url("https://"));

        assert!(is_valid_settings_section("profile"));
        assert!(is_valid_settings_section("ai"));
        assert!(is_valid_settings_section("passwords"));
        assert!(!is_valid_settings_section("admin"));

        let gmail = crate::ipc::LinkedAccount {
            id: "g1".to_string(),
            label: "Work".to_string(),
            email: "work+1@gmail.com".to_string(),
            provider: "gmail".to_string(),
            google_slot: Some(2),
            custom_url: String::new(),
            is_primary: false,
            sort_order: 0,
        };
        let url = build_linked_account_url(&gmail).unwrap();
        assert!(url.starts_with("https://accounts.google.com/AccountChooser?Email=work%2B1%40gmail.com&continue="));
        assert!(url.contains("%2Fmail%2Fu%2F2%2F"));

        let outlook = crate::ipc::LinkedAccount {
            provider: "outlook".to_string(),
            email: "me@outlook.com".to_string(),
            ..gmail.clone()
        };
        assert_eq!(
            build_linked_account_url(&outlook).unwrap(),
            "https://outlook.live.com/mail/0/?login_hint=me%40outlook.com"
        );

        let proton = crate::ipc::LinkedAccount {
            provider: "proton".to_string(),
            ..gmail.clone()
        };
        assert_eq!(
            build_linked_account_url(&proton).unwrap(),
            "https://mail.proton.me/"
        );

        let custom_bad = crate::ipc::LinkedAccount {
            provider: "custom".to_string(),
            custom_url: "http://insecure.example".to_string(),
            ..gmail.clone()
        };
        assert!(build_linked_account_url(&custom_bad).is_none());

        let custom_ok = crate::ipc::LinkedAccount {
            provider: "custom".to_string(),
            custom_url: "https://webmail.example.com/".to_string(),
            ..gmail
        };
        assert_eq!(
            build_linked_account_url(&custom_ok).unwrap(),
            "https://webmail.example.com/"
        );
    }

    #[test]
    fn restricts_vault_auth_and_autofill_commands_to_privileged_origins() {
        let cases = [
            UiCommand::AutofillPassword {
                origin: "https://example.com".to_string(),
                username: "nel".to_string(),
            },
            UiCommand::GetVaultAuthState,
            UiCommand::LockVaultNow,
            UiCommand::SetRequireOsAuth { enabled: false },
            UiCommand::ExportPasswordsCsv,
            UiCommand::UpdatePassword {
                id: 1,
                origin: "https://example.com".to_string(),
                username: "nel".to_string(),
                password: "secret".to_string(),
            },
            UiCommand::CleanPasswordVault,
            UiCommand::ExportBookmarksHtml,
        ];
        for cmd in &cases {
            assert!(is_privileged_command(cmd));
            assert!(is_command_allowed_from_origin(
                WebViewSource::ChromeUi,
                None,
                cmd
            ));
            assert!(is_command_allowed_from_origin(
                WebViewSource::Tab(1),
                Some("app://settings"),
                cmd
            ));
            assert!(!is_command_allowed_from_origin(
                WebViewSource::Tab(2),
                Some("https://evil.example"),
                cmd
            ));
        }
    }

    #[test]
    fn restricts_knowledge_and_scriptlet_commands_to_privileged_origins() {
        let cases = [
            UiCommand::SearchHistoryFts {
                query: "rust".to_string(),
                limit: Some(10),
            },
            UiCommand::GetDomainNote {
                domain: "github.com".to_string(),
            },
            UiCommand::SaveDomainNote {
                domain: "github.com".to_string(),
                content: "note".to_string(),
            },
            UiCommand::GetSiteScriptlets {
                domain: "youtube.com".to_string(),
            },
            UiCommand::SaveSiteScriptlets {
                config: crate::ipc::SiteScriptlets {
                    domain: "youtube.com".to_string(),
                    hide_shorts: true,
                    force_dark: false,
                    clean_mode: false,
                    custom_css: String::new(),
                },
            },
            UiCommand::GetAdblockStatus {
                domain: "youtube.com".to_string(),
            },
            UiCommand::SetAdblockMode {
                mode: "aggressive".to_string(),
            },
        ];
        for cmd in &cases {
            assert!(is_privileged_command(cmd));
            assert!(is_command_allowed_from_origin(
                WebViewSource::ChromeUi,
                None,
                cmd
            ));
            assert!(is_command_allowed_from_origin(
                WebViewSource::Tab(1),
                Some("app://settings"),
                cmd
            ));
            assert!(!is_command_allowed_from_origin(
                WebViewSource::Tab(2),
                Some("https://evil.example"),
                cmd
            ));
        }
    }

    #[test]
    fn validates_domain_keys_strictly() {
        assert!(is_valid_domain_key("github.com"));
        assert!(is_valid_domain_key("sub.domain-1.example.org"));
        assert!(is_valid_domain_key("localhost"));
        assert!(!is_valid_domain_key(""));
        assert!(!is_valid_domain_key("   "));
        assert!(!is_valid_domain_key("https://github.com"));
        assert!(!is_valid_domain_key("github.com/path"));
        assert!(!is_valid_domain_key("github..com"));
        assert!(!is_valid_domain_key(".github.com"));
        assert!(!is_valid_domain_key("github.com."));
        assert!(!is_valid_domain_key("-bad.com"));
        assert!(!is_valid_domain_key("bad domain.com"));
        assert!(!is_valid_domain_key("evil.com:8080"));
        let too_long = "a".repeat(254);
        assert!(!is_valid_domain_key(&too_long));
    }

    #[test]
    fn validates_zoom_range_custom_search_and_launch_targets() {
        assert_eq!(validate_zoom_factor(0.1), 0.25);
        assert_eq!(validate_zoom_factor(8.0), 5.0);
        assert_eq!(validate_zoom_factor(f64::NAN), 1.0);
        assert_eq!(validate_zoom_factor(f64::INFINITY), 1.0);
        assert_eq!(validate_zoom_factor(1.5), 1.5);

        assert!(is_valid_custom_search_url("https://search.example.com/?q=%s"));
        assert!(!is_valid_custom_search_url("http://search.example.com/?q=%s"));
        assert!(!is_valid_custom_search_url("https://search.example.com/?q=none"));
        assert!(!is_valid_custom_search_url("javascript:alert(%s)"));
        assert!(!is_valid_custom_search_url("https://example.com/bad url?q=%s"));

        assert_eq!(
            parse_launch_target("https://example.com/doc"),
            Some("https://example.com/doc".to_string())
        );
        assert_eq!(
            parse_launch_target("http://localhost:8080/page"),
            Some("http://localhost:8080/page".to_string())
        );
        assert_eq!(parse_launch_target("C:\\Windows\\System32\\cmd.exe"), None);
        assert_eq!(parse_launch_target("javascript:alert(1)"), None);
        assert_eq!(parse_launch_target("--headless"), None);
        assert_eq!(parse_launch_target("file:///C:/Windows/System32/config"), None);
        assert!(is_allowed_local_file_url("file:///C:/docs/guide.pdf"));
        assert!(!is_allowed_local_file_url("file:///C:/Windows/System32/cmd.exe"));

        let temp_pdf = std::env::temp_dir().join(format!("navito test {}.pdf", std::process::id()));
        std::fs::write(&temp_pdf, b"%PDF-1.4").unwrap();
        let parsed = parse_launch_target(&temp_pdf.to_string_lossy()).unwrap();
        let _ = std::fs::remove_file(&temp_pdf);
        assert!(parsed.starts_with("file:///"));
        assert!(parsed.ends_with(".pdf"));
        assert!(parsed.contains("%20"));
    }
}
