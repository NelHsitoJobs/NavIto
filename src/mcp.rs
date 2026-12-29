// --- Servidor MCP local opcional y puente stdio ---

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use aes_gcm::aead::OsRng;
use aes_gcm::aead::rand_core::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;

use crate::ipc::{AppEvent, TabId};
use crate::security;
use crate::settings::SettingsManager;
use crate::storage::Storage;

pub const DEFAULT_MCP_PORT: u16 = 47891;
pub const SETTING_MCP_TOKEN: &str = "mcp_token";
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const DEFAULT_MAX_CHARS: usize = 8000;
const HARD_MAX_CHARS: usize = 50000;
const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

// --- Comandos y respuestas hacia el hilo GUI ---

#[derive(Debug, Clone)]
pub enum McpCommand {
    ListTabs,
    ListAuthorizedPanels,
    OpenTab {
        url: String,
    },
    Navigate {
        tab_id: TabId,
        url: String,
    },
    GetPageContent {
        tab_id: TabId,
        max_chars: usize,
    },
    GetPanelSelection {
        tab_id: TabId,
        max_chars: usize,
    },
    Click {
        tab_id: TabId,
        selector: String,
    },
    Type {
        tab_id: TabId,
        selector: String,
        text: String,
    },
    CloseTab {
        tab_id: TabId,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTabSummary {
    pub id: TabId,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone)]
pub enum McpReply {
    Ok(Value),
    Err(String),
}

// --- Gestión de token Bearer ---

pub fn generate_token() -> String {
    let mut bytes = [0_u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let mut hex = String::with_capacity(64);
    for b in bytes {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

pub fn load_or_create_token(storage: &Storage) -> String {
    if let Ok(Some(existing)) = storage.get_setting(SETTING_MCP_TOKEN) {
        let trimmed = existing.trim();
        if trimmed.len() >= 32 {
            return trimmed.to_string();
        }
    }
    regenerate_token(storage)
}

pub fn regenerate_token(storage: &Storage) -> String {
    let token = generate_token();
    let _ = storage.set_setting(SETTING_MCP_TOKEN, &token);
    token
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

// --- Filtrado y validación de seguridad ---

pub fn validate_mcp_web_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Ok(trimmed.to_string())
    } else {
        Err("Solo se permiten URLs con esquema http:// o https://".to_string())
    }
}

pub fn filter_mcp_tabs<I>(tabs: I) -> Vec<McpTabSummary>
where
    I: IntoIterator<Item = (TabId, String, String, bool)>,
{
    tabs.into_iter()
        .filter(|(_, _, url, is_incognito)| !*is_incognito && !security::is_internal_app_url(url))
        .map(|(id, title, url, _)| McpTabSummary { id, title, url })
        .collect()
}

pub fn is_tab_accessible_to_mcp(url: &str, is_incognito: bool) -> bool {
    !is_incognito && !security::is_internal_app_url(url)
}

pub fn extract_origin(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let (scheme, rest) = if let Some(r) = lower.strip_prefix("https://") {
        ("https", r)
    } else {
        ("http", lower.strip_prefix("http://")?)
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    if host_port.is_empty() || host_port.starts_with(':') {
        return None;
    }
    Some(format!("{scheme}://{host_port}"))
}

// --- Autorización fail-closed por panel BSP y origen ---

#[derive(Debug, Default)]
pub struct AuthorizedPanels {
    grants: HashMap<TabId, String>,
}

impl AuthorizedPanels {
    pub fn toggle(
        &mut self,
        tab_id: TabId,
        url: &str,
        is_incognito: bool,
    ) -> Result<bool, String> {
        if is_incognito {
            self.grants.remove(&tab_id);
            return Err("InPrivate tabs cannot be authorized for MCP".to_string());
        }
        if !is_tab_accessible_to_mcp(url, false) {
            self.grants.remove(&tab_id);
            return Err("Only http:// or https:// web tabs can be authorized for MCP".to_string());
        }
        let Some(origin) = extract_origin(url) else {
            self.grants.remove(&tab_id);
            return Err("Invalid tab origin".to_string());
        };
        match self.grants.entry(tab_id) {
            std::collections::hash_map::Entry::Occupied(entry) => {
                entry.remove();
                Ok(false)
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(origin);
                Ok(true)
            }
        }
    }

    pub fn is_authorized(&self, tab_id: TabId, url: &str, is_incognito: bool) -> bool {
        if is_incognito || !is_tab_accessible_to_mcp(url, false) {
            return false;
        }
        let Some(current_origin) = extract_origin(url) else {
            return false;
        };
        self.grants
            .get(&tab_id)
            .is_some_and(|allowed| allowed == &current_origin)
    }

    pub fn revoke_on_navigation(&mut self, tab_id: TabId, new_url: &str) -> bool {
        let Some(allowed_origin) = self.grants.get(&tab_id).cloned() else {
            return false;
        };
        let still_valid = extract_origin(new_url)
            .is_some_and(|current| current == allowed_origin && is_tab_accessible_to_mcp(new_url, false));
        if !still_valid {
            self.grants.remove(&tab_id);
            return true;
        }
        false
    }

    pub fn revoke_tab(&mut self, tab_id: TabId) -> bool {
        self.grants.remove(&tab_id).is_some()
    }

    pub fn revoke_all(&mut self) {
        self.grants.clear();
    }

    pub fn len(&self) -> usize {
        self.grants.len()
    }
}

// --- Estado compartido y ciclo de vida del servidor ---

#[derive(Clone)]
struct McpSharedConfig {
    token: String,
    allow_interactions: bool,
}

pub struct McpServer {
    port: Option<u16>,
    shutdown: Option<Arc<AtomicBool>>,
    handle: Option<JoinHandle<()>>,
    config: Arc<Mutex<McpSharedConfig>>,
    authorized_panels: AuthorizedPanels,
}

impl McpServer {
    pub fn new(token: String, allow_interactions: bool) -> Self {
        Self {
            port: None,
            shutdown: None,
            handle: None,
            config: Arc::new(Mutex::new(McpSharedConfig {
                token,
                allow_interactions,
            })),
            authorized_panels: AuthorizedPanels::default(),
        }
    }

    pub fn toggle_panel_auth(
        &mut self,
        tab_id: TabId,
        url: &str,
        is_incognito: bool,
    ) -> Result<bool, String> {
        self.authorized_panels.toggle(tab_id, url, is_incognito)
    }

    pub fn is_panel_authorized(&self, tab_id: TabId, url: &str, is_incognito: bool) -> bool {
        self.authorized_panels
            .is_authorized(tab_id, url, is_incognito)
    }

    pub fn revoke_panel_on_navigation(&mut self, tab_id: TabId, new_url: &str) -> bool {
        self.authorized_panels.revoke_on_navigation(tab_id, new_url)
    }

    pub fn revoke_panel(&mut self, tab_id: TabId) -> bool {
        self.authorized_panels.revoke_tab(tab_id)
    }

    pub fn revoke_all_panels(&mut self) {
        self.authorized_panels.revoke_all();
    }

    pub fn authorized_count(&self) -> usize {
        self.authorized_panels.len()
    }

    pub fn update_config(&self, token: String, allow_interactions: bool) {
        if let Ok(mut guard) = self.config.lock() {
            guard.token = token;
            guard.allow_interactions = allow_interactions;
        }
    }

    pub fn sync(
        &mut self,
        enabled: bool,
        port: u16,
        allow_interactions: bool,
        token: String,
        proxy: EventLoopProxy<AppEvent>,
    ) -> Result<(), String> {
        self.update_config(token, allow_interactions);
        let safe_port = if port == 0 { DEFAULT_MCP_PORT } else { port };
        if !enabled {
            self.authorized_panels.revoke_all();
            self.stop();
            return Ok(());
        }
        if self.port == Some(safe_port) && self.shutdown.is_some() {
            return Ok(());
        }
        self.stop();
        let addr = format!("127.0.0.1:{safe_port}");
        let listener = TcpListener::bind(&addr)
            .map_err(|err| format!("No se pudo abrir el servidor MCP en {addr}: {err}"))?;
        let _ = listener.set_nonblocking(true);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop_flag);
        let thread_config = Arc::clone(&self.config);
        let handle = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let cfg = Arc::clone(&thread_config);
                        let p = proxy.clone();
                        std::thread::spawn(move || {
                            handle_connection(stream, &cfg, &p);
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(60));
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(120));
                    }
                }
            }
        });
        self.port = Some(safe_port);
        self.shutdown = Some(stop_flag);
        self.handle = Some(handle);
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(flag) = self.shutdown.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        self.port = None;
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

