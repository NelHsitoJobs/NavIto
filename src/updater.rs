// --- Actualización automática vía GitHub Releases con verificación SHA-256 ---

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tao::event_loop::EventLoopProxy;

use crate::addons::navito_root;
use crate::ipc::AppEvent;

pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/NelHsitoJobs/NavIto/releases/latest";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const POST_UPDATE_WAIT_ARG: &str = "--post-update-wait";
const USER_AGENT: &str = concat!("NavIto/", env!("CARGO_PKG_VERSION"));
const ACCEPT_HEADER: &str = "application/vnd.github+json";
const UPDATER_STATE_FILE: &str = "updater_state.json";
const AUTO_CHECK_COOLDOWN_SECS: i64 = 6 * 60 * 60;
const MAX_ASSET_BYTES: u64 = 150 * 1024 * 1024;
const API_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
const OLD_BINARY_NAME_WIN: &str = "navito.exe.old";
const OLD_BINARY_NAME_UNIX: &str = "navito.old";
const APPLY_SCRIPT_NAME_WIN: &str = "apply_update.ps1";
const APPLY_MSI_SCRIPT_NAME_WIN: &str = "apply_msi_update.ps1";
const MSI_LOG_FILE: &str = "navito-msi-update.log";
const UPDATE_WRAPPER_LOG_FILE: &str = "navito-update.log";
const UPDATER_LOG_FILE: &str = "updater.log";
const MAX_LOG_BYTES: u64 = 256 * 1024;
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);
const DOWNLOAD_CHUNK_BYTES: usize = 32 * 1024;

static LOG_INIT: Once = Once::new();

// --- Registro diagnóstico persistente ---

pub fn updater_log_path() -> Option<PathBuf> {
    navito_root().map(|root| root.join(UPDATER_LOG_FILE))
}

pub fn updater_log_path_string() -> Option<String> {
    updater_log_path().map(|path| path.display().to_string())
}

fn truncate_log_at(path: &Path) {
    if let Some(parent) = path.parent()
        && let Err(err) = fs::create_dir_all(parent)
    {
        eprintln!("[NavIto updater] Failed to create log directory: {err}");
        return;
    }
    match OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
    {
        Ok(mut file) => {
            let ts = unix_seconds();
            if let Err(err) = writeln!(
                file,
                "[{ts}] NavIto updater log started (v{CURRENT_VERSION})"
            ) {
                eprintln!("[NavIto updater] Failed to write log header: {err}");
            }
        }
        Err(err) => {
            eprintln!("[NavIto updater] Failed to open updater log: {err}");
        }
    }
}

pub fn init_log() {
    LOG_INIT.call_once(|| {
        if let Some(path) = updater_log_path() {
            truncate_log_at(&path);
        }
    });
}

pub fn log_line(message: &str) {
    let Some(path) = updater_log_path() else {
        return;
    };
    if let Some(parent) = path.parent()
        && let Err(err) = fs::create_dir_all(parent)
    {
        eprintln!("[NavIto updater] Failed to create log directory: {err}");
        return;
    }
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > MAX_LOG_BYTES
    {
        truncate_log_at(&path);
    }
    match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(mut file) => {
            let ts = unix_seconds();
            if let Err(err) = writeln!(file, "[{ts}] {message}") {
                eprintln!("[NavIto updater] Failed to append log line: {err}");
            }
        }
        Err(err) => {
            eprintln!("[NavIto updater] Failed to append updater log: {err}");
        }
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn build_http_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .new_agent()
}

// --- Modelos de GitHub Releases ---

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

// --- Comparación semántica de versiones ---

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = without_v.split(['-', '+']).next().unwrap_or(without_v);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(curr), Some(next)) => next > curr,
        _ => false,
    }
}

// --- Limpieza de binario previo ---

pub fn cleanup_old_binary() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    let old_name = if cfg!(target_os = "windows") {
        OLD_BINARY_NAME_WIN
    } else {
        OLD_BINARY_NAME_UNIX
    };
    let old_path = dir.join(old_name);
    if old_path.exists() {
        let _ = fs::remove_file(old_path);
    }
}

// --- Verificación SHA-256 ---

pub fn parse_sha256_sums(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash_raw) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let hash = hash_raw.trim().to_ascii_lowercase();
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let clean_name = name_raw.trim_start_matches('*');
        let file_name = Path::new(clean_name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(clean_name)
            .to_ascii_lowercase();
        map.insert(file_name, hash);
    }
    map
}

pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|err| format!("Failed to open file: {err}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 16 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|err| format!("Error reading file: {err}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    Ok(hex)
}

pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<(), String> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    let actual = compute_file_sha256(path)?;
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "SHA-256 verification failed (expected {expected}, got {actual})"
        ))
    }
}

// --- Comprobación y descarga en segundo plano ---

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
struct UpdaterState {
    #[serde(default)]
    last_checked_at: i64,
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    cached_latest_tag: Option<String>,
}

fn updater_state_path() -> Option<PathBuf> {
    navito_root().map(|root| root.join(UPDATER_STATE_FILE))
}

fn load_updater_state_from(path: &Path) -> UpdaterState {
    let Ok(raw) = fs::read_to_string(path) else {
        return UpdaterState::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_updater_state_to(path: &Path, state: &UpdaterState) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = fs::write(path, json);
    }
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn is_auto_check_on_cooldown(last_checked_at: i64, now_secs: i64, cooldown_secs: i64) -> bool {
    last_checked_at > 0 && now_secs.saturating_sub(last_checked_at) < cooldown_secs
}

pub fn should_emit_error_to_ui(manual: bool) -> bool {
    manual
}

pub fn spawn_delayed_update_check(proxy: EventLoopProxy<AppEvent>, delay: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        run_update_check(&proxy, true, false);
    });
}

pub fn spawn_update_check(proxy: EventLoopProxy<AppEvent>, auto_download: bool) {
    std::thread::spawn(move || {
        run_update_check(&proxy, auto_download, true);
    });
}

pub fn is_program_files_path(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    normalized.contains("/program files/")
        || normalized.contains("/program files (x86)/")
        || normalized.ends_with("/program files")
        || normalized.ends_with("/program files (x86)")
}

fn is_current_exe_in_program_files() -> bool {
    std::env::current_exe()
        .map(|exe| is_program_files_path(&exe))
        .unwrap_or(false)
}

pub fn calc_download_percent(downloaded: u64, total: Option<u64>) -> Option<u8> {
    let total_bytes = total?;
    if total_bytes == 0 {
        return None;
    }
    let pct = ((downloaded as u128).saturating_mul(100) / total_bytes as u128).min(100);
    Some(pct as u8)
}

