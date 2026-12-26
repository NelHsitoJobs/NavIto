// --- Google OAuth 2.0 (PKCE), tokens DPAPI, detección Pro y Drive appDataFolder ---

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::OsRng;
use aes_gcm::{Aes256Gcm, KeyInit};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tao::event_loop::EventLoopProxy;

use crate::addons::navito_root;
use crate::browser::encode_base64;
use crate::ipc::AppEvent;
use crate::passwords::{dpapi_protect, dpapi_unprotect};
use crate::security;
use crate::storage::SyncSnapshotV1;

pub const PRO_STORAGE_THRESHOLD_BYTES: u64 = 16_106_127_360;
pub const MAX_AVATAR_BYTES: usize = 4 * 1024 * 1024;
pub const SYNC_FILENAME: &str = "navito_sync_v1.json";

const OAUTH_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://www.googleapis.com/oauth2/v3/userinfo";
const DRIVE_ABOUT_URL: &str = "https://www.googleapis.com/drive/v3/about?fields=user,storageQuota";
const DRIVE_FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";
const DRIVE_UPLOAD_URL: &str = "https://www.googleapis.com/upload/drive/v3/files";
const OAUTH_SCOPES: &str = "openid email profile https://www.googleapis.com/auth/drive.appdata";
const OAUTH_CALLBACK_TIMEOUT: Duration = Duration::from_secs(180);
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_SYNC_JSON_BYTES: u64 = 8 * 1024 * 1024;

// --- Modelos públicos y de estado ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthConfigStatus {
    pub configured: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredTokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: i64,
}

#[derive(Debug, Clone)]
pub struct GoogleAccountProfile {
    pub name: Option<String>,
    pub email: Option<String>,
    pub avatar_path: Option<String>,
    pub storage_used_bytes: u64,
    pub storage_limit_bytes: u64,
    pub is_pro: bool,
}

#[derive(Debug, Clone)]
pub struct GoogleAuthSuccess {
    pub profile: GoogleAccountProfile,
}

#[derive(Debug, Clone)]
pub struct GoogleSyncOutcome {
    pub profile: GoogleAccountProfile,
    pub merged_snapshot: SyncSnapshotV1,
    pub synced_at: i64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default = "default_expires_in")]
    expires_in: i64,
}

fn default_expires_in() -> i64 {
    3600
}

#[derive(Debug, Deserialize)]
struct UserInfoResponse {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    picture: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DriveAboutResponse {
    #[serde(rename = "storageQuota", default)]
    storage_quota: Option<DriveStorageQuota>,
}

#[derive(Debug, Deserialize)]
struct DriveStorageQuota {
    #[serde(default)]
    usage: Option<String>,
    #[serde(default)]
    limit: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DriveFileListResponse {
    #[serde(default)]
    files: Vec<DriveFileEntry>,
}

#[derive(Debug, Deserialize)]
struct DriveFileEntry {
    id: String,
}

// --- Rutas locales en ~/.navito ---

pub fn oauth_config_path() -> Option<PathBuf> {
    navito_root().map(|root| root.join("google_oauth.json"))
}

pub fn token_store_path() -> Option<PathBuf> {
    navito_root().map(|root| root.join("google_tokens.dpapi"))
}

pub fn profile_dir_path() -> Option<PathBuf> {
    navito_root().map(|root| root.join("profile"))
}

// --- Configuración OAuth externa ---

fn clean_oauth_pair(client_id: &str, client_secret: &str) -> Option<GoogleOAuthConfig> {
    let id = client_id.trim();
    let secret = client_secret.trim();
    if id.is_empty() || secret.is_empty() {
        return None;
    }
    Some(GoogleOAuthConfig {
        client_id: id.to_string(),
        client_secret: secret.to_string(),
    })
}

pub fn resolve_oauth_config(
    env_pair: Option<(String, String)>,
    file_pair: Option<(String, String)>,
    build_pair: Option<(&str, &str)>,
) -> Option<(GoogleOAuthConfig, &'static str)> {
    if let Some((id, secret)) = env_pair
        && let Some(cfg) = clean_oauth_pair(&id, &secret)
    {
        return Some((cfg, "env"));
    }
    if let Some((id, secret)) = file_pair
        && let Some(cfg) = clean_oauth_pair(&id, &secret)
    {
        return Some((cfg, "file"));
    }
    if let Some((id, secret)) = build_pair
        && let Some(cfg) = clean_oauth_pair(id, secret)
    {
        return Some((cfg, "build"));
    }
    None
}

pub fn load_oauth_config() -> Option<(GoogleOAuthConfig, &'static str)> {
    let env_pair = std::env::var("NAVITO_GOOGLE_CLIENT_ID")
        .ok()
        .zip(std::env::var("NAVITO_GOOGLE_CLIENT_SECRET").ok());
    let file_pair = oauth_config_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|raw| serde_json::from_str::<GoogleOAuthConfig>(&raw).ok())
        .map(|cfg| (cfg.client_id, cfg.client_secret));
    let build_pair = match (
        option_env!("NAVITO_GOOGLE_CLIENT_ID"),
        option_env!("NAVITO_GOOGLE_CLIENT_SECRET"),
    ) {
        (Some(id), Some(secret)) => Some((id, secret)),
        _ => None,
    };
    resolve_oauth_config(env_pair, file_pair, build_pair)
}

pub fn oauth_config_status() -> OAuthConfigStatus {
    match load_oauth_config() {
        Some((_, source)) => OAuthConfigStatus {
            configured: true,
            source: source.to_string(),
        },
        None => OAuthConfigStatus {
            configured: false,
            source: "none".to_string(),
        },
    }
}

pub fn save_oauth_config(cfg: &GoogleOAuthConfig) -> Result<(), String> {
    let client_id = cfg.client_id.trim();
    let client_secret = cfg.client_secret.trim();
    if client_id.is_empty() || client_secret.is_empty() {
        return Err("Both Client ID and Client Secret are required.".to_string());
    }
    if client_id.chars().any(char::is_control) || client_secret.chars().any(char::is_control) {
        return Err("Invalid control characters in OAuth credentials.".to_string());
    }
    let path = oauth_config_path()
        .ok_or_else(|| "Could not resolve ~/.navito directory.".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create config directory: {err}"))?;
    }
    let clean = GoogleOAuthConfig {
        client_id: client_id.to_string(),
        client_secret: client_secret.to_string(),
    };
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|err| format!("Failed to serialize OAuth config: {err}"))?;
    fs::write(&path, json).map_err(|err| format!("Failed to save google_oauth.json: {err}"))
}