// --- Manejo HTTP estrictamente local ---

struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

struct HttpResponse {
    status: u16,
    reason: &'static str,
    body: String,
}

fn read_http_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut raw = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&chunk[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if raw.len() > MAX_HEADER_BYTES {
            return None;
        }
    };

    let header_text = std::str::from_utf8(&raw[..header_end]).ok()?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next()?;
    let mut req_parts = request_line.split_whitespace();
    let method = req_parts.next()?.to_string();
    let path = req_parts.next()?.to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((key, val)) = line.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), val.trim().to_string());
        }
    }

    let content_length = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return None;
    }

    let body_start = header_end + 4;
    let mut body_bytes = raw[body_start..].to_vec();
    while body_bytes.len() < content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&chunk[..n]);
        if body_bytes.len() > MAX_BODY_BYTES {
            return None;
        }
    }
    body_bytes.truncate(content_length);
    let body = String::from_utf8(body_bytes).ok()?;

    Some(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn validate_http_security(req: &HttpRequest, expected_token: &str) -> Option<HttpResponse> {
    if req.headers.contains_key("origin") || req.headers.contains_key("sec-fetch-site") {
        return Some(HttpResponse {
            status: 403,
            reason: "Forbidden",
            body: json!({ "error": "Peticiones desde navegadores web rechazadas" }).to_string(),
        });
    }
    if req.path != "/mcp" {
        return Some(HttpResponse {
            status: 404,
            reason: "Not Found",
            body: json!({ "error": "Endpoint no encontrado" }).to_string(),
        });
    }
    if req.method != "POST" {
        return Some(HttpResponse {
            status: 405,
            reason: "Method Not Allowed",
            body: json!({ "error": "Solo se permite POST /mcp" }).to_string(),
        });
    }
    let auth_ok = req
        .headers
        .get("authorization")
        .and_then(|val| val.strip_prefix("Bearer "))
        .map(|provided| {
            !expected_token.is_empty()
                && constant_time_eq(provided.trim().as_bytes(), expected_token.as_bytes())
        })
        .unwrap_or(false);
    if !auth_ok {
        return Some(HttpResponse {
            status: 401,
            reason: "Unauthorized",
            body: json!({ "error": "Invalid or missing Bearer token" }).to_string(),
        });
    }
    None
}

fn write_http_response(stream: &mut TcpStream, resp: &HttpResponse) {
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp.status,
        resp.reason,
        resp.body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(resp.body.as_bytes());
    let _ = stream.flush();
}

fn handle_connection(
    mut stream: TcpStream,
    config: &Arc<Mutex<McpSharedConfig>>,
    proxy: &EventLoopProxy<AppEvent>,
) {
    let Some(req) = read_http_request(&mut stream) else {
        return;
    };
    let (token, allow_interactions) = match config.lock() {
        Ok(guard) => (guard.token.clone(), guard.allow_interactions),
        Err(_) => return,
    };
    let resp = process_http_request(&req, &token, allow_interactions, |command| {
        dispatch_to_browser(proxy, command)
    });
    write_http_response(&mut stream, &resp);
}

fn process_http_request<F>(
    req: &HttpRequest,
    expected_token: &str,
    allow_interactions: bool,
    dispatch: F,
) -> HttpResponse
where
    F: FnOnce(McpCommand) -> McpReply,
{
    if let Some(rejection) = validate_http_security(req, expected_token) {
        return rejection;
    }
    let payload: Value = match serde_json::from_str(&req.body) {
        Ok(v) => v,
        Err(_) => {
            return HttpResponse {
                status: 400,
                reason: "Bad Request",
                body: jsonrpc_error(Value::Null, -32700, "Invalid JSON").to_string(),
            };
        }
    };
    match handle_jsonrpc_message(&payload, allow_interactions, dispatch) {
        Some(reply) => HttpResponse {
            status: 200,
            reason: "OK",
            body: reply.to_string(),
        },
        None => HttpResponse {
            status: 204,
            reason: "No Content",
            body: String::new(),
        },
    }
}

fn dispatch_to_browser(proxy: &EventLoopProxy<AppEvent>, command: McpCommand) -> McpReply {
    let (tx, rx) = mpsc::channel();
    if proxy
        .send_event(AppEvent::McpRequest {
            request: command,
            response: tx,
        })
        .is_err()
    {
        return McpReply::Err("NavIto is not available".to_string());
    }
    match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(reply) => reply,
        Err(_) => McpReply::Err("Timed out waiting for browser response".to_string()),
    }
}

