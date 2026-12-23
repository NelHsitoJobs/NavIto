// --- Actualización automática vía GitHub Releases con verificación SHA-256 ---

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tao::event_loop::EventLoopProxy;

use crate::addons::navito_root;
use crate::ipc::AppEvent;

pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/NelHsitoJobs/NavIto/releases/latest";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const POST_UPDATE_WAIT_ARG: &str = "--post-update-wait";
const USER_AGENT: &str = "NavIto-Updater";
const ACCEPT_HEADER: &str = "application/vnd.github+json";
const MAX_ASSET_BYTES: u64 = 150 * 1024 * 1024;
const API_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
const OLD_BINARY_NAME_WIN: &str = "navito.old.exe";
const OLD_BINARY_NAME_UNIX: &str = "navito.old";
const UPDATER_LOG_FILE: &str = "updater.log";
const MAX_LOG_BYTES: u64 = 256 * 1024;

static LOG_INIT: Once = Once::new();

// --- Registro diagnóstico persistente ---

pub fn updater_log_path() -> Option<PathBuf> {
    navito_root().map(|root| root.join(UPDATER_LOG_FILE))
}

fn truncate_log_at(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
    {
        let ts = unix_seconds();
        let _ = writeln!(
            file,
            "[{ts}] NavIto updater log iniciado (v{CURRENT_VERSION})"
        );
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
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > MAX_LOG_BYTES
    {
        truncate_log_at(&path);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let ts = unix_seconds();
        let _ = writeln!(file, "[{ts}] {message}");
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
    let mut file = File::open(path).map_err(|err| format!("No se pudo abrir archivo: {err}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 16 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|err| format!("Error leyendo archivo: {err}"))?;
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
            "Verificación SHA-256 fallida (esperado {expected}, obtenido {actual})"
        ))
    }
}

// --- Comprobación y descarga en segundo plano ---

pub fn spawn_delayed_update_check(proxy: EventLoopProxy<AppEvent>, delay: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        run_update_check(&proxy, true);
    });
}

pub fn spawn_update_check(proxy: EventLoopProxy<AppEvent>, auto_download: bool) {
    std::thread::spawn(move || {
        run_update_check(&proxy, auto_download);
    });
}

fn emit_status(
    proxy: &EventLoopProxy<AppEvent>,
    state: &str,
    latest_version: Option<String>,
    release_notes: Option<String>,
    error: Option<String>,
    staged_path: Option<PathBuf>,
) {
    let _ = proxy.send_event(AppEvent::UpdateStatusChanged {
        state: state.to_string(),
        current_version: CURRENT_VERSION.to_string(),
        latest_version,
        release_notes,
        error,
        staged_path,
    });
}