pub fn has_stored_tokens() -> bool {
    token_store_path().is_some_and(|p| p.is_file())
}

// --- Helpers criptográficos PKCE y validación pura ---

pub fn base64url_no_pad(bytes: &[u8]) -> String {
    encode_base64(bytes)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_string()
}

fn random_32_bytes() -> [u8; 32] {
    Aes256Gcm::generate_key(OsRng).into()
}

pub fn generate_state() -> String {
    base64url_no_pad(&random_32_bytes())
}

pub fn generate_pkce_pair() -> (String, String) {
    let verifier = base64url_no_pad(&random_32_bytes());
    let challenge = pkce_challenge_for_verifier(&verifier);
    (verifier, challenge)
}

pub fn pkce_challenge_for_verifier(verifier: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let digest = hasher.finalize();
    base64url_no_pad(&digest)
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut diff: usize = ab.len() ^ bb.len();
    let max_len = ab.len().max(bb.len());
    for i in 0..max_len {
        let x = ab.get(i).copied().unwrap_or(0);
        let y = bb.get(i).copied().unwrap_or(0);
        diff |= usize::from(x ^ y);
    }
    diff == 0 && !ab.is_empty()
}

pub fn is_google_pro_quota(limit_bytes: u64) -> bool {
    limit_bytes > PRO_STORAGE_THRESHOLD_BYTES
}

pub fn sniff_image_extension(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(("jpg", "image/jpeg"));
    }
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(("png", "image/png"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("webp", "image/webp"));
    }
    None
}

pub fn build_auth_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    format!(
        "{OAUTH_AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}&code_challenge={}&code_challenge_method=S256",
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode(OAUTH_SCOPES),
        url_encode(state),
        url_encode(code_challenge),
    )
}

fn url_encode(raw: &str) -> String {
    security::encode_blocked_url_query(raw)
}

fn url_decode_query_value(raw: &str) -> String {
    let replaced = raw.replace('+', " ");
    let bytes = replaced.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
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

#[derive(Debug, PartialEq, Eq)]
pub enum OAuthCallbackParams {
    Success { code: String, state: String },
    Error(String),
}

pub fn parse_oauth_callback_request(request_line: &str) -> Result<OAuthCallbackParams, String> {
    let mut parts = request_line.split_whitespace();
    let _method = parts
        .next()
        .ok_or_else(|| "Malformed HTTP request line".to_string())?;
    let target = parts
        .next()
        .ok_or_else(|| "Missing request target".to_string())?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return Err("Unexpected callback path".to_string());
    }
    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut error: Option<String> = None;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "code" => code = Some(url_decode_query_value(v)),
                "state" => state = Some(url_decode_query_value(v)),
                "error" => error = Some(url_decode_query_value(v)),
                _ => {}
            }
        }
    }
    if let Some(err) = error {
        let _ = err;
        return Ok(OAuthCallbackParams::Error(
            "Authorization was denied or cancelled.".to_string(),
        ));
    }
    match (code, state) {
        (Some(c), Some(s)) if !c.is_empty() && !s.is_empty() => {
            Ok(OAuthCallbackParams::Success { code: c, state: s })
        }
        _ => Err("Callback missing code or state parameter".to_string()),
    }
}

// --- Almacenamiento DPAPI de tokens ---

fn save_tokens(tokens: &StoredTokens) -> Result<(), String> {
    let path = token_store_path()
        .ok_or_else(|| "Could not resolve ~/.navito directory.".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create NavIto directory: {err}"))?;
    }
    let json = serde_json::to_vec(tokens)
        .map_err(|err| format!("Failed to serialize token bundle: {err}"))?;
    let protected = dpapi_protect(&json)?;
    fs::write(&path, protected).map_err(|err| format!("Failed to write token store: {err}"))
}