// --- Despacho JSON-RPC 2.0 ---

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_text_result(value: &Value, is_error: bool) -> Value {
    let text = match value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    };
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

fn tools_schema() -> Value {
    json!({
        "tools": [
            {
                "name": "list_authorized_panels",
                "description": "Lists only BSP panels explicitly authorized by the user for the current origin (excludes InPrivate and internal pages).",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            },
            {
                "name": "get_panel_content",
                "description": "Extracts sanitized visible text from an authorized panel, excluding password/hidden fields, cookies, and localStorage.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tab_id": { "type": "integer" },
                        "max_chars": { "type": "integer", "minimum": 100, "maximum": HARD_MAX_CHARS }
                    },
                    "required": ["tab_id"]
                }
            },
            {
                "name": "get_panel_selection",
                "description": "Extracts currently selected text in an authorized panel.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tab_id": { "type": "integer" },
                        "max_chars": { "type": "integer", "minimum": 100, "maximum": HARD_MAX_CHARS }
                    },
                    "required": ["tab_id"]
                }
            },
            {
                "name": "navito_list_tabs",
                "description": "Lists open normal tabs (excludes incognito and internal app:// pages).",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            },
            {
                "name": "navito_open_tab",
                "description": "Opens a new http:// or https:// tab applying Anti-Ping, Adblock, and HTTPS-Only.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string" }
                    },
                    "required": ["url"]
                }
            },
            {
                "name": "navito_navigate",
                "description": "Navigates an existing normal tab to an http:// or https:// URL.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tab_id": { "type": "integer" },
                        "url": { "type": "string" }
                    },
                    "required": ["tab_id", "url"]
                }
            },
            {
                "name": "navito_get_page_content",
                "description": "Extracts clean visible text and main links from a web tab DOM.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tab_id": { "type": "integer" },
                        "max_chars": { "type": "integer", "minimum": 100, "maximum": HARD_MAX_CHARS }
                    },
                    "required": ["tab_id"]
                }
            },
            {
                "name": "navito_click",
                "description": "Clicks the first element matching a CSS selector (requires interactive mode).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tab_id": { "type": "integer" },
                        "selector": { "type": "string" }
                    },
                    "required": ["tab_id", "selector"]
                }
            },
            {
                "name": "navito_type",
                "description": "Types text into an input matching a CSS selector (requires interactive mode).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tab_id": { "type": "integer" },
                        "selector": { "type": "string" },
                        "text": { "type": "string" }
                    },
                    "required": ["tab_id", "selector", "text"]
                }
            },
            {
                "name": "navito_close_tab",
                "description": "Closes a normal tab by tab_id (does not close pinned tabs).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tab_id": { "type": "integer" }
                    },
                    "required": ["tab_id"]
                }
            }
        ]
    })
}