#[cfg(any(target_os = "windows", test))]
pub fn escape_ps_single_quoted(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(any(target_os = "windows", test))]
pub fn build_apply_update_ps1(
    pid: u32,
    current_exe: &Path,
    old_exe: &Path,
    new_exe: &Path,
    zip_path: &Path,
    log_path: &Path,
) -> String {
    let current_esc = escape_ps_single_quoted(&current_exe.display().to_string());
    let old_esc = escape_ps_single_quoted(&old_exe.display().to_string());
    let new_esc = escape_ps_single_quoted(&new_exe.display().to_string());
    let zip_esc = escape_ps_single_quoted(&zip_path.display().to_string());
    let log_esc = escape_ps_single_quoted(&log_path.display().to_string());
    format!(
        r#"$ErrorActionPreference = 'Stop'
$logPath = '{log_esc}'
$currentExe = '{current_esc}'
$oldExe = '{old_esc}'
$newExe = '{new_esc}'
$zipPath = '{zip_esc}'
$parentPid = {pid}

function Write-UpdaterLog([string]$message) {{
    try {{
        $parentDir = Split-Path -Parent $logPath
        if ($parentDir -and -not (Test-Path -LiteralPath $parentDir)) {{
            New-Item -ItemType Directory -Path $parentDir -Force | Out-Null
        }}
        $ts = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
        Add-Content -LiteralPath $logPath -Value "[$ts] [ps1] $message" -Encoding UTF8
    }} catch {{
    }}
}}

try {{
    Write-UpdaterLog "apply_update.ps1 started (pid=$parentPid, current=$currentExe, new=$newExe, old=$oldExe)"
    Wait-Process -Id $parentPid -Timeout 20 -ErrorAction SilentlyContinue
    Write-UpdaterLog "Wait-Process finished for pid=$parentPid"

    $maxAttempts = 10
    $swapped = $false
    $lastError = $null
    for ($attempt = 1; $attempt -le $maxAttempts; $attempt++) {{
        $movedCurrentToOld = $false
        try {{
            if (Test-Path -LiteralPath $oldExe) {{
                Remove-Item -LiteralPath $oldExe -Force -ErrorAction SilentlyContinue
            }}
            if (Test-Path -LiteralPath $currentExe) {{
                Move-Item -LiteralPath $currentExe -Destination $oldExe -Force
                $movedCurrentToOld = $true
            }}
            Move-Item -LiteralPath $newExe -Destination $currentExe -Force
            $swapped = $true
            Write-UpdaterLog "Binary swap succeeded on attempt $attempt/$maxAttempts"
            break
        }} catch {{
            $lastError = $_.Exception.Message
            Write-UpdaterLog "Swap attempt $attempt/$maxAttempts failed: $lastError"
            if ($movedCurrentToOld -and -not (Test-Path -LiteralPath $currentExe) -and (Test-Path -LiteralPath $oldExe)) {{
                try {{
                    Move-Item -LiteralPath $oldExe -Destination $currentExe -Force
                    Write-UpdaterLog "Rollback restored $oldExe -> $currentExe"
                }} catch {{
                    Write-UpdaterLog "ERROR rollback failed: $($_.Exception.Message)"
                }}
            }}
            if ($attempt -lt $maxAttempts) {{
                Start-Sleep -Milliseconds 500
            }}
        }}
    }}

    if (-not $swapped) {{
        Write-UpdaterLog "FATAL: failed to swap binary after $maxAttempts attempts ($lastError)"
        exit 1
    }}

    if (Test-Path -LiteralPath $zipPath) {{
        Remove-Item -LiteralPath $zipPath -Force -ErrorAction SilentlyContinue
    }}
    Write-UpdaterLog "Relaunching unelevated via explorer.exe `"$currentExe`""
    Start-Process -FilePath 'explorer.exe' -ArgumentList "`"$currentExe`""
    Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue
}} catch {{
    Write-UpdaterLog "FATAL unhandled error: $($_.Exception.Message)"
    exit 1
}}
"#
    )
}

#[derive(Default)]
struct EmitStatusPayload {
    latest_version: Option<String>,
    release_notes: Option<String>,
    error: Option<String>,
    staged_path: Option<PathBuf>,
    downloaded_bytes: Option<u64>,
    total_bytes: Option<u64>,
    percent: Option<u8>,
    log_path: Option<String>,
}

fn emit_status(proxy: &EventLoopProxy<AppEvent>, state: &str, payload: EmitStatusPayload) {
    let log_path = payload.log_path.or_else(|| {
        if state == "error" {
            updater_log_path_string()
        } else {
            None
        }
    });
    if let Err(err) = proxy.send_event(AppEvent::UpdateStatusChanged {
        state: state.to_string(),
        current_version: CURRENT_VERSION.to_string(),
        latest_version: payload.latest_version,
        release_notes: payload.release_notes,
        error: payload.error,
        staged_path: payload.staged_path,
        downloaded_bytes: payload.downloaded_bytes,
        total_bytes: payload.total_bytes,
        percent: payload.percent,
        log_path,
    }) {
        eprintln!("[NavIto updater] Failed to dispatch UpdateStatusChanged({state}): {err}");
    }
}

#[cfg(any(target_os = "windows", test))]
pub fn strip_windows_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

#[cfg(any(target_os = "windows", test))]
pub fn normalize_windows_absolute_path(path: &Path) -> Result<PathBuf, String> {
    let abs = std::path::absolute(path).map_err(|err| {
        format!(
            "Could not resolve absolute path for {}: {err}",
            path.display()
        )
    })?;
    Ok(PathBuf::from(strip_windows_verbatim_prefix(
        &abs.to_string_lossy(),
    )))
}

#[cfg(any(target_os = "windows", test))]
pub fn encode_utf8_with_bom(content: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(3 + content.len());
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(content.as_bytes());
    bytes
}

fn select_platform_asset_for_install(
    assets: &[GithubAsset],
    #[cfg_attr(not(target_os = "windows"), allow(unused_variables))] is_program_files: bool,
) -> Option<GithubAsset> {
    #[cfg(target_os = "windows")]
    {
        let find_msi = || {
            assets
                .iter()
                .find(|a| a.name.trim().to_ascii_lowercase().ends_with(".msi"))
                .cloned()
        };
        let find_zip = || {
            assets
                .iter()
                .find(|a| a.name.trim().eq_ignore_ascii_case("navito-windows-x64.zip"))
                .cloned()
        };
        let find_exe = || {
            assets
                .iter()
                .find(|a| {
                    let lower = a.name.trim().to_ascii_lowercase();
                    lower.ends_with(".exe") && (lower.contains("setup") || lower.contains("navito"))
                })
                .cloned()
        };
        if is_program_files {
            return find_msi().or_else(find_zip).or_else(find_exe);
        }
        find_zip().or_else(find_exe).or_else(find_msi)
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(zip_asset) = assets
            .iter()
            .find(|a| a.name.trim().eq_ignore_ascii_case("navito-linux-x64.zip"))
        {
            return Some(zip_asset.clone());
        }
        assets
            .iter()
            .find(|a| {
                let lower = a.name.trim().to_ascii_lowercase();
                lower.ends_with(".appimage") || lower.ends_with(".deb")
            })
            .cloned()
    }
}

fn select_checksums_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    assets
        .iter()
        .find(|a| a.name.trim().eq_ignore_ascii_case("SHA256SUMS.txt"))
}

fn normalize_release_notes(body: Option<String>) -> Option<String> {
    body.map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

fn updates_dir_for(version: &str) -> Result<PathBuf, String> {
    let clean_ver = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect::<String>();
    let base = navito_root()
        .map(|root| root.join("updates"))
        .unwrap_or_else(|| std::env::temp_dir().join("navito_updates"));
    let dir = base.join(if clean_ver.is_empty() {
        "latest"
    } else {
        &clean_ver
    });
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    Ok(dir)
}

fn download_to_path<F>(url: &str, dest: &Path, mut on_progress: F) -> Result<u64, String>
where
    F: FnMut(u64, Option<u64>, Option<u8>),
{
    let agent = build_http_agent(DOWNLOAD_TIMEOUT);
    let mut resp = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|err| format!("Error downloading file: {err}"))?;
    let total_bytes = resp
        .headers()
        .get("content-length")
        .and_then(|val| val.to_str().ok())
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|&n| n > 0);
    if let Some(total) = total_bytes
        && total > MAX_ASSET_BYTES
    {
        return Err("Update archive exceeds maximum allowed size".to_string());
    }

    let mut reader = resp.body_mut().as_reader().take(MAX_ASSET_BYTES + 1);
    let mut file =
        File::create(dest).map_err(|err| format!("Failed to create destination file: {err}"))?;
    let mut buf = [0_u8; DOWNLOAD_CHUNK_BYTES];
    let mut written: u64 = 0;
    let mut last_emit = Instant::now();
    let mut last_percent = calc_download_percent(0, total_bytes);
    on_progress(0, total_bytes, last_percent);

    loop {
        let read = reader
            .read(&mut buf)
            .map_err(|err| format!("Error saving download: {err}"))?;
        if read == 0 {
            break;
        }
        written = written.saturating_add(read as u64);
        if written > MAX_ASSET_BYTES {
            drop(file);
            if let Err(rm_err) = fs::remove_file(dest) {
                log_line(&format!(
                    "WARN failed to remove oversized temp download {}: {rm_err}",
                    dest.display()
                ));
            }
            return Err("Update archive exceeds maximum allowed size".to_string());
        }
        file.write_all(&buf[..read])
            .map_err(|err| format!("Error saving download: {err}"))?;

        let percent = calc_download_percent(written, total_bytes);
        let elapsed = last_emit.elapsed();
        if elapsed >= PROGRESS_EMIT_INTERVAL || percent != last_percent {
            on_progress(written, total_bytes, percent);
            last_emit = Instant::now();
            last_percent = percent;
        }
    }

    file.flush()
        .map_err(|err| format!("Error flushing download file: {err}"))?;
    let final_percent = calc_download_percent(written, total_bytes.or(Some(written)));
    on_progress(written, total_bytes.or(Some(written)), final_percent);
    Ok(written)
}