fn load_tokens() -> Result<StoredTokens, String> {
    let path = token_store_path()
        .ok_or_else(|| "Could not resolve ~/.navito directory.".to_string())?;
    let encrypted = fs::read(&path).map_err(|_| "Google account is not connected.".to_string())?;
    let decrypted = dpapi_unprotect(&encrypted)?;
    serde_json::from_slice(&decrypted)
        .map_err(|_| "Stored Google token bundle is corrupted.".to_string())
}

pub fn disconnect_google() -> Result<(), String> {
    if let Some(path) = token_store_path()
        && path.is_file()
    {
        fs::remove_file(&path).map_err(|err| format!("Could not remove token store: {err}"))?;
    }
    if let Some(dir) = profile_dir_path() {
        for ext in ["jpg", "png", "webp"] {
            let avatar = dir.join(format!("google_avatar.{ext}"));
            if avatar.is_file() {
                let _ = fs::remove_file(avatar);
            }
        }
    }
    Ok(())
}

// --- Flujo OAuth 2.0 loopback + intercambio de código ---

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(HTTP_TIMEOUT))
        .build()
        .new_agent()
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn callback_html(ok: bool) -> &'static str {
    if ok {
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"UTF-8\" /><title>NavIto</title><style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#0f1117;color:#f3f5fa;font-family:'Segoe UI Variable',system-ui,sans-serif}.card{padding:28px 34px;border-radius:16px;background:rgba(255,255,255,.05);border:1px solid rgba(52,211,153,.35);text-align:center;max-width:420px}h1{font-size:18px;margin:0 0 8px;color:#34d399}p{font-size:13px;color:#cbd5e1;margin:0}</style></head><body><div class=\"card\"><h1>Google account connected</h1><p>You can close this tab and return to NavIto.</p></div></body></html>"
    } else {
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"UTF-8\" /><title>NavIto</title><style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#0f1117;color:#f3f5fa;font-family:'Segoe UI Variable',system-ui,sans-serif}.card{padding:28px 34px;border-radius:16px;background:rgba(255,255,255,.05);border:1px solid rgba(244,63,94,.38);text-align:center;max-width:420px}h1{font-size:18px;margin:0 0 8px;color:#fda4af}p{font-size:13px;color:#cbd5e1;margin:0}</style></head><body><div class=\"card\"><h1>Sign-in failed</h1><p>Authorization was not completed. You can close this tab and try again in NavIto.</p></div></body></html>"
    }
}

fn send_http_html(stream: &mut std::net::TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

pub fn spawn_sign_in_flow(proxy: EventLoopProxy<AppEvent>) {
    std::thread::spawn(move || {
        let result = run_sign_in_flow(&proxy);
        let _ = proxy.send_event(AppEvent::GoogleAuthCompleted { result });
    });
}

fn run_sign_in_flow(proxy: &EventLoopProxy<AppEvent>) -> Result<GoogleAuthSuccess, String> {
    let (cfg, _) = load_oauth_config()
        .ok_or_else(|| "Google OAuth credentials are not configured yet.".to_string())?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|err| format!("Failed to start local OAuth listener: {err}"))?;
    let port = listener
        .local_addr()
        .map_err(|err| format!("Failed to read local listener address: {err}"))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|err| format!("Failed to configure local listener: {err}"))?;

    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let state = generate_state();
    let (code_verifier, code_challenge) = generate_pkce_pair();
    let auth_url = build_auth_url(&cfg.client_id, &redirect_uri, &state, &code_challenge);

    let _ = proxy.send_event(AppEvent::GoogleAuthOpenUrl { url: auth_url });

    let deadline = Instant::now() + OAUTH_CALLBACK_TIMEOUT;
    let code = loop {
        if Instant::now() >= deadline {
            return Err("Google sign-in timed out after 180 seconds.".to_string());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let request_text = String::from_utf8_lossy(&buf[..n]);
                let first_line = request_text.lines().next().unwrap_or_default();
                let req_path = first_line
                    .split_whitespace()
                    .nth(1)
                    .map(|target| target.split('?').next().unwrap_or(target))
                    .unwrap_or_default();
                if req_path != "/callback" {
                    send_http_html(&mut stream, "404 Not Found", "");
                    continue;
                }
                match parse_oauth_callback_request(first_line) {
                    Ok(OAuthCallbackParams::Success {
                        code,
                        state: returned_state,
                    }) => {
                        if !constant_time_eq(&state, &returned_state) {
                            send_http_html(&mut stream, "400 Bad Request", callback_html(false));
                            return Err("OAuth state validation failed.".to_string());
                        }
                        send_http_html(&mut stream, "200 OK", callback_html(true));
                        break code;
                    }
                    Ok(OAuthCallbackParams::Error(msg)) => {
                        send_http_html(&mut stream, "400 Bad Request", callback_html(false));
                        return Err(msg);
                    }
                    Err(err) => {
                        send_http_html(&mut stream, "400 Bad Request", callback_html(false));
                        return Err(err);
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(err) => {
                return Err(format!("Local OAuth listener error: {err}"));
            }
        }
    };

    let form_body = format!(
        "code={}&client_id={}&client_secret={}&redirect_uri={}&grant_type=authorization_code&code_verifier={}",
        url_encode(&code),
        url_encode(&cfg.client_id),
        url_encode(&cfg.client_secret),
        url_encode(&redirect_uri),
        url_encode(&code_verifier),
    );
    let agent = http_agent();
    let mut resp = agent
        .post(OAUTH_TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form_body.as_str())
        .map_err(|_| "Failed to exchange Google authorization code.".to_string())?;
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|_| "Failed to read Google token response.".to_string())?;
    let token_resp: TokenResponse =
        serde_json::from_str(&body).map_err(|_| "Invalid Google token response.".to_string())?;

    let stored = StoredTokens {
        access_token: token_resp.access_token.clone(),
        refresh_token: token_resp.refresh_token,
        expires_at: unix_now() + token_resp.expires_in.max(60),
    };
    save_tokens(&stored)?;

    let profile = fetch_userinfo_and_quota(&stored.access_token)?;
    Ok(GoogleAuthSuccess { profile })
}