fn select_platform_asset(assets: &[GithubAsset]) -> Option<GithubAsset> {
    #[cfg(target_os = "windows")]
    {
        if let Some(zip_asset) = assets
            .iter()
            .find(|a| a.name.trim().eq_ignore_ascii_case("navito-windows-x64.zip"))
        {
            return Some(zip_asset.clone());
        }
        if let Some(exe_asset) = assets.iter().find(|a| {
            let lower = a.name.trim().to_ascii_lowercase();
            lower.ends_with(".exe") && (lower.contains("setup") || lower.contains("navito"))
        }) {
            return Some(exe_asset.clone());
        }
        assets
            .iter()
            .find(|a| a.name.trim().to_ascii_lowercase().ends_with(".msi"))
            .cloned()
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

fn download_to_path(url: &str, dest: &Path) -> Result<u64, String> {
    let agent = build_http_agent(DOWNLOAD_TIMEOUT);
    let mut resp = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|err| format!("Error descargando archivo: {err}"))?;
    let mut reader = resp.body_mut().as_reader().take(MAX_ASSET_BYTES + 1);
    let mut file =
        File::create(dest).map_err(|err| format!("No se pudo crear archivo destino: {err}"))?;
    let written = io::copy(&mut reader, &mut file)
        .map_err(|err| format!("Error guardando descarga: {err}"))?;
    if written > MAX_ASSET_BYTES {
        let _ = fs::remove_file(dest);
        return Err("El archivo de actualización excede el tamaño máximo permitido".to_string());
    }
    Ok(written)
}

fn run_update_check(proxy: &EventLoopProxy<AppEvent>, auto_download: bool) {
    init_log();
    log_line(&format!(
        "Iniciando comprobación de actualización (current=v{CURRENT_VERSION}, auto_download={auto_download})"
    ));
    emit_status(proxy, "checking", None, None, None, None);

    let agent = build_http_agent(API_TIMEOUT);
    log_line(&format!("GET {GITHUB_LATEST_RELEASE_URL}"));
    let mut resp = match agent
        .get(GITHUB_LATEST_RELEASE_URL)
        .header("User-Agent", USER_AGENT)
        .header("Accept", ACCEPT_HEADER)
        .call()
    {
        Ok(r) => r,
        Err(err) => {
            let msg = format!("No se pudo consultar GitHub Releases: {err}");
            log_line(&format!("ERROR red/HTTP: {msg}"));
            emit_status(proxy, "error", None, None, Some(msg), None);
            return;
        }
    };

    let status_code = resp.status();
    log_line(&format!("HTTP status recibido: {status_code}"));

    let body_text = match resp.body_mut().read_to_string() {
        Ok(text) => text,
        Err(err) => {
            let msg = format!("Error leyendo respuesta de GitHub Releases: {err}");
            log_line(&format!("ERROR lectura cuerpo: {msg}"));
            emit_status(proxy, "error", None, None, Some(msg), None);
            return;
        }
    };
    log_line(&format!(
        "Respuesta JSON recibida ({} bytes)",
        body_text.len()
    ));

    let release: GithubRelease = match serde_json::from_str(&body_text) {
        Ok(rel) => rel,
        Err(err) => {
            let msg = format!("Respuesta inválida de GitHub Releases: {err}");
            log_line(&format!("ERROR parseo JSON: {msg}"));
            emit_status(proxy, "error", None, None, Some(msg), None);
            return;
        }
    };

    let latest = release.tag_name.trim().to_string();
    let notes = normalize_release_notes(release.body);
    let asset_names: Vec<&str> = release.assets.iter().map(|a| a.name.as_str()).collect();
    log_line(&format!(
        "Release detectada: tag='{latest}', notes_len={}, assets={asset_names:?}",
        notes.as_ref().map(String::len).unwrap_or(0)
    ));

    let newer = is_newer_version(CURRENT_VERSION, &latest);
    log_line(&format!(
        "Comparación SemVer: current={:?} vs latest={:?} => newer={newer}",
        parse_semver(CURRENT_VERSION),
        parse_semver(&latest)
    ));
    if !newer {
        log_line("Sin actualización nueva; estado=up_to_date");
        emit_status(proxy, "up_to_date", Some(latest), notes, None, None);
        return;
    }

    if !auto_download {
        log_line("Actualización disponible sin descarga automática; estado=available");
        emit_status(proxy, "available", Some(latest), notes, None, None);
        return;
    }

    let Some(asset) = select_platform_asset(&release.assets) else {
        let msg = "La release no incluye un paquete compatible para esta plataforma".to_string();
        log_line(&format!("ERROR asset: {msg}"));
        emit_status(proxy, "error", Some(latest), notes, Some(msg), None);
        return;
    };
    log_line(&format!("Asset seleccionado: {}", asset.name));

    let Some(sums_asset) = select_checksums_asset(&release.assets) else {
        let msg =
            "Falta SHA256SUMS.txt en la release; descarga cancelada por seguridad".to_string();
        log_line(&format!("ERROR checksums: {msg}"));
        emit_status(proxy, "error", Some(latest), notes, Some(msg), None);
        return;
    };
    log_line(&format!("Asset SHA-256 seleccionado: {}", sums_asset.name));

    emit_status(
        proxy,
        "downloading",
        Some(latest.clone()),
        notes.clone(),
        None,
        None,
    );

    let sums_text = match agent
        .get(&sums_asset.browser_download_url)
        .header("User-Agent", USER_AGENT)
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
    {
        Ok(t) => t,
        Err(err) => {
            let msg = format!("No se pudo descargar SHA256SUMS.txt: {err}");
            log_line(&format!("ERROR descarga SHA256SUMS: {msg}"));
            emit_status(proxy, "error", Some(latest), notes, Some(msg), None);
            return;
        }
    };

    let sums = parse_sha256_sums(&sums_text);
    let asset_key = asset.name.trim().to_ascii_lowercase();
    let Some(expected_hash) = sums.get(&asset_key) else {
        let keys: Vec<&String> = sums.keys().collect();
        let msg = format!("SHA256SUMS.txt no contiene hash para {}", asset.name);
        log_line(&format!("ERROR checksum faltante: {msg} (claves={keys:?})"));
        emit_status(proxy, "error", Some(latest), notes, Some(msg), None);
        return;
    };
    log_line(&format!("Hash esperado para {asset_key}: {expected_hash}"));

    let dir = match updates_dir_for(&latest) {
        Ok(d) => d,
        Err(err) => {
            log_line(&format!("ERROR creando carpeta de actualizaciones: {err}"));
            emit_status(proxy, "error", Some(latest), notes, Some(err), None);
            return;
        }
    };

    let dest = dir.join(asset.name.trim());
    log_line(&format!("Descargando paquete hacia {}", dest.display()));
    let written = match download_to_path(&asset.browser_download_url, &dest) {
        Ok(bytes) => bytes,
        Err(err) => {
            let _ = fs::remove_file(&dest);
            log_line(&format!("ERROR descarga paquete: {err}"));
            emit_status(proxy, "error", Some(latest), notes, Some(err), None);
            return;
        }
    };
    log_line(&format!("Paquete descargado ({written} bytes)"));

    if let Err(err) = verify_file_sha256(&dest, expected_hash) {
        let _ = fs::remove_file(&dest);
        log_line(&format!("ERROR verificación SHA-256: {err}"));
        emit_status(proxy, "error", Some(latest), notes, Some(err), None);
        return;
    }

    log_line(&format!(
        "SHA-256 verificado correctamente; actualización lista en {}",
        dest.display()
    ));
    emit_status(proxy, "ready", Some(latest), notes, None, Some(dest));
}

// --- Aplicación de actualización y reinicio ---

pub fn find_staged_update() -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Some(root) = navito_root() {
        roots.push(root.join("updates"));
    }
    roots.push(std::env::temp_dir().join("navito_updates"));

    let mut candidates: Vec<(Option<(u64, u64, u64)>, u8, std::time::SystemTime, PathBuf)> =
        Vec::new();
    for root in roots {
        collect_staged_candidates(&root, &mut candidates, 0);
    }
    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
    });
    candidates.into_iter().next().map(|(_, _, _, path)| path)
}