fn run_update_check(proxy: &EventLoopProxy<AppEvent>, auto_download: bool, manual: bool) {
    init_log();
    let now = now_unix_secs();
    let state_path = updater_state_path();
    let mut state = state_path
        .as_deref()
        .map(load_updater_state_from)
        .unwrap_or_default();

    if !manual && is_auto_check_on_cooldown(state.last_checked_at, now, AUTO_CHECK_COOLDOWN_SECS) {
        log_line(&format!(
            "Skipping automatic update check (cooldown active; last_checked_at={}, now={now})",
            state.last_checked_at
        ));
        return;
    }

    let in_program_files = is_current_exe_in_program_files();
    log_line(&format!(
        "Starting update check (current=v{CURRENT_VERSION}, auto_download={auto_download}, manual={manual}, program_files={in_program_files})"
    ));
    if manual {
        emit_status(proxy, "checking", EmitStatusPayload::default());
    }

    let api_cfg = ureq::Agent::config_builder()
        .timeout_global(Some(API_TIMEOUT))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = api_cfg.into();
    log_line(&format!("GET {GITHUB_LATEST_RELEASE_URL}"));
    let mut req = agent
        .get(GITHUB_LATEST_RELEASE_URL)
        .header("User-Agent", USER_AGENT)
        .header("Accept", ACCEPT_HEADER);
    if let Some(etag) = state.etag.as_deref()
        && !etag.trim().is_empty()
    {
        req = req.header("If-None-Match", etag.trim());
    }
    let mut resp = match req.call() {
        Ok(r) => r,
        Err(err) => {
            let msg = format!("Could not reach GitHub Releases: {err}");
            log_line(&format!("ERROR network/HTTP: {msg}"));
            if should_emit_error_to_ui(manual) {
                emit_status(
                    proxy,
                    "error",
                    EmitStatusPayload {
                        error: Some(msg),
                        ..Default::default()
                    },
                );
            }
            return;
        }
    };

    let status_code = resp.status().as_u16();
    log_line(&format!("HTTP status received: {status_code}"));

    if status_code == 304 {
        state.last_checked_at = now;
        if let Some(path) = state_path.as_deref() {
            save_updater_state_to(path, &state);
        }
        log_line("GitHub Releases returned 304 Not Modified (quota preserved)");
        if manual {
            emit_status(proxy, "up_to_date", EmitStatusPayload::default());
        }
        return;
    }

    if !(200..300).contains(&status_code) {
        let msg = format!("Could not reach GitHub Releases: http status: {status_code}");
        log_line(&format!("ERROR network/HTTP: {msg}"));
        if status_code == 403 || status_code == 429 {
            state.last_checked_at = now;
            if let Some(path) = state_path.as_deref() {
                save_updater_state_to(path, &state);
            }
        }
        if should_emit_error_to_ui(manual) {
            emit_status(
                proxy,
                "error",
                EmitStatusPayload {
                    error: Some(msg),
                    ..Default::default()
                },
            );
        }
        return;
    }

    if let Some(etag) = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        state.etag = Some(etag.to_string());
    }
    state.last_checked_at = now;

    let body_text = match resp.body_mut().read_to_string() {
        Ok(text) => text,
        Err(err) => {
            let msg = format!("Error reading GitHub Releases response: {err}");
            log_line(&format!("ERROR read body: {msg}"));
            if should_emit_error_to_ui(manual) {
                emit_status(
                    proxy,
                    "error",
                    EmitStatusPayload {
                        error: Some(msg),
                        ..Default::default()
                    },
                );
            }
            return;
        }
    };
    log_line(&format!(
        "JSON response received ({} bytes)",
        body_text.len()
    ));

    let release: GithubRelease = match serde_json::from_str(&body_text) {
        Ok(rel) => rel,
        Err(err) => {
            let msg = format!("Invalid GitHub Releases response: {err}");
            log_line(&format!("ERROR JSON parse: {msg}"));
            if should_emit_error_to_ui(manual) {
                emit_status(
                    proxy,
                    "error",
                    EmitStatusPayload {
                        error: Some(msg),
                        ..Default::default()
                    },
                );
            }
            return;
        }
    };

    state.cached_latest_tag = Some(release.tag_name.trim().to_string());
    if let Some(path) = state_path.as_deref() {
        save_updater_state_to(path, &state);
    }

    let latest = release.tag_name.trim().to_string();
    let notes = normalize_release_notes(release.body);
    let asset_names: Vec<&str> = release.assets.iter().map(|a| a.name.as_str()).collect();
    log_line(&format!(
        "Release detected: tag='{latest}', notes_len={}, assets={asset_names:?}",
        notes.as_ref().map(String::len).unwrap_or(0)
    ));

    let newer = is_newer_version(CURRENT_VERSION, &latest);
    log_line(&format!(
        "SemVer check: current={:?} vs latest={:?} => newer={newer}",
        parse_semver(CURRENT_VERSION),
        parse_semver(&latest)
    ));
    if !newer {
        log_line("No newer version found; state=up_to_date");
        emit_status(
            proxy,
            "up_to_date",
            EmitStatusPayload {
                latest_version: Some(latest),
                release_notes: notes,
                ..Default::default()
            },
        );
        return;
    }

    if !auto_download {
        log_line("Update available without auto-download; state=available");
        emit_status(
            proxy,
            "available",
            EmitStatusPayload {
                latest_version: Some(latest),
                release_notes: notes,
                ..Default::default()
            },
        );
        return;
    }

    let Some(asset) = select_platform_asset_for_install(&release.assets, in_program_files) else {
        let msg = "Release does not include a compatible package for this platform".to_string();
        log_line(&format!("ERROR asset: {msg}"));
        emit_status(
            proxy,
            "error",
            EmitStatusPayload {
                latest_version: Some(latest),
                release_notes: notes,
                error: Some(msg),
                ..Default::default()
            },
        );
        return;
    };
    log_line(&format!("Asset selected: {}", asset.name));

    let Some(sums_asset) = select_checksums_asset(&release.assets) else {
        let msg = "Missing SHA256SUMS.txt in release; download aborted for security".to_string();
        log_line(&format!("ERROR checksums: {msg}"));
        emit_status(
            proxy,
            "error",
            EmitStatusPayload {
                latest_version: Some(latest),
                release_notes: notes,
                error: Some(msg),
                ..Default::default()
            },
        );
        return;
    };
    log_line(&format!("SHA-256 asset selected: {}", sums_asset.name));

    emit_status(
        proxy,
        "downloading",
        EmitStatusPayload {
            latest_version: Some(latest.clone()),
            release_notes: notes.clone(),
            downloaded_bytes: Some(0),
            total_bytes: None,
            percent: Some(0),
            ..Default::default()
        },
    );

    let sums_text = match agent
        .get(&sums_asset.browser_download_url)
        .header("User-Agent", USER_AGENT)
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
    {
        Ok(t) => t,
        Err(err) => {
            let msg = format!("Failed to download SHA256SUMS.txt: {err}");
            log_line(&format!("ERROR SHA256SUMS download: {msg}"));
            emit_status(
                proxy,
                "error",
                EmitStatusPayload {
                    latest_version: Some(latest),
                    release_notes: notes,
                    error: Some(msg),
                    ..Default::default()
                },
            );
            return;
        }
    };

    let sums = parse_sha256_sums(&sums_text);
    let asset_key = asset.name.trim().to_ascii_lowercase();
    let Some(expected_hash) = sums.get(&asset_key) else {
        let keys: Vec<&String> = sums.keys().collect();
        let msg = format!("SHA256SUMS.txt does not contain hash for {}", asset.name);
        log_line(&format!("ERROR missing checksum: {msg} (keys={keys:?})"));
        emit_status(
            proxy,
            "error",
            EmitStatusPayload {
                latest_version: Some(latest),
                release_notes: notes,
                error: Some(msg),
                ..Default::default()
            },
        );
        return;
    };
    log_line(&format!("Hash esperado para {asset_key}: {expected_hash}"));

    let dir = match updates_dir_for(&latest) {
        Ok(d) => d,
        Err(err) => {
            log_line(&format!("ERROR creando carpeta de actualizaciones: {err}"));
            emit_status(
                proxy,
                "error",
                EmitStatusPayload {
                    latest_version: Some(latest),
                    release_notes: notes,
                    error: Some(err),
                    ..Default::default()
                },
            );
            return;
        }
    };

    let dest = dir.join(asset.name.trim());
    log_line(&format!("Descargando paquete hacia {}", dest.display()));
    let written = match download_to_path(
        &asset.browser_download_url,
        &dest,
        |downloaded, total, percent| {
            emit_status(
                proxy,
                "downloading",
                EmitStatusPayload {
                    latest_version: Some(latest.clone()),
                    release_notes: notes.clone(),
                    downloaded_bytes: Some(downloaded),
                    total_bytes: total,
                    percent,
                    ..Default::default()
                },
            );
        },
    ) {
        Ok(bytes) => bytes,
        Err(err) => {
            if dest.exists()
                && let Err(rm_err) = fs::remove_file(&dest)
            {
                log_line(&format!(
                    "WARN failed to clean partial download {}: {rm_err}",
                    dest.display()
                ));
            }
            log_line(&format!("ERROR descarga paquete: {err}"));
            emit_status(
                proxy,
                "error",
                EmitStatusPayload {
                    latest_version: Some(latest),
                    release_notes: notes,
                    error: Some(err),
                    ..Default::default()
                },
            );
            return;
        }
    };
    log_line(&format!("Package downloaded ({written} bytes)"));

    emit_status(
        proxy,
        "verifying",
        EmitStatusPayload {
            latest_version: Some(latest.clone()),
            release_notes: notes.clone(),
            downloaded_bytes: Some(written),
            total_bytes: Some(written),
            percent: Some(100),
            ..Default::default()
        },
    );

    if let Err(err) = verify_file_sha256(&dest, expected_hash) {
        if let Err(rm_err) = fs::remove_file(&dest) {
            log_line(&format!(
                "WARN failed to remove unverified package {}: {rm_err}",
                dest.display()
            ));
        }
        log_line(&format!("ERROR SHA-256 verification: {err}"));
        emit_status(
            proxy,
            "error",
            EmitStatusPayload {
                latest_version: Some(latest),
                release_notes: notes,
                error: Some(err),
                ..Default::default()
            },
        );
        return;
    }

    log_line(&format!(
        "SHA-256 verified successfully; update ready at {}",
        dest.display()
    ));
    emit_status(
        proxy,
        "ready",
        EmitStatusPayload {
            latest_version: Some(latest),
            release_notes: notes,
            staged_path: Some(dest),
            downloaded_bytes: Some(written),
            total_bytes: Some(written),
            percent: Some(100),
            ..Default::default()
        },
    );
}