fn ensure_valid_access_token() -> Result<String, String> {
    let mut tokens = load_tokens()?;
    if tokens.expires_at > unix_now() + 60 && !tokens.access_token.is_empty() {
        return Ok(tokens.access_token);
    }
    let refresh_token = tokens
        .refresh_token
        .clone()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Google session expired. Please sign in again.".to_string())?;
    let (cfg, _) = load_oauth_config()
        .ok_or_else(|| "Google OAuth credentials are not configured.".to_string())?;

    let form_body = format!(
        "refresh_token={}&client_id={}&client_secret={}&grant_type=refresh_token",
        url_encode(&refresh_token),
        url_encode(&cfg.client_id),
        url_encode(&cfg.client_secret),
    );
    let agent = http_agent();
    let mut resp = agent
        .post(OAUTH_TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form_body.as_str())
        .map_err(|_| "Failed to refresh Google access token.".to_string())?;
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|_| "Failed to read refreshed token response.".to_string())?;
    let token_resp: TokenResponse = serde_json::from_str(&body)
        .map_err(|_| "Invalid refreshed Google token response.".to_string())?;

    tokens.access_token = token_resp.access_token.clone();
    if let Some(new_refresh) = token_resp.refresh_token
        && !new_refresh.is_empty()
    {
        tokens.refresh_token = Some(new_refresh);
    }
    tokens.expires_at = unix_now() + token_resp.expires_in.max(60);
    save_tokens(&tokens)?;
    Ok(tokens.access_token)
}

// --- Perfil, cuota de Drive y descarga segura de avatar ---

fn drive_http_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(HTTP_TIMEOUT))
        .http_status_as_error(false)
        .build();
    config.into()
}

fn format_ureq_error(context: &str, err: ureq::Error) -> String {
    match err {
        ureq::Error::StatusCode(code) => format!("{context} (HTTP {code})"),
        other => format!("{context} ({other})"),
    }
}

fn extract_google_error_detail(body: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(body).ok()?;
    let err_obj = parsed.get("error")?;
    let reason = err_obj
        .get("errors")
        .and_then(|e| e.as_array())
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("reason"))
        .and_then(|v| v.as_str())
        .or_else(|| err_obj.get("status").and_then(|v| v.as_str()));
    let message = err_obj.get("message").and_then(|v| v.as_str());
    let detail = match (reason, message) {
        (Some(r), Some(m)) => format!("{r}: {m}"),
        (Some(r), None) => r.to_string(),
        (None, Some(m)) => m.to_string(),
        (None, None) => return None,
    };
    let clean: String = detail
        .chars()
        .filter(|c| !c.is_control())
        .take(220)
        .collect();
    if clean.is_empty() { None } else { Some(clean) }
}

fn read_drive_response_body(
    resp: &mut ureq::http::Response<ureq::Body>,
    context: &str,
) -> Result<String, String> {
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|err| format_ureq_error(context, err))?;
    if !(200..300).contains(&status) {
        return match extract_google_error_detail(&body) {
            Some(detail) => Err(format!("{context} (HTTP {status} - {detail})")),
            None => Err(format!("{context} (HTTP {status})")),
        };
    }
    Ok(body)
}