fn collect_staged_candidates(
    dir: &Path,
    out: &mut Vec<(Option<(u64, u64, u64)>, u8, std::time::SystemTime, PathBuf)>,
    depth: u8,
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
            collect_staged_candidates(&path, out, depth + 1);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let priority = match ext.as_str() {
            "zip" => 3,
            "exe" => 2,
            "msi" => 1,
            _ => continue,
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
    log_line(&format!(
        "Aplicando actualización desde {}",
        staged_path.display()
    ));
    if !staged_path.exists() {
        let msg = format!(
            "No se encontró el archivo de actualización: {}",
            staged_path.display()
        );
        log_line(&format!("ERROR reemplazo: {msg}"));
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
                .map_err(|err| format!("No se pudo obtener ruta actual: {err}"))?;
            let exe_dir = current_exe
                .parent()
                .ok_or_else(|| "No se pudo resolver directorio del ejecutable".to_string())?;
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
                .map_err(|err| format!("No se pudo obtener ruta actual: {err}"))?;
            let exe_dir = current_exe
                .parent()
                .ok_or_else(|| "No se pudo resolver directorio del ejecutable".to_string())?;
            if is_dir_writable(exe_dir) {
                return apply_zip_inplace(staged_path, &current_exe, exe_dir);
            }
            return Err("Permisos insuficientes para reemplazar el binario actual".to_string());
        }
    }

    Err(format!(
        "Formato de actualización no soportado: {}",
        staged_path.display()
    ))
}

fn extract_binary_from_zip(zip_path: &Path, dest_path: &Path) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|err| format!("No se pudo abrir ZIP: {err}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|err| format!("ZIP inválido: {err}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|err| format!("Error leyendo entrada ZIP: {err}"))?;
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
                .map_err(|err| format!("No se pudo escribir binario nuevo: {err}"))?;
            io::copy(&mut entry, &mut out)
                .map_err(|err| format!("Error extrayendo binario: {err}"))?;
            return Ok(());
        }
    }

    let expected = if cfg!(target_os = "windows") {
        "un archivo .exe"
    } else {
        "el binario navito"
    };
    Err(format!("El ZIP no contiene {expected}"))
}