fn handle_jsonrpc_message<F>(
    payload: &Value,
    allow_interactions: bool,
    dispatch: F,
) -> Option<Value>
where
    F: FnOnce(McpCommand) -> McpReply,
{
    let method = payload.get("method").and_then(Value::as_str)?;
    let id = payload.get("id").cloned();

    if method == "notifications/initialized" || id.is_none() {
        return None;
    }
    let req_id = id.unwrap_or(Value::Null);

    match method {
        "initialize" => Some(jsonrpc_ok(
            req_id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "navito-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
        )),
        "ping" => Some(jsonrpc_ok(req_id, json!({}))),
        "tools/list" => Some(jsonrpc_ok(req_id, tools_schema())),
        "tools/call" => {
            let params = payload.get("params").cloned().unwrap_or(Value::Null);
            let name = match params.get("name").and_then(Value::as_str) {
                Some(n) => n,
                None => {
                    return Some(jsonrpc_error(req_id, -32602, "Missing tool name"));
                }
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let cmd = match parse_tool_call(name, &args, allow_interactions) {
                Ok(cmd) => cmd,
                Err(msg) => {
                    return Some(jsonrpc_ok(
                        req_id,
                        tool_text_result(&Value::String(msg), true),
                    ));
                }
            };
            let reply = dispatch(cmd);
            match reply {
                McpReply::Ok(val) => Some(jsonrpc_ok(req_id, tool_text_result(&val, false))),
                McpReply::Err(err) => Some(jsonrpc_ok(
                    req_id,
                    tool_text_result(&Value::String(err), true),
                )),
            }
        }
        _ => Some(jsonrpc_error(req_id, -32601, "Unsupported method")),
    }
}

fn parse_tool_call(
    name: &str,
    args: &Value,
    allow_interactions: bool,
) -> Result<McpCommand, String> {
    match name {
        "list_authorized_panels" => Ok(McpCommand::ListAuthorizedPanels),
        "get_panel_content" => {
            let tab_id = args
                .get("tab_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing 'tab_id' parameter".to_string())?;
            let max_chars = args
                .get("max_chars")
                .and_then(Value::as_u64)
                .map(|v| (v as usize).clamp(100, HARD_MAX_CHARS))
                .unwrap_or(DEFAULT_MAX_CHARS);
            Ok(McpCommand::GetPageContent { tab_id, max_chars })
        }
        "get_panel_selection" => {
            let tab_id = args
                .get("tab_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing 'tab_id' parameter".to_string())?;
            let max_chars = args
                .get("max_chars")
                .and_then(Value::as_u64)
                .map(|v| (v as usize).clamp(100, HARD_MAX_CHARS))
                .unwrap_or(DEFAULT_MAX_CHARS);
            Ok(McpCommand::GetPanelSelection { tab_id, max_chars })
        }
        "navito_list_tabs" => Ok(McpCommand::ListTabs),
        "navito_open_tab" => {
            let raw_url = args
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing 'url' parameter".to_string())?;
            let url = validate_mcp_web_url(raw_url)?;
            Ok(McpCommand::OpenTab { url })
        }
        "navito_navigate" => {
            let tab_id = args
                .get("tab_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing 'tab_id' parameter".to_string())?;
            let raw_url = args
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing 'url' parameter".to_string())?;
            let url = validate_mcp_web_url(raw_url)?;
            Ok(McpCommand::Navigate { tab_id, url })
        }
        "navito_get_page_content" => {
            let tab_id = args
                .get("tab_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing 'tab_id' parameter".to_string())?;
            let max_chars = args
                .get("max_chars")
                .and_then(Value::as_u64)
                .map(|v| (v as usize).clamp(100, HARD_MAX_CHARS))
                .unwrap_or(DEFAULT_MAX_CHARS);
            Ok(McpCommand::GetPageContent { tab_id, max_chars })
        }
        "navito_click" => {
            if !allow_interactions {
                return Err(
                    "Read-only mode is active: enable 'Allow clicks and typing' in Settings -> Security"
                        .to_string(),
                );
            }
            let tab_id = args
                .get("tab_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing 'tab_id' parameter".to_string())?;
            let selector = args
                .get("selector")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing 'selector' parameter".to_string())?;
            Ok(McpCommand::Click {
                tab_id,
                selector: selector.to_string(),
            })
        }
        "navito_type" => {
            if !allow_interactions {
                return Err(
                    "Read-only mode is active: enable 'Allow clicks and typing' in Settings -> Security"
                        .to_string(),
                );
            }
            let tab_id = args
                .get("tab_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing 'tab_id' parameter".to_string())?;
            let selector = args
                .get("selector")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing 'selector' parameter".to_string())?;
            let text = args
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing 'text' parameter".to_string())?;
            Ok(McpCommand::Type {
                tab_id,
                selector: selector.to_string(),
                text: text.to_string(),
            })
        }
        "navito_close_tab" => {
            let tab_id = args
                .get("tab_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing 'tab_id' parameter".to_string())?;
            Ok(McpCommand::CloseTab { tab_id })
        }
        _ => Err(format!("Unknown MCP tool: {name}")),
    }
}

// --- Scripts seguros de inspección / interacción DOM ---

pub fn extract_content_script(max_chars: usize) -> String {
    let limit = max_chars.clamp(100, HARD_MAX_CHARS);
    format!(
        r#"(() => {{
  const clone = document.body ? document.body.cloneNode(true) : null;
  let text = '';
  if (clone) {{
    for (const el of clone.querySelectorAll('script,style,noscript,input[type="password"],input[type="hidden"],[hidden],[aria-hidden="true"]')) {{
      el.remove();
    }}
    text = (clone.innerText || clone.textContent || '').replace(/\s+/g, ' ').trim().slice(0, {limit});
  }}
  const links = [];
  for (const a of document.querySelectorAll('a[href]')) {{
    const href = a.href || '';
    if (!href.startsWith('http://') && !href.startsWith('https://')) continue;
    const label = (a.innerText || a.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().slice(0, 120);
    links.push({{ text: label, href }});
    if (links.length >= 30) break;
  }}
  return JSON.stringify({{ title: document.title || '', url: location.href, text, links }});
}})()"#
    )
}