pub fn fetch_userinfo_and_quota(access_token: &str) -> Result<GoogleAccountProfile, String> {
    let agent = http_agent();
    let drive_agent = drive_http_agent();
    let auth_header = format!("Bearer {access_token}");

    let mut user_resp = agent
        .get(USERINFO_URL)
        .header("Authorization", &auth_header)
        .call()
        .map_err(|err| format_ureq_error("Failed to fetch Google profile info", err))?;
    let user_body = user_resp
        .body_mut()
        .read_to_string()
        .map_err(|err| format_ureq_error("Failed to read Google profile info", err))?;
    let user_info: UserInfoResponse = serde_json::from_str(&user_body)
        .map_err(|err| format!("Invalid Google userinfo payload ({err})."))?;

    let avatar_path = user_info
        .picture
        .as_deref()
        .filter(|u| security::is_valid_https_url(u))
        .and_then(|url| download_google_avatar(&agent, url).ok());

    let (storage_used_bytes, storage_limit_bytes, is_pro) = match fetch_drive_quota(
        &drive_agent,
        &auth_header,
    ) {
        Ok(quota) => quota,
        Err(err) => {
            eprintln!("[profile] Google OAuth error (non-fatal quota check): {err}");
            (0, 0, false)
        }
    };

    Ok(GoogleAccountProfile {
        name: user_info.name,
        email: user_info.email,
        avatar_path,
        storage_used_bytes,
        storage_limit_bytes,
        is_pro,
    })
}

fn fetch_drive_quota(agent: &ureq::Agent, auth_header: &str) -> Result<(u64, u64, bool), String> {
    let mut about_resp = agent
        .get(DRIVE_ABOUT_URL)
        .header("Authorization", auth_header)
        .call()
        .map_err(|err| format_ureq_error("Failed to fetch Google Drive quota", err))?;
    let about_body = read_drive_response_body(&mut about_resp, "Failed to fetch Google Drive quota")?;
    let about: DriveAboutResponse = serde_json::from_str(&about_body)
        .map_err(|err| format!("Invalid Google Drive about response ({err})."))?;

    let (storage_used_bytes, storage_limit_bytes) = about
        .storage_quota
        .map(|q| {
            let used = q.usage.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let limit = q.limit.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            (used, limit)
        })
        .unwrap_or((0, 0));

    let is_pro = is_google_pro_quota(storage_limit_bytes);
    Ok((storage_used_bytes, storage_limit_bytes, is_pro))
}

fn download_google_avatar(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut resp = agent
        .get(url)
        .call()
        .map_err(|_| "Avatar download failed.".to_string())?;
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !(ct.starts_with("image/jpeg") || ct.starts_with("image/png") || ct.starts_with("image/webp"))
    {
        return Err("Remote avatar is not a supported image type.".to_string());
    }
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_AVATAR_BYTES as u64)
        .read_to_vec()
        .map_err(|_| "Avatar exceeded 4 MB size limit.".to_string())?;
    if bytes.is_empty() || bytes.len() > MAX_AVATAR_BYTES {
        return Err("Avatar size out of range.".to_string());
    }
    let (ext, _) = sniff_image_extension(&bytes)
        .ok_or_else(|| "Remote avatar failed magic byte validation.".to_string())?;
    let dir = profile_dir_path()
        .ok_or_else(|| "Could not resolve profile directory.".to_string())?;
    fs::create_dir_all(&dir).map_err(|err| format!("Failed to create profile dir: {err}"))?;
    let dest = dir.join(format!("google_avatar.{ext}"));
    fs::write(&dest, &bytes).map_err(|err| format!("Failed to save avatar: {err}"))?;
    Ok(dest.to_string_lossy().to_string())
}

// --- Merge puro y sincronización en Drive appDataFolder ---

pub fn merge_sync_snapshots_pure(local: &SyncSnapshotV1, remote: &SyncSnapshotV1) -> SyncSnapshotV1 {
    let mut merged_bookmarks = local.bookmarks.clone();
    let mut seen_urls: HashSet<String> = local
        .bookmarks
        .iter()
        .map(|b| {
            crate::importer::normalize_bookmark_url(&b.url)
                .unwrap_or_else(|| b.url.trim().to_ascii_lowercase())
        })
        .collect();
    for bm in &remote.bookmarks {
        let key = crate::importer::normalize_bookmark_url(&bm.url)
            .unwrap_or_else(|| bm.url.trim().to_ascii_lowercase());
        if !key.is_empty() && seen_urls.insert(key) {
            merged_bookmarks.push(bm.clone());
        }
    }

    let mut merged_snapshots = local.workspace_snapshots.clone();
    let mut seen_snap_ids: HashSet<String> = local
        .workspace_snapshots
        .iter()
        .map(|s| s.id.clone())
        .collect();
    for snap in &remote.workspace_snapshots {
        if !snap.id.trim().is_empty()
            && seen_snap_ids.insert(snap.id.clone())
            && serde_json::from_str::<serde_json::Value>(&snap.layout_json).is_ok()
        {
            merged_snapshots.push(snap.clone());
        }
    }

    let mut merged_accounts = local.linked_accounts.clone();
    let mut seen_accounts: HashSet<(String, String)> = local
        .linked_accounts
        .iter()
        .map(|a| {
            (
                a.provider.trim().to_ascii_lowercase(),
                a.email.trim().to_ascii_lowercase(),
            )
        })
        .collect();
    let mut seen_acc_ids: HashSet<String> =
        local.linked_accounts.iter().map(|a| a.id.clone()).collect();
    for acc in &remote.linked_accounts {
        let key = (
            acc.provider.trim().to_ascii_lowercase(),
            acc.email.trim().to_ascii_lowercase(),
        );
        if key.0.is_empty() || key.1.is_empty() || !seen_accounts.insert(key.clone()) {
            continue;
        }
        let mut candidate = acc.clone();
        if candidate.id.trim().is_empty() || seen_acc_ids.contains(&candidate.id) {
            candidate.id = format!("sync-{}-{}", key.0, seen_acc_ids.len());
        }
        candidate.is_primary = false;
        seen_acc_ids.insert(candidate.id.clone());
        merged_accounts.push(candidate);
    }

    let appearance_prefs = if remote.updated_at > local.updated_at {
        remote.appearance_prefs.clone()
    } else {
        local.appearance_prefs.clone()
    };

    SyncSnapshotV1 {
        version: crate::storage::SYNC_SNAPSHOT_VERSION,
        updated_at: unix_now().max(local.updated_at).max(remote.updated_at),
        bookmarks: merged_bookmarks,
        workspace_snapshots: merged_snapshots,
        linked_accounts: merged_accounts,
        appearance_prefs,
    }
}