type StagedCandidate = (Option<(u64, u64, u64)>, u8, SystemTime, PathBuf);

// --- Limpieza de artefactos obsoletos ---

const STALE_UPDATE_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

fn is_ignorable_cleanup_error(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
    )
}

fn cleanup_stale_update_artifacts_in(
    exe_path: Option<&Path>,
    updates_dir: Option<&Path>,
    current_version: &str,
    max_age: Duration,
    now: SystemTime,
) -> usize {
    let mut removed = 0usize;

    if let Some(parent) = exe_path.and_then(Path::parent) {
        for old_name in [OLD_BINARY_NAME_WIN, OLD_BINARY_NAME_UNIX] {
            let old_path = parent.join(old_name);
            match fs::remove_file(&old_path) {
                Ok(()) => removed += 1,
                Err(err) if is_ignorable_cleanup_error(&err) => {}
                Err(err) => {
                    eprintln!(
                        "[NavIto updater] Failed to remove old binary {}: {err}",
                        old_path.display()
                    );
                }
            }
        }
    }

    let current_ver = parse_semver(current_version);
    if let Some(dir) = updates_dir
        && let Ok(entries) = fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.eq_ignore_ascii_case(UPDATER_LOG_FILE) {
                continue;
            }
            let path = entry.path();
            let entry_ver = parse_semver(&name);
            let is_older = match (entry_ver, current_ver) {
                (Some(e_ver), Some(c_ver)) => e_ver < c_ver,
                _ => false,
            };
            let is_expired = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|modified| now.duration_since(modified).ok())
                .map(|age| age > max_age)
                .unwrap_or(false);

            if !is_older && !is_expired {
                continue;
            }

            let res = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            match res {
                Ok(()) => removed += 1,
                Err(err) if is_ignorable_cleanup_error(&err) => {}
                Err(err) => {
                    eprintln!(
                        "[NavIto updater] Failed to remove stale artifact {}: {err}",
                        path.display()
                    );
                }
            }
        }
    }

    removed
}

pub fn cleanup_stale_update_artifacts() {
    let exe_path = std::env::current_exe().ok();
    let updates_dir = navito_root()
        .map(|root| root.join("updates"))
        .or_else(|| Some(std::env::temp_dir().join("navito_updates")));
    let removed = cleanup_stale_update_artifacts_in(
        exe_path.as_deref(),
        updates_dir.as_deref(),
        CURRENT_VERSION,
        STALE_UPDATE_MAX_AGE,
        SystemTime::now(),
    );
    if removed > 0 {
        log_line(&format!(
            "Cleaned up {removed} stale update artifact(s) on startup"
        ));
    }
}

// --- Aplicación de actualización y reinicio ---

pub fn find_staged_update() -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Some(root) = navito_root() {
        roots.push(root.join("updates"));
    }
    roots.push(std::env::temp_dir().join("navito_updates"));

    let in_program_files = is_current_exe_in_program_files();
    let mut candidates: Vec<StagedCandidate> = Vec::new();
    for root in roots {
        collect_staged_candidates_for_install(&root, &mut candidates, 0, in_program_files);
    }
    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
    });
    candidates.into_iter().next().map(|(_, _, _, path)| path)
}

fn collect_staged_candidates_for_install(
    dir: &Path,
    out: &mut Vec<StagedCandidate>,
    depth: u8,
    is_program_files: bool,
) {
    if depth > 2 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_staged_candidates_for_install(&path, out, depth + 1, is_program_files);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let priority = if cfg!(target_os = "windows") && is_program_files {
            match ext.as_str() {
                "msi" => 3,
                "zip" => 2,
                "exe" => 1,
                _ => continue,
            }
        } else {
            match ext.as_str() {
                "zip" => 3,
                "exe" => 2,
                "msi" => 1,
                _ => continue,
            }
        };
        let ver = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .and_then(parse_semver);
        if let Some(current_ver) = parse_semver(CURRENT_VERSION)
            && let Some(candidate_ver) = ver
            && candidate_ver <= current_ver
        {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        out.push((ver, priority, modified, path));
    }
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(".navito_write_probe");
    match File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(probe);
            true
        }
        Err(_) => false,
    }
}