fn apply_zip_inplace(zip_path: &Path, current_exe: &Path, exe_dir: &Path) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    if !is_dir_writable(exe_dir) {
        return apply_zip_elevated_windows(zip_path, current_exe, exe_dir);
    }

    let target_name = if cfg!(target_os = "windows") {
        "navito.exe"
    } else {
        "navito"
    };
    let new_exe = exe_dir.join(format!("{target_name}.new"));
    extract_binary_from_zip(zip_path, &new_exe)?;

    let old_exe = exe_dir.join(if cfg!(target_os = "windows") {
        OLD_BINARY_NAME_WIN
    } else {
        OLD_BINARY_NAME_UNIX
    });
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    if let Err(err) = fs::rename(current_exe, &old_exe) {
        let _ = fs::remove_file(&new_exe);
        #[cfg(target_os = "windows")]
        if err.kind() == io::ErrorKind::PermissionDenied {
            return apply_zip_elevated_windows(zip_path, current_exe, exe_dir);
        }
        return Err(format!("No se pudo respaldar ejecutable actual: {err}"));
    }
    if let Err(err) = fs::rename(&new_exe, current_exe) {
        let _ = fs::rename(&old_exe, current_exe);
        let _ = fs::remove_file(&new_exe);
        return Err(format!("No se pudo activar el nuevo binario: {err}"));
    }

    let _ = fs::remove_file(zip_path);
    spawn_delayed_relaunch(current_exe)?;
    Ok(true)
}

#[cfg(target_os = "windows")]
fn spawn_delayed_relaunch(exe_path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let escaped = exe_path.display().to_string();
    let cmd_arg = format!(
        "/C \"ping 127.0.0.1 -n 3 > nul && start \"\" \"{escaped}\" {POST_UPDATE_WAIT_ARG}\""
    );
    let spawned = Command::new("cmd")
        .raw_arg(&cmd_arg)
        .creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB)
        .spawn();
    if spawned.is_ok() {
        return Ok(());
    }
    Command::new("cmd")
        .raw_arg(cmd_arg)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|err| format!("No se pudo programar el reinicio de NavIto: {err}"))?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn spawn_delayed_relaunch(exe_path: &Path) -> Result<(), String> {
    Command::new(exe_path)
        .arg(POST_UPDATE_WAIT_ARG)
        .spawn()
        .map_err(|err| format!("No se pudo reiniciar NavIto: {err}"))?;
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
            "No se concedieron permisos de administrador para actualizar (código {res})"
        ))
    }
}

#[cfg(target_os = "windows")]
fn apply_zip_elevated_windows(
    zip_path: &Path,
    current_exe: &Path,
    exe_dir: &Path,
) -> Result<bool, String> {
    let stage_dir = zip_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let staged_new_exe = stage_dir.join("navito.exe.new");
    extract_binary_from_zip(zip_path, &staged_new_exe)?;

    let old_exe = exe_dir.join(OLD_BINARY_NAME_WIN);
    let esc = |p: &Path| p.display().to_string().replace('\'', "''");
    let pid = std::process::id();
    let script = format!(
        "Wait-Process -Id {pid} -Timeout 10 -ErrorAction SilentlyContinue; \
         Start-Sleep -Milliseconds 300; \
         Remove-Item -LiteralPath '{}' -Force -ErrorAction SilentlyContinue; \
         Move-Item -LiteralPath '{}' -Destination '{}' -Force; \
         Move-Item -LiteralPath '{}' -Destination '{}' -Force; \
         Remove-Item -LiteralPath '{}' -Force -ErrorAction SilentlyContinue; \
         Start-Process -FilePath '{}' -ArgumentList '{POST_UPDATE_WAIT_ARG}'",
        esc(&old_exe),
        esc(current_exe),
        esc(&old_exe),
        esc(&staged_new_exe),
        esc(current_exe),
        esc(zip_path),
        esc(current_exe),
    );
    let params = format!(
        "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command \"{}\"",
        script.replace('"', "\\\"")
    );
    shell_execute_runas("powershell.exe", &params)?;
    Ok(true)
}

#[cfg(target_os = "windows")]
fn launch_windows_installer_exe(path: &Path) -> Result<bool, String> {
    let spawned = Command::new(path).arg("/S").spawn();
    if spawned.is_ok() {
        return Ok(true);
    }
    shell_execute_runas(&path.display().to_string(), "/S")?;
    Ok(true)
}

#[cfg(target_os = "windows")]
fn launch_windows_installer_msi(path: &Path) -> Result<bool, String> {
    let arg = format!("/i \"{}\" /passive", path.display());
    shell_execute_runas("msiexec.exe", &arg)?;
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
        assert!(select_platform_asset(&rel.assets).is_some());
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
}