pub fn spawn_sync_flow(
    local_snapshot: SyncSnapshotV1,
    proxy: EventLoopProxy<AppEvent>,
    silent: bool,
) {
    std::thread::spawn(move || {
        let result = run_sync_flow(local_snapshot);
        let _ = proxy.send_event(AppEvent::GoogleSyncCompleted { result, silent });
    });
}

fn run_sync_flow(local_snapshot: SyncSnapshotV1) -> Result<GoogleSyncOutcome, String> {
    let access_token = ensure_valid_access_token()?;
    let profile = fetch_userinfo_and_quota(&access_token)?;
    let merged_snapshot = sync_drive_appdata(&access_token, &local_snapshot)?;
    let synced_at = merged_snapshot.updated_at;
    Ok(GoogleSyncOutcome {
        profile,
        merged_snapshot,
        synced_at,
    })
}

pub fn sync_drive_appdata(
    access_token: &str,
    local_snapshot: &SyncSnapshotV1,
) -> Result<SyncSnapshotV1, String> {
    let agent = drive_http_agent();
    let auth_header = format!("Bearer {access_token}");
    let query = format!("name='{SYNC_FILENAME}'");
    let list_url = format!(
        "{DRIVE_FILES_URL}?spaces=appDataFolder&q={}&fields=files(id,name,modifiedTime)",
        url_encode(&query)
    );

    let mut list_resp = agent
        .get(&list_url)
        .header("Authorization", &auth_header)
        .call()
        .map_err(|err| format_ureq_error("Failed to list Google Drive appDataFolder", err))?;
    let list_body = read_drive_response_body(
        &mut list_resp,
        "Failed to list Google Drive appDataFolder",
    )?;
    let listed: DriveFileListResponse = serde_json::from_str(&list_body)
        .map_err(|err| format!("Invalid Drive file listing ({err})."))?;

    let existing_file_id = listed.files.into_iter().next().map(|f| f.id);
    let merged = if let Some(file_id) = existing_file_id.as_deref() {
        let download_url = format!("{DRIVE_FILES_URL}/{file_id}?alt=media");
        match agent
            .get(&download_url)
            .header("Authorization", &auth_header)
            .call()
        {
            Ok(mut dl_resp) => {
                let status = dl_resp.status().as_u16();
                if (200..300).contains(&status) {
                    let bytes = dl_resp
                        .body_mut()
                        .with_config()
                        .limit(MAX_SYNC_JSON_BYTES)
                        .read_to_vec()
                        .map_err(|err| {
                            format_ureq_error("Remote sync snapshot read failed", err)
                        })?;
                    match serde_json::from_slice::<SyncSnapshotV1>(&bytes) {
                        Ok(remote) => merge_sync_snapshots_pure(local_snapshot, &remote),
                        Err(_) => local_snapshot.clone(),
                    }
                } else {
                    let err_body = dl_resp.body_mut().read_to_string().unwrap_or_default();
                    let detail = extract_google_error_detail(&err_body)
                        .unwrap_or_else(|| "no details".to_string());
                    eprintln!(
                        "[profile] Google Drive download warning (HTTP {status} - {detail}); using local snapshot."
                    );
                    local_snapshot.clone()
                }
            }
            Err(err) => {
                eprintln!(
                    "[profile] Google Drive download warning ({}); using local snapshot.",
                    format_ureq_error("download failed", err)
                );
                local_snapshot.clone()
            }
        }
    } else {
        local_snapshot.clone()
    };

    let payload = serde_json::to_vec(&merged)
        .map_err(|err| format!("Failed to serialize sync snapshot: {err}"))?;

    if let Some(file_id) = existing_file_id {
        let patch_url = format!("{DRIVE_UPLOAD_URL}/{file_id}?uploadType=media");
        let mut resp = agent
            .patch(&patch_url)
            .header("Authorization", &auth_header)
            .header("Content-Type", "application/json; charset=UTF-8")
            .send(payload.as_slice())
            .map_err(|err| {
                format_ureq_error("Failed to update navito_sync_v1.json in Google Drive", err)
            })?;
        let _ = read_drive_response_body(
            &mut resp,
            "Failed to update navito_sync_v1.json in Google Drive",
        )?;
    } else {
        let boundary = "navito_sync_boundary_v1";
        let metadata = serde_json::json!({
            "name": SYNC_FILENAME,
            "parents": ["appDataFolder"]
        });
        let metadata_str = serde_json::to_string(&metadata)
            .map_err(|err| format!("Failed to encode Drive metadata: {err}"))?;
        let mut body = Vec::with_capacity(payload.len() + 256);
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata_str}\r\n--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&payload);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let create_url = format!("{DRIVE_UPLOAD_URL}?uploadType=multipart");
        let content_type = format!("multipart/related; boundary={boundary}");
        let mut resp = agent
            .post(&create_url)
            .header("Authorization", &auth_header)
            .header("Content-Type", &content_type)
            .send(body.as_slice())
            .map_err(|err| {
                format_ureq_error("Failed to upload navito_sync_v1.json to Google Drive", err)
            })?;
        let _ = read_drive_response_body(
            &mut resp,
            "Failed to upload navito_sync_v1.json to Google Drive",
        )?;
    }

    Ok(merged)
}