pub fn apply_staged_update_and_restart(staged_path: &Path) -> Result<bool, String> {
    init_log();
    log_line(&format!("Applying update from {}", staged_path.display()));
    if !staged_path.exists() {
        let msg = format!("Update file not found: {}", staged_path.display());
        log_line(&format!("ERROR apply: {msg}"));
        return Err(msg);
    }
    let ext = staged_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    {
        if ext == "zip" {
            let current_exe = std::env::current_exe()
                .map_err(|err| format!("Could not resolve current executable path: {err}"))?;
            let exe_dir = current_exe
                .parent()
                .ok_or_else(|| "Could not resolve executable directory".to_string())?;
            return apply_zip_inplace(staged_path, &current_exe, exe_dir);
        }
        if ext == "exe" {
            return launch_windows_installer_exe(staged_path);
        }
        if ext == "msi" {
            return launch_windows_installer_msi(staged_path);
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if ext == "zip" {
            let current_exe = std::env::current_exe()
                .map_err(|err| format!("Could not resolve current executable path: {err}"))?;
            let exe_dir = current_exe
                .parent()
                .ok_or_else(|| "Could not resolve executable directory".to_string())?;
            if is_dir_writable(exe_dir) {
                return apply_zip_inplace(staged_path, &current_exe, exe_dir);
            }
            return Err("Insufficient permissions to replace current binary".to_string());
        }
    }

    Err(format!(
        "Unsupported update format: {}",
        staged_path.display()
    ))
}

fn extract_binary_from_zip(zip_path: &Path, dest_path: &Path) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|err| format!("Could not open ZIP: {err}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|err| format!("Invalid ZIP: {err}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|err| format!("Error reading ZIP entry: {err}"))?;
        if entry.is_dir() {
            continue;
        }
        let lower_name = Path::new(entry.name())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_match = if cfg!(target_os = "windows") {
            lower_name.ends_with(".exe")
        } else {
            lower_name == "navito"
        };
        if is_match {
            if let Some(parent) = dest_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let mut out = File::create(dest_path)
                .map_err(|err| format!("Could not write new binary: {err}"))?;
            io::copy(&mut entry, &mut out)
                .map_err(|err| format!("Error extracting binary: {err}"))?;
            return Ok(());
        }
    }

    let expected = if cfg!(target_os = "windows") {
        "an .exe file"
    } else {
        "the navito binary"
    };
    Err(format!("ZIP archive does not contain {expected}"))
}

fn apply_zip_inplace(zip_path: &Path, current_exe: &Path, exe_dir: &Path) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        apply_zip_windows(zip_path, current_exe, exe_dir, !is_dir_writable(exe_dir))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let new_exe = exe_dir.join("navito.new");
        extract_binary_from_zip(zip_path, &new_exe)?;

        let old_exe = exe_dir.join(OLD_BINARY_NAME_UNIX);
        if old_exe.exists()
            && let Err(err) = fs::remove_file(&old_exe)
        {
            log_line(&format!(
                "WARN failed to remove previous binary {}: {err}",
                old_exe.display()
            ));
        }

        if let Err(err) = fs::rename(current_exe, &old_exe) {
            if let Err(rm_err) = fs::remove_file(&new_exe) {
                log_line(&format!(
                    "WARN failed to clean staged binary {}: {rm_err}",
                    new_exe.display()
                ));
            }
            return Err(format!("Could not back up current executable: {err}"));
        }
        if let Err(err) = fs::rename(&new_exe, current_exe) {
            if let Err(rb_err) = fs::rename(&old_exe, current_exe) {
                log_line(&format!(
                    "ERROR rollback failed restoring {}: {rb_err}",
                    current_exe.display()
                ));
            }
            if let Err(rm_err) = fs::remove_file(&new_exe) {
                log_line(&format!(
                    "WARN failed to clean staged binary {}: {rm_err}",
                    new_exe.display()
                ));
            }
            return Err(format!("Could not activate new binary: {err}"));
        }

        if let Err(err) = fs::remove_file(zip_path) {
            log_line(&format!(
                "WARN failed to remove update archive {}: {err}",
                zip_path.display()
            ));
        }
        spawn_delayed_relaunch(current_exe)?;
        Ok(true)
    }
}

#[cfg(not(target_os = "windows"))]
fn spawn_delayed_relaunch(exe_path: &Path) -> Result<(), String> {
    Command::new(exe_path)
        .arg(POST_UPDATE_WAIT_ARG)
        .spawn()
        .map_err(|err| format!("Could not restart NavIto: {err}"))?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn shell_execute_runas(file: &str, params: &str) -> Result<(), String> {
    use std::ffi::c_void;
    use std::ptr;

    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    fn to_wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    const SW_HIDE: i32 = 0;
    let verb = to_wide("runas");
    let wide_file = to_wide(file);
    let wide_params = to_wide(params);
    let res = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            wide_file.as_ptr(),
            wide_params.as_ptr(),
            ptr::null(),
            SW_HIDE,
        )
    };
    if res > 32 {
        Ok(())
    } else {
        Err(format!(
            "Administrator permission denied for update (code {res})"
        ))
    }
}