pub fn extract_selection_script(max_chars: usize) -> String {
    let limit = max_chars.clamp(100, HARD_MAX_CHARS);
    format!(
        r#"(() => {{
  const selection = String(window.getSelection ? window.getSelection() : '').trim().slice(0, {limit});
  return JSON.stringify({{ url: location.href, selection }});
}})()"#
    )
}

pub fn click_element_script(selector: &str) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const sel = {sel_json};
  const el = document.querySelector(sel);
  if (!el) return JSON.stringify({{ ok: false, error: 'Elemento no encontrado: ' + sel }});
  el.click();
  return JSON.stringify({{ ok: true, tag: el.tagName.toLowerCase() }});
}})()"#
    )
}

pub fn type_element_script(selector: &str, text: &str) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_string());
    let text_json = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const sel = {sel_json};
  const value = {text_json};
  const el = document.querySelector(sel);
  if (!el) return JSON.stringify({{ ok: false, error: 'Elemento no encontrado: ' + sel }});
  el.focus();
  el.value = value;
  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  return JSON.stringify({{ ok: true, tag: el.tagName.toLowerCase() }});
}})()"#
    )
}

// --- Modo puente stdio (`navito --mcp`) ---

pub fn run_stdio_bridge() {
    let env_endpoint = std::env::var("NAVITO_MCP_ENDPOINT")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let env_token = std::env::var("NAVITO_MCP_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let (endpoint, token) = if let (Some(ep), Some(tok)) = (env_endpoint.clone(), env_token.clone())
    {
        (ep, tok)
    } else {
        let storage = match Storage::open_default() {
            Ok(s) => s,
            Err(err) => {
                let _ = writeln!(
                    std::io::stdout(),
                    "{}",
                    jsonrpc_error(
                        Value::Null,
                        -32000,
                        &format!("No se pudo abrir la base de datos de NavIto: {err}")
                    )
                );
                return;
            }
        };
        let settings = SettingsManager::load(&storage);
        let port = if settings.get().mcp_port == 0 {
            DEFAULT_MCP_PORT
        } else {
            settings.get().mcp_port
        };
        let ep = env_endpoint.unwrap_or_else(|| format!("http://127.0.0.1:{port}/mcp"));
        let tok = env_token.unwrap_or_else(|| {
            storage
                .get_setting(SETTING_MCP_TOKEN)
                .ok()
                .flatten()
                .unwrap_or_default()
        });
        (ep, tok)
    };

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line_res in BufReader::new(stdin.lock()).lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req_id = serde_json::from_str::<Value>(trimmed)
            .ok()
            .and_then(|v| v.get("id").cloned())
            .unwrap_or(Value::Null);

        let response = ureq::post(&endpoint)
            .header("Authorization", &format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .send(trimmed);

        match response {
            Ok(mut resp) => {
                if resp.status().as_u16() == 204 {
                    continue;
                }
                let text = resp.body_mut().read_to_string().unwrap_or_default();
                let clean = text.trim();
                if !clean.is_empty() {
                    let _ = writeln!(stdout, "{clean}");
                    let _ = stdout.flush();
                }
            }
            Err(err) => {
                let err_json = jsonrpc_error(
                    req_id,
                    -32001,
                    &format!(
                        "Could not connect to NavIto MCP at {endpoint} (is it enabled in Settings -> Security?): {err}"
                    ),
                );
                let _ = writeln!(stdout, "{err_json}");
                let _ = stdout.flush();
            }
        }
    }
}

// --- Pruebas unitarias de MCP ---

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_req(headers: &[(&str, &str)], body: &str) -> HttpRequest {
        let mut map = HashMap::new();
        for (k, v) in headers {
            map.insert(k.to_ascii_lowercase(), v.to_string());
        }
        HttpRequest {
            method: "POST".to_string(),
            path: "/mcp".to_string(),
            headers: map,
            body: body.to_string(),
        }
    }

    #[test]
    fn rejects_missing_or_invalid_bearer_token() {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
        let missing = process_http_request(&sample_req(&[], &body), "secret-token", false, |_| {
            McpReply::Ok(json!({}))
        });
        assert_eq!(missing.status, 401);

        let wrong = process_http_request(
            &sample_req(&[("Authorization", "Bearer wrong")], &body),
            "secret-token",
            false,
            |_| McpReply::Ok(json!({})),
        );
        assert_eq!(wrong.status, 401);

        let valid = process_http_request(
            &sample_req(&[("Authorization", "Bearer secret-token")], &body),
            "secret-token",
            false,
            |_| McpReply::Ok(json!({})),
        );
        assert_eq!(valid.status, 200);
    }

    #[test]
    fn rejects_origin_and_sec_fetch_site_headers() {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
        let with_origin = process_http_request(
            &sample_req(
                &[
                    ("Authorization", "Bearer tok"),
                    ("Origin", "https://evil.example"),
                ],
                &body,
            ),
            "tok",
            false,
            |_| McpReply::Ok(json!({})),
        );
        assert_eq!(with_origin.status, 403);

        let with_sfs = process_http_request(
            &sample_req(
                &[
                    ("Authorization", "Bearer tok"),
                    ("Sec-Fetch-Site", "cross-site"),
                ],
                &body,
            ),
            "tok",
            false,
            |_| McpReply::Ok(json!({})),
        );
        assert_eq!(with_sfs.status, 403);
    }

    #[test]
    fn blocks_click_and_type_in_read_only_mode() {
        let click_body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "navito_click",
                "arguments": { "tab_id": 1, "selector": "#submit" }
            }
        })
        .to_string();

        let blocked = process_http_request(
            &sample_req(&[("Authorization", "Bearer tok")], &click_body),
            "tok",
            false,
            |_| panic!("No debe despachar navito_click en modo solo lectura"),
        );
        assert_eq!(blocked.status, 200);
        let parsed: Value = serde_json::from_str(&blocked.body).unwrap();
        assert_eq!(parsed["result"]["isError"], Value::Bool(true));

        let type_err = parse_tool_call(
            "navito_type",
            &json!({ "tab_id": 1, "selector": "input", "text": "hola" }),
            false,
        );
        assert!(type_err.is_err());

        let allowed = parse_tool_call(
            "navito_click",
            &json!({ "tab_id": 1, "selector": "#submit" }),
            true,
        );
        assert!(matches!(allowed, Ok(McpCommand::Click { tab_id: 1, .. })));
    }

    #[test]
    fn filters_incognito_and_internal_app_tabs() {
        let filtered = filter_mcp_tabs([
            (
                1,
                "GitHub".to_string(),
                "https://github.com".to_string(),
                false,
            ),
            (
                2,
                "Ajustes".to_string(),
                "app://settings".to_string(),
                false,
            ),
            (
                3,
                "Aviso".to_string(),
                "http://app.localhost/unsafe-warning?reason=http".to_string(),
                false,
            ),
            (
                4,
                "Privada".to_string(),
                "https://secret.example".to_string(),
                true,
            ),
            (
                5,
                "Rust".to_string(),
                "https://www.rust-lang.org".to_string(),
                false,
            ),
        ]);
        let ids: Vec<TabId> = filtered.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![1, 5]);
    }

    #[test]
    fn validates_http_and_https_urls_only() {
        assert!(validate_mcp_web_url("https://example.com").is_ok());
        assert!(validate_mcp_web_url("http://localhost:8080").is_ok());
        assert!(validate_mcp_web_url("app://settings").is_err());
        assert!(validate_mcp_web_url("file:///C:/secret.txt").is_err());
        assert!(validate_mcp_web_url("javascript:alert(1)").is_err());
    }

    #[test]
    fn roundtrips_json_rpc_initialize_and_tools_list() {
        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" });
        let init_resp = handle_jsonrpc_message(&init, false, |_| McpReply::Ok(json!({}))).unwrap();
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "navito-mcp");

        let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
        let list_resp = handle_jsonrpc_message(&list, false, |_| McpReply::Ok(json!({}))).unwrap();
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 10);
    }

    #[test]
    fn enforces_fail_closed_panel_authorization_and_origin_revocation() {
        let mut panels = AuthorizedPanels::default();
        assert_eq!(panels.len(), 0);
        assert!(!panels.is_authorized(1, "https://docs.rs/tokio", false));

        assert!(panels.toggle(2, "https://secret.example", true).is_err());
        assert!(!panels.is_authorized(2, "https://secret.example", true));
        assert!(panels.toggle(3, "app://settings", false).is_err());

        assert!(panels.toggle(1, "https://docs.rs/tokio", false).unwrap());
        assert!(panels.is_authorized(1, "https://docs.rs/serde", false));
        assert!(!panels.is_authorized(1, "https://docs.rs/serde", true));
        assert!(!panels.is_authorized(1, "https://evil.example/", false));

        assert!(!panels.revoke_on_navigation(1, "https://docs.rs/axum"));
        assert!(panels.is_authorized(1, "https://docs.rs/axum", false));

        assert!(panels.revoke_on_navigation(1, "https://other.example/home"));
        assert!(!panels.is_authorized(1, "https://other.example/home", false));
        assert_eq!(panels.len(), 0);

        assert!(panels.toggle(4, "https://github.com/rust-lang", false).unwrap());
        assert!(panels.revoke_tab(4));
        assert_eq!(panels.len(), 0);
    }

    #[test]
    fn sanitized_panel_script_excludes_passwords_hidden_cookies_and_local_storage() {
        let script = extract_content_script(2000);
        assert!(script.contains("input[type=\"password\"]"));
        assert!(script.contains("input[type=\"hidden\"]"));
        assert!(!script.contains("document.cookie"));
        assert!(!script.contains("localStorage"));

        let sel = extract_selection_script(1000);
        assert!(sel.contains("getSelection"));
    }
}