pub fn is_valid_avatar_file(path: &Path) -> Option<(&'static str, Vec<u8>)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_AVATAR_BYTES as u64 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let (_, mime) = sniff_image_extension(&bytes)?;
    Some((mime, bytes))
}

// --- Pruebas unitarias puras ---

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{BackdropMode, LinkedAccount, UiLayoutMode};
    use crate::storage::{SyncAppearancePrefs, SyncBookmark, SyncWorkspaceSnapshot};

    #[test]
    fn resolves_oauth_config_precedence_and_ignores_blank_values() {
        let env = Some(("env-id".to_string(), "env-sec".to_string()));
        let file = Some(("file-id".to_string(), "file-sec".to_string()));
        let build = Some(("build-id", "build-sec"));

        let (cfg, src) = resolve_oauth_config(env.clone(), file.clone(), build).unwrap();
        assert_eq!(src, "env");
        assert_eq!(cfg.client_id, "env-id");

        let (cfg, src) = resolve_oauth_config(
            Some(("   ".to_string(), "env-sec".to_string())),
            file.clone(),
            build,
        )
        .unwrap();
        assert_eq!(src, "file");
        assert_eq!(cfg.client_id, "file-id");

        let (cfg, src) = resolve_oauth_config(
            None,
            Some(("file-id".to_string(), "".to_string())),
            build,
        )
        .unwrap();
        assert_eq!(src, "build");
        assert_eq!(cfg.client_id, "build-id");

        assert!(resolve_oauth_config(None, None, Some((" ", " "))).is_none());
        assert!(resolve_oauth_config(None, None, None).is_none());
    }

    #[test]
    fn pkce_pair_and_base64url_have_no_padding_or_reserved_chars() {
        let (verifier, challenge) = generate_pkce_pair();
        assert!(verifier.len() >= 43);
        assert!(challenge.len() >= 43);
        assert!(!verifier.contains(['+', '/', '=']));
        assert!(!challenge.contains(['+', '/', '=']));
        assert_eq!(pkce_challenge_for_verifier(&verifier), challenge);
        assert_eq!(base64url_no_pad(&[0xfb, 0xff, 0xfe]), "-__-");
    }

    #[test]
    fn detects_google_pro_storage_quota() {
        let fifteen_gib = 15 * 1024 * 1024 * 1024_u64;
        assert_eq!(fifteen_gib, PRO_STORAGE_THRESHOLD_BYTES);
        assert!(!is_google_pro_quota(0));
        assert!(!is_google_pro_quota(fifteen_gib));
        assert!(is_google_pro_quota(fifteen_gib + 1));
        assert!(is_google_pro_quota(2 * 1024 * 1024 * 1024 * 1024));
    }

    #[test]
    fn constant_time_eq_checks_exact_match() {
        assert!(constant_time_eq("abc-123", "abc-123"));
        assert!(!constant_time_eq("abc-123", "abc-124"));
        assert!(!constant_time_eq("abc", "abcd"));
        assert!(!constant_time_eq("", ""));
        let mut with_256_nuls = String::from("abc");
        with_256_nuls.push_str(&"\0".repeat(256));
        assert!(!constant_time_eq("abc", &with_256_nuls));
    }

    #[test]
    fn sniffs_supported_image_magic_bytes() {
        assert_eq!(
            sniff_image_extension(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(("jpg", "image/jpeg"))
        );
        assert_eq!(
            sniff_image_extension(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00]),
            Some(("png", "image/png"))
        );
        assert_eq!(
            sniff_image_extension(b"RIFF1234WEBPvp8 "),
            Some(("webp", "image/webp"))
        );
        assert_eq!(sniff_image_extension(b"GIF89a"), None);
        assert_eq!(sniff_image_extension(b"<svg></svg>"), None);
    }

    #[test]
    fn parses_oauth_callback_requests() {
        let ok = parse_oauth_callback_request(
            "GET /callback?code=4%2Fabc&state=xyz+123 HTTP/1.1",
        )
        .unwrap();
        assert_eq!(
            ok,
            OAuthCallbackParams::Success {
                code: "4/abc".to_string(),
                state: "xyz 123".to_string(),
            }
        );

        let denied =
            parse_oauth_callback_request("GET /callback?error=access_denied HTTP/1.1").unwrap();
        assert!(matches!(denied, OAuthCallbackParams::Error(_)));
        assert!(parse_oauth_callback_request("GET /other?code=a&state=b HTTP/1.1").is_err());
        assert!(parse_oauth_callback_request("GET /callback?code=only HTTP/1.1").is_err());
    }

    #[test]
    fn merges_sync_snapshots_without_losing_local_data_or_leaking_secrets() {
        let prefs = SyncAppearancePrefs {
            theme_accent: "#6c5ce7".to_string(),
            backdrop_mode: BackdropMode::FrostedAcrylic,
            layout_mode: UiLayoutMode::TopBar,
            language: "en".to_string(),
            density: "comfortable".to_string(),
            tab_style: "equal".to_string(),
        };
        let local = SyncSnapshotV1 {
            version: 1,
            updated_at: 200,
            bookmarks: vec![SyncBookmark {
                url: "https://rust-lang.org/".to_string(),
                title: "Rust Local".to_string(),
                folder: "dev".to_string(),
            }],
            workspace_snapshots: vec![SyncWorkspaceSnapshot {
                id: "ws-1".to_string(),
                name: "Local".to_string(),
                layout_json: r#"{"kind":"leaf","url":"https://rust-lang.org","title":"Rust"}"#
                    .to_string(),
                tab_count: 1,
                created_at: 100,
            }],
            linked_accounts: vec![LinkedAccount {
                id: "acc-1".to_string(),
                label: "Local Gmail".to_string(),
                email: "me@gmail.com".to_string(),
                provider: "gmail".to_string(),
                google_slot: Some(0),
                custom_url: String::new(),
                is_primary: true,
                sort_order: 0,
            }],
            appearance_prefs: prefs.clone(),
        };
        let remote = SyncSnapshotV1 {
            version: 1,
            updated_at: 150,
            bookmarks: vec![
                SyncBookmark {
                    url: "https://rust-lang.org".to_string(),
                    title: "Rust Dup".to_string(),
                    folder: "remote".to_string(),
                },
                SyncBookmark {
                    url: "https://docs.rs".to_string(),
                    title: "Docs".to_string(),
                    folder: "dev".to_string(),
                },
            ],
            workspace_snapshots: vec![
                SyncWorkspaceSnapshot {
                    id: "ws-1".to_string(),
                    name: "Remote Overwrite".to_string(),
                    layout_json: r#"{"kind":"leaf","url":"https://evil.example","title":"X"}"#
                        .to_string(),
                    tab_count: 1,
                    created_at: 120,
                },
                SyncWorkspaceSnapshot {
                    id: "ws-2".to_string(),
                    name: "Remote 2".to_string(),
                    layout_json: r#"{"kind":"leaf","url":"https://docs.rs","title":"Docs"}"#
                        .to_string(),
                    tab_count: 1,
                    created_at: 130,
                },
            ],
            linked_accounts: vec![
                LinkedAccount {
                    id: "acc-remote-dup".to_string(),
                    label: "Dup".to_string(),
                    email: "ME@GMAIL.COM".to_string(),
                    provider: "gmail".to_string(),
                    google_slot: Some(1),
                    custom_url: String::new(),
                    is_primary: true,
                    sort_order: 2,
                },
                LinkedAccount {
                    id: "acc-1".to_string(),
                    label: "Second".to_string(),
                    email: "second@outlook.com".to_string(),
                    provider: "outlook".to_string(),
                    google_slot: None,
                    custom_url: String::new(),
                    is_primary: true,
                    sort_order: 3,
                },
            ],
            appearance_prefs: SyncAppearancePrefs {
                language: "es".to_string(),
                ..prefs
            },
        };

        let merged = merge_sync_snapshots_pure(&local, &remote);
        assert_eq!(merged.bookmarks.len(), 2);
        assert_eq!(merged.bookmarks[0].title, "Rust Local");
        assert_eq!(merged.workspace_snapshots.len(), 2);
        assert_eq!(merged.workspace_snapshots[0].name, "Local");
        assert_eq!(merged.linked_accounts.len(), 2);
        assert_eq!(merged.linked_accounts[0].label, "Local Gmail");
        assert!(!merged.linked_accounts[1].is_primary);
        assert_ne!(merged.linked_accounts[1].id, "acc-1");
        assert_eq!(merged.appearance_prefs.language, "en");
        let serialized = serde_json::to_string(&merged).unwrap();
        assert!(!serialized.contains("access_token"));
        assert!(!serialized.contains("refresh_token"));
        assert!(!serialized.contains("password"));
    }
}