#[cfg(target_os = "windows")]
fn apply_zip_windows(
    zip_path: &Path,
    current_exe: &Path,
    exe_dir: &Path,
    elevated: bool,
) -> Result<bool, String> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

    let stage_dir = zip_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let staged_new_exe = stage_dir.join("navito.exe.new");
    extract_binary_from_zip(zip_path, &staged_new_exe)?;

    let old_exe = exe_dir.join(OLD_BINARY_NAME_WIN);
    let log_path = updater_log_path().unwrap_or_else(|| stage_dir.join(UPDATER_LOG_FILE));
    let script_path = stage_dir.join(APPLY_SCRIPT_NAME_WIN);
    let script_content = build_apply_update_ps1(
        std::process::id(),
        current_exe,
        &old_exe,
        &staged_new_exe,
        zip_path,
        &log_path,
    );
    let script_bytes = encode_utf8_with_bom(&script_content);
    fs::write(&script_path, script_bytes)
        .map_err(|err| format!("Failed to write update helper script: {err}"))?;

    let params = format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\"",
        script_path.display()
    );
    log_line(&format!(
        "Launching portable update script (elevated={elevated}): powershell.exe {params}"
    ));

    if elevated {
        let res = shell_execute_runas("powershell.exe", &params);
        match &res {
            Ok(()) => log_line("Elevated powershell.exe launched successfully"),
            Err(err) => log_line(&format!("ERROR launching elevated powershell.exe: {err}")),
        }
        res?;
        return Ok(true);
    }

    let spawned = Command::new("powershell.exe")
        .raw_arg(&params)
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB)
        .spawn();
    match spawned {
        Ok(child) => {
            log_line(&format!(
                "Portable update script started with PID {}",
                child.id()
            ));
            Ok(true)
        }
        Err(first_err) => {
            log_line(&format!(
                "WARN breakaway spawn failed ({first_err}); retrying without breakaway"
            ));
            match Command::new("powershell.exe")
                .raw_arg(&params)
                .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
                .spawn()
            {
                Ok(child) => {
                    log_line(&format!(
                        "Portable update script started (fallback) with PID {}",
                        child.id()
                    ));
                    Ok(true)
                }
                Err(second_err) => {
                    let msg = format!("Could not launch update script: {second_err}");
                    log_line(&format!("ERROR {msg}"));
                    Err(msg)
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn launch_windows_installer_exe(path: &Path) -> Result<bool, String> {
    let abs_path = match normalize_windows_absolute_path(path) {
        Ok(p) => p,
        Err(err) => {
            log_line(&format!("ERROR normalizing EXE installer path: {err}"));
            return Err(err);
        }
    };
    log_line(&format!(
        "Launching EXE installer: \"{}\" /S",
        abs_path.display()
    ));
    let spawned = Command::new(&abs_path).arg("/S").spawn();
    if let Ok(child) = spawned {
        log_line(&format!("EXE installer launched with PID {}", child.id()));
        return Ok(true);
    }
    let res = shell_execute_runas(&abs_path.display().to_string(), "/S");
    match &res {
        Ok(()) => log_line("Elevated EXE installer launched successfully"),
        Err(err) => log_line(&format!("ERROR launching EXE installer: {err}")),
    }
    res?;
    Ok(true)
}

#[cfg(any(target_os = "windows", test))]
pub fn build_apply_msi_update_ps1() -> String {
    r#"param(
    [int]$TargetPid,
    [string]$MsiPath,
    [string]$ExePath,
    [string]$LogPath,
    [string]$MsiLogPath
)

$ErrorActionPreference = 'Stop'

function Write-UpdaterLog([string]$message) {
    try {
        $parentDir = Split-Path -Parent $LogPath
        if ($parentDir -and -not (Test-Path -LiteralPath $parentDir)) {
            New-Item -ItemType Directory -Path $parentDir -Force | Out-Null
        }
        $ts = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
        Add-Content -LiteralPath $LogPath -Value "[$ts] [msi-ps1] $message" -Encoding UTF8
    } catch {
    }
}

try {
    Write-UpdaterLog "apply_msi_update.ps1 started (pid=$TargetPid, msi=$MsiPath, exe=$ExePath, msiLog=$MsiLogPath)"

    $pollMs = 250
    $timeoutSeconds = 15
    $timeoutMs = $timeoutSeconds * 1000
    $elapsedMs = 0
    while ($TargetPid -gt 0 -and $elapsedMs -lt $timeoutMs) {
        if (-not (Get-Process -Id $TargetPid -ErrorAction SilentlyContinue)) {
            break
        }
        Start-Sleep -Milliseconds $pollMs
        $elapsedMs += $pollMs
    }
    Write-UpdaterLog "PID wait finished (pid=$TargetPid, elapsedMs=$elapsedMs)"

    $msiArgs = @('/i', ('"' + $MsiPath + '"'), '/passive', '/norestart', '/l*v', ('"' + $MsiLogPath + '"'))
    $proc = Start-Process -FilePath 'msiexec.exe' -ArgumentList $msiArgs -Wait -PassThru
    $exitCode = if ($null -ne $proc) { $proc.ExitCode } else { -1 }
    $global:LASTEXITCODE = $exitCode

    if ($exitCode -eq 0) {
        Write-UpdaterLog "MSI installation succeeded (ExitCode=0)"
    } elseif ($exitCode -eq 3010) {
        Write-UpdaterLog "MSI installation succeeded; restart required (ExitCode=3010)"
    } else {
        Write-UpdaterLog "MSI installation failed or canceled (ExitCode=$exitCode)"
    }

    if ($exitCode -eq 0 -or $exitCode -eq 3010) {
        if ($ExePath -and (Test-Path -LiteralPath $ExePath)) {
            Write-UpdaterLog "Relaunching unelevated via explorer.exe `"$ExePath`""
            Start-Process -FilePath 'explorer.exe' -ArgumentList ('"' + $ExePath + '"')
        } else {
            Write-UpdaterLog "WARN executable not found for relaunch: $ExePath"
        }
    }
} catch {
    Write-UpdaterLog "ERROR running msiexec.exe: $($_.Exception.Message)"
} finally {
    if ($MyInvocation.MyCommand.Path) {
        Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue
    }
}
"#
    .to_string()
}

#[cfg(any(target_os = "windows", test))]
fn quote_win_cmdline_arg(label: &str, value: &str) -> Result<String, String> {
    if value.is_empty() {
        return Err(format!("{label} cannot be empty"));
    }
    if value.contains('"') || value.chars().any(char::is_control) {
        return Err(format!(
            "{label} contains forbidden characters (quote or control character)"
        ));
    }
    if value.ends_with('\\') {
        return Err(format!("{label} must not end with a trailing backslash"));
    }
    Ok(format!("\"{value}\""))
}

#[cfg(any(target_os = "windows", test))]
pub fn build_apply_msi_ps_params(
    script_path: &Path,
    target_pid: u32,
    msi_path: &Path,
    exe_path: &Path,
    log_path: &Path,
    msi_log_path: &Path,
) -> Result<String, String> {
    let script_arg = quote_win_cmdline_arg("script_path", &script_path.to_string_lossy())?;
    let msi_arg = quote_win_cmdline_arg("msi_path", &msi_path.to_string_lossy())?;
    let exe_arg = quote_win_cmdline_arg("exe_path", &exe_path.to_string_lossy())?;
    let log_arg = quote_win_cmdline_arg("log_path", &log_path.to_string_lossy())?;
    let msi_log_arg = quote_win_cmdline_arg("msi_log_path", &msi_log_path.to_string_lossy())?;
    Ok(format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File {script_arg} -TargetPid {target_pid} -MsiPath {msi_arg} -ExePath {exe_arg} -LogPath {log_arg} -MsiLogPath {msi_log_arg}"
    ))
}

pub fn should_elevate_msi_install(exe_path: &Path, exe_dir_writable: bool) -> bool {
    is_program_files_path(exe_path) || !exe_dir_writable
}

#[cfg(target_os = "windows")]
fn launch_windows_installer_msi(path: &Path) -> Result<bool, String> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

    let abs_path = match normalize_windows_absolute_path(path) {
        Ok(p) => p,
        Err(err) => {
            log_line(&format!("ERROR normalizing MSI installer path: {err}"));
            return Err(err);
        }
    };
    let current_exe = std::env::current_exe()
        .map_err(|err| format!("Could not resolve current executable path: {err}"))?;
    let exe_path = match normalize_windows_absolute_path(&current_exe) {
        Ok(p) => p,
        Err(err) => {
            log_line(&format!("ERROR normalizing current executable path: {err}"));
            return Err(err);
        }
    };
    let script_dir = navito_root()
        .map(|root| root.join("updates"))
        .or_else(|| abs_path.parent().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir);
    if let Err(err) = fs::create_dir_all(&script_dir) {
        let msg = format!("Failed to create MSI helper directory: {err}");
        log_line(&format!("ERROR {msg}"));
        return Err(msg);
    }

    let script_path = normalize_windows_absolute_path(&script_dir.join(APPLY_MSI_SCRIPT_NAME_WIN))?;
    let temp_dir = std::env::temp_dir();
    let msi_log_path = normalize_windows_absolute_path(&temp_dir.join(MSI_LOG_FILE))?;
    let log_path = normalize_windows_absolute_path(&temp_dir.join(UPDATE_WRAPPER_LOG_FILE))?;

    let script_bytes = encode_utf8_with_bom(&build_apply_msi_update_ps1());
    if let Err(err) = fs::write(&script_path, script_bytes) {
        let msg = format!("Failed to write MSI helper script: {err}");
        log_line(&format!("ERROR {msg}"));
        return Err(msg);
    }

    let params = match build_apply_msi_ps_params(
        &script_path,
        std::process::id(),
        &abs_path,
        &exe_path,
        &log_path,
        &msi_log_path,
    ) {
        Ok(p) => p,
        Err(err) => {
            if let Err(rm_err) = fs::remove_file(&script_path) {
                log_line(&format!(
                    "WARN failed to remove MSI helper script {}: {rm_err}",
                    script_path.display()
                ));
            }
            log_line(&format!("ERROR building MSI helper arguments: {err}"));
            return Err(err);
        }
    };

    let exe_dir_writable = exe_path.parent().is_some_and(is_dir_writable);
    let elevated = should_elevate_msi_install(&exe_path, exe_dir_writable);
    log_line(&format!(
        "Launching MSI update wrapper (elevated={elevated}): powershell.exe {params}"
    ));
    let res: Result<(), String> = if elevated {
        shell_execute_runas("powershell.exe", &params)
    } else {
        match Command::new("powershell.exe")
            .raw_arg(&params)
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB)
            .spawn()
        {
            Ok(child) => {
                log_line(&format!(
                    "Per-user MSI update wrapper started with PID {}",
                    child.id()
                ));
                Ok(())
            }
            Err(first_err) => {
                log_line(&format!(
                    "WARN MSI wrapper breakaway spawn failed ({first_err}); retrying without breakaway"
                ));
                Command::new("powershell.exe")
                    .raw_arg(&params)
                    .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
                    .spawn()
                    .map(|child| {
                        log_line(&format!(
                            "Per-user MSI update wrapper started (fallback) with PID {}",
                            child.id()
                        ));
                    })
                    .map_err(|err| format!("Failed to launch per-user MSI wrapper: {err}"))
            }
        }
    };
    match &res {
        Ok(()) => log_line("MSI update wrapper launched successfully; exiting NavIto cleanly"),
        Err(err) => {
            log_line(&format!("ERROR launching MSI update wrapper: {err}"));
            if let Err(rm_err) = fs::remove_file(&script_path) {
                log_line(&format!(
                    "WARN failed to remove MSI helper script {}: {rm_err}",
                    script_path.display()
                ));
            }
        }
    }
    res?;
    Ok(true)
}

// --- Pruebas unitarias del actualizador ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_correctly() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.7", "v0.2.0"));
        assert!(is_newer_version("0.9.0", "0.10.0"));
        assert!(is_newer_version("0.2.0", "0.10.0"));
        assert!(is_newer_version("v0.1.3-alpha", "v0.1.4"));
        assert!(!is_newer_version("0.1.4", "0.1.4"));
        assert!(!is_newer_version("v0.2.0", "0.1.9"));
        assert!(!is_newer_version("invalid", "0.1.4"));
    }

    #[test]
    fn deserializes_release_with_null_or_empty_body_and_case_insensitive_assets() {
        let with_null = r#"{
            "tag_name": "v0.2.0",
            "body": null,
            "assets": [
                { "name": "NAVITO-WINDOWS-X64.ZIP", "browser_download_url": "https://example.com/app.zip" },
                { "name": "sha256sums.txt", "browser_download_url": "https://example.com/sums.txt" }
            ]
        }"#;
        let rel: GithubRelease = serde_json::from_str(with_null).unwrap();
        assert_eq!(rel.tag_name, "v0.2.0");
        assert_eq!(normalize_release_notes(rel.body), None);
        assert!(select_platform_asset_for_install(&rel.assets, false).is_some());
        assert!(select_checksums_asset(&rel.assets).is_some());

        let with_empty = r#"{ "tag_name": "v0.2.1", "body": "   ", "assets": [] }"#;
        let rel_empty: GithubRelease = serde_json::from_str(with_empty).unwrap();
        assert_eq!(normalize_release_notes(rel_empty.body), None);
    }

    #[test]
    fn parses_and_verifies_sha256sums() {
        let sample = "\
# Checksums de release
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  navito-windows-x64.zip
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *NavIto-Setup.exe
bad_line_ignored
";
        let map = parse_sha256_sums(sample);
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get("navito-windows-x64.zip").map(String::as_str),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert!(map.contains_key("navito-setup.exe"));

        let temp_file = std::env::temp_dir().join("navito_sha256_test_empty.bin");
        fs::write(&temp_file, b"").unwrap();
        assert!(
            verify_file_sha256(
                &temp_file,
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
            )
            .is_ok()
        );
        assert!(
            verify_file_sha256(
                &temp_file,
                "0000000000000000000000000000000000000000000000000000000000000000"
            )
            .is_err()
        );
        let _ = fs::remove_file(&temp_file);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn extracts_first_nested_exe_case_insensitively() {
        use std::io::Write;

        let zip_path = std::env::temp_dir().join("navito_test_nested_exe.zip");
        let out_path = std::env::temp_dir().join("navito_test_extracted.exe");
        {
            let file = File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.add_directory("bin/", opts).unwrap();
            zip.start_file("bin/NavIto-Portable.EXE", opts).unwrap();
            zip.write_all(b"MZ-test").unwrap();
            zip.finish().unwrap();
        }
        extract_binary_from_zip(&zip_path, &out_path).unwrap();
        assert_eq!(fs::read(&out_path).unwrap(), b"MZ-test");
        let _ = fs::remove_file(&zip_path);
        let _ = fs::remove_file(&out_path);
    }

    #[test]
    fn determines_msi_elevation_requirement() {
        assert!(should_elevate_msi_install(
            Path::new(r"C:\Program Files\NavIto\navito.exe"),
            true
        ));
        assert!(should_elevate_msi_install(
            Path::new(r"C:\Program Files\NavIto\navito.exe"),
            false
        ));
        assert!(!should_elevate_msi_install(
            Path::new(r"C:\Users\User\AppData\Local\NavIto\navito.exe"),
            true
        ));
        assert!(should_elevate_msi_install(
            Path::new(r"C:\Users\User\AppData\Local\NavIto\navito.exe"),
            false
        ));
    }

    #[test]
    fn detects_program_files_paths_case_insensitively() {
        assert!(is_program_files_path(Path::new(
            r"C:\Program Files\NavIto\navito.exe"
        )));
        assert!(is_program_files_path(Path::new(
            r"D:\program files (x86)\NavIto\navito.exe"
        )));
        assert!(is_program_files_path(Path::new(
            "/c/Program Files/NavIto/navito.exe"
        )));
        assert!(!is_program_files_path(Path::new(
            r"C:\Users\alice\Apps\NavIto\navito.exe"
        )));
        assert!(!is_program_files_path(Path::new(
            r"D:\Portable\NavIto\navito.exe"
        )));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn selects_msi_for_program_files_and_zip_for_portable() {
        let assets = vec![
            GithubAsset {
                name: "navito-windows-x64.zip".to_string(),
                browser_download_url: "https://example.com/navito-windows-x64.zip".to_string(),
            },
            GithubAsset {
                name: "NavIto_0.2.3_x64_en-US.msi".to_string(),
                browser_download_url: "https://example.com/navito.msi".to_string(),
            },
            GithubAsset {
                name: "NavIto-Setup.exe".to_string(),
                browser_download_url: "https://example.com/setup.exe".to_string(),
            },
        ];

        let pf_asset = select_platform_asset_for_install(&assets, true).unwrap();
        assert!(pf_asset.name.to_ascii_lowercase().ends_with(".msi"));

        let portable_asset = select_platform_asset_for_install(&assets, false).unwrap();
        assert_eq!(portable_asset.name, "navito-windows-x64.zip");
    }

    #[test]
    fn calculates_clamped_download_percent() {
        assert_eq!(calc_download_percent(0, None), None);
        assert_eq!(calc_download_percent(50, Some(0)), None);
        assert_eq!(calc_download_percent(0, Some(100)), Some(0));
        assert_eq!(calc_download_percent(50, Some(200)), Some(25));
        assert_eq!(calc_download_percent(100, Some(100)), Some(100));
        assert_eq!(calc_download_percent(150, Some(100)), Some(100));
    }

    #[test]
    fn escapes_ps_single_quotes_and_generates_apply_script() {
        assert_eq!(
            escape_ps_single_quoted(r"C:\Users\O'Brien\NavIto\navito.exe"),
            r"C:\Users\O''Brien\NavIto\navito.exe"
        );
        let script = build_apply_update_ps1(
            4242,
            Path::new(r"C:\Users\O'Brien\NavIto\navito.exe"),
            Path::new(r"C:\Users\O'Brien\NavIto\navito.exe.old"),
            Path::new(r"C:\Users\O'Brien\.navito\updates\0.2.3\navito.exe.new"),
            Path::new(r"C:\Users\O'Brien\.navito\updates\0.2.3\navito-windows-x64.zip"),
            Path::new(r"C:\Users\O'Brien\.navito\updater.log"),
        );
        assert!(script.contains(r"C:\Users\O''Brien\NavIto\navito.exe"));
        assert!(script.contains("Wait-Process -Id $parentPid -Timeout 20"));
        assert!(script.contains("$maxAttempts = 10"));
        assert!(script.contains("Start-Sleep -Milliseconds 500"));
        assert!(script.contains("Rollback restored"));
        assert!(script.contains("explorer.exe"));
        assert!(script.contains("navito.exe.old"));
        assert_eq!(CURRENT_VERSION, env!("CARGO_PKG_VERSION"));

        let accented = build_apply_update_ps1(
            4242,
            Path::new(r"C:\Users\Niño\Café\navito.exe"),
            Path::new(r"C:\Users\Niño\Café\navito.exe.old"),
            Path::new(r"C:\Users\Niño\.navito\updates\0.2.3\navito.exe.new"),
            Path::new(r"C:\Users\Niño\.navito\updates\0.2.3\navito-windows-x64.zip"),
            Path::new(r"C:\Users\Niño\.navito\updater.log"),
        );
        let encoded = encode_utf8_with_bom(&accented);
        assert!(encoded.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(std::str::from_utf8(&encoded[3..]).unwrap(), accented);
    }

    #[test]
    fn strips_windows_verbatim_prefixes_safely() {
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\C:\Users\alice\NavIto\update.msi"),
            r"C:\Users\alice\NavIto\update.msi"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\UNC\server\share\NavIto\update.msi"),
            r"\\server\share\NavIto\update.msi"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"C:\Users\alice\NavIto\update.msi"),
            r"C:\Users\alice\NavIto\update.msi"
        );
        let normalized =
            normalize_windows_absolute_path(Path::new(r"\\?\C:\Users\alice\NavIto\update.msi"))
                .unwrap();
        assert!(!normalized.to_string_lossy().starts_with(r"\\?\"));
    }

    #[test]
    fn cleans_up_stale_update_artifacts_safely() {
        let base = std::env::temp_dir().join(format!(
            "navito_cleanup_test_{}_{}",
            std::process::id(),
            unix_seconds()
        ));
        let _ = fs::remove_dir_all(&base);
        let exe_dir = base.join("bin");
        let updates_dir = base.join("updates");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::create_dir_all(updates_dir.join("0.2.2")).unwrap();
        fs::create_dir_all(updates_dir.join("0.2.5")).unwrap();

        let fake_exe = exe_dir.join("navito.exe");
        let old_exe = exe_dir.join(OLD_BINARY_NAME_WIN);
        let old_ver_file = updates_dir.join("0.2.2").join("navito.zip");
        let newer_ver_file = updates_dir.join("0.2.5").join("navito.zip");
        let expired_dir = updates_dir.join("0.2.6");
        fs::create_dir_all(&expired_dir).unwrap();
        let expired_file = expired_dir.join("old_stage.zip");
        let log_file = updates_dir.join(UPDATER_LOG_FILE);

        fs::write(&fake_exe, b"exe").unwrap();
        fs::write(&old_exe, b"old").unwrap();
        fs::write(&old_ver_file, b"oldzip").unwrap();
        fs::write(&newer_ver_file, b"newzip").unwrap();
        fs::write(&expired_file, b"expired").unwrap();
        fs::write(&log_file, b"log").unwrap();

        let recent_now = SystemTime::now();
        let removed_recent = cleanup_stale_update_artifacts_in(
            Some(&fake_exe),
            Some(&updates_dir),
            "0.2.4",
            Duration::from_secs(24 * 60 * 60),
            recent_now,
        );
        assert_eq!(removed_recent, 2);
        assert!(!old_exe.exists());
        assert!(!updates_dir.join("0.2.2").exists());
        assert!(updates_dir.join("0.2.5").exists());
        assert!(expired_dir.exists());
        assert!(log_file.exists());

        let future_now = recent_now + Duration::from_secs(25 * 60 * 60);
        let removed_expired = cleanup_stale_update_artifacts_in(
            Some(&fake_exe),
            Some(&updates_dir),
            "0.2.4",
            Duration::from_secs(24 * 60 * 60),
            future_now,
        );
        assert_eq!(removed_expired, 2);
        assert!(!updates_dir.join("0.2.5").exists());
        assert!(!expired_dir.exists());
        assert!(log_file.exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn generates_msi_wrapper_script_with_bom_and_expected_controls() {
        let script = build_apply_msi_update_ps1();
        assert!(script.contains("param("));
        assert!(script.contains("250"));
        assert!(script.contains("15"));
        assert!(script.contains("/passive"));
        assert!(script.contains("/norestart"));
        assert!(script.contains("/l*v"));
        assert!(script.contains("ExitCode"));
        assert!(script.contains("explorer.exe"));
        assert!(script.contains("3010"));

        let encoded = encode_utf8_with_bom(&script);
        assert!(encoded.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(std::str::from_utf8(&encoded[3..]).unwrap(), script);
    }

    #[test]
    fn builds_safe_msi_ps_params_and_rejects_injection_chars() {
        let params = build_apply_msi_ps_params(
            Path::new(r"C:\Users\O'Brien\.navito\updates\apply_msi_update.ps1"),
            9876,
            Path::new(r"C:\Users\O'Brien\My Downloads\navito.msi"),
            Path::new(r"C:\Program Files\NavIto\navito.exe"),
            Path::new(r"C:\Users\O'Brien\.navito\updater.log"),
            Path::new(r"C:\Users\O'Brien\.navito\updates\msi_last.log"),
        )
        .unwrap();

        assert!(params.contains(
            "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File "
        ));
        assert!(params.contains(r#""C:\Users\O'Brien\My Downloads\navito.msi""#));
        assert!(params.contains(r#""C:\Program Files\NavIto\navito.exe""#));
        assert!(params.contains("-TargetPid 9876"));
        assert!(!should_elevate_msi_install(
            Path::new(r"C:\Users\O'Brien\AppData\Local\NavIto\navito.exe"),
            true
        ));
        assert!(should_elevate_msi_install(
            Path::new(r"C:\Program Files\NavIto\navito.exe"),
            true
        ));

        let with_quote = build_apply_msi_ps_params(
            Path::new(r"C:\Users\alice\apply_msi_update.ps1"),
            1,
            Path::new("C:\\Users\\alice\\\"evil.msi"),
            Path::new(r"C:\Program Files\NavIto\navito.exe"),
            Path::new(r"C:\Users\alice\updater.log"),
            Path::new(r"C:\Users\alice\msi_last.log"),
        );
        assert!(with_quote.is_err());

        let with_newline = build_apply_msi_ps_params(
            Path::new(r"C:\Users\alice\apply_msi_update.ps1"),
            1,
            Path::new("C:\\Users\\alice\\navito.msi\nWrite-Host evil"),
            Path::new(r"C:\Program Files\NavIto\navito.exe"),
            Path::new(r"C:\Users\alice\updater.log"),
            Path::new(r"C:\Users\alice\msi_last.log"),
        );
        assert!(with_newline.is_err());

        let with_trailing_backslash = build_apply_msi_ps_params(
            Path::new(r"C:\Users\alice\apply_msi_update.ps1"),
            1,
            Path::new(r"C:\Users\alice\dir\"),
            Path::new(r"C:\Program Files\NavIto\navito.exe"),
            Path::new(r"C:\Users\alice\updater.log"),
            Path::new(r"C:\Users\alice\msi_last.log"),
        );
        assert!(with_trailing_backslash.is_err());
    }

    #[test]
    fn silences_auto_check_errors_and_enforces_cooldown_with_state() {
        assert!(!should_emit_error_to_ui(false));
        assert!(should_emit_error_to_ui(true));
        assert!(!is_auto_check_on_cooldown(0, 10_000, AUTO_CHECK_COOLDOWN_SECS));
        assert!(is_auto_check_on_cooldown(
            10_000,
            10_000 + AUTO_CHECK_COOLDOWN_SECS - 1,
            AUTO_CHECK_COOLDOWN_SECS
        ));
        assert!(!is_auto_check_on_cooldown(
            10_000,
            10_000 + AUTO_CHECK_COOLDOWN_SECS,
            AUTO_CHECK_COOLDOWN_SECS
        ));
        assert!(USER_AGENT.starts_with("NavIto/"));

        let temp_path = std::env::temp_dir()
            .join(format!("navito-updater-state-test-{}.json", std::process::id()));
        let state = UpdaterState {
            last_checked_at: 1_700_000_000,
            etag: Some("W/\"abc123\"".to_string()),
            cached_latest_tag: Some("v0.2.7".to_string()),
        };
        save_updater_state_to(&temp_path, &state);
        let loaded = load_updater_state_from(&temp_path);
        let _ = fs::remove_file(&temp_path);
        assert_eq!(loaded, state);
    }
}
