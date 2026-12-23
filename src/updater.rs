// --- Actualización automática vía GitHub Releases con verificación SHA-256 ---

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tao::event_loop::EventLoopProxy;

use crate::addons::navito_root;
use crate::ipc::AppEvent;

pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/NelHsitoJobs/NavIto/releases/latest";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const USER_AGENT: &str = "NavIto-Updater";
const MAX_ASSET_BYTES: u64 = 150 * 1024 * 1024;
const OLD_BINARY_NAME_WIN: &str = "navito.old.exe";
const OLD_BINARY_NAME_UNIX: &str = "navito.old";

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
            .find(|a| a.name.eq_ignore_ascii_case("navito-windows-x64.zip"))
        {
            return Some(zip_asset.clone());
        }
        if let Some(exe_asset) = assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".exe") && (lower.contains("setup") || lower.contains("navito"))
        }) {
            return Some(exe_asset.clone());
        }
        assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
            .cloned()
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(zip_asset) = assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("navito-linux-x64.zip"))
        {
            return Some(zip_asset.clone());
        }
        assets
            .iter()
            .find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower.ends_with(".appimage") || lower.ends_with(".deb")
            })
            .cloned()
    }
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

fn download_to_path(url: &str, dest: &Path) -> Result<(), String> {
    let mut resp = ureq::get(url)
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
    Ok(())
}

fn run_update_check(proxy: &EventLoopProxy<AppEvent>, auto_download: bool) {
    emit_status(proxy, "checking", None, None, None, None);

    let mut resp = match ureq::get(GITHUB_LATEST_RELEASE_URL)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(err) => {
            emit_status(
                proxy,
                "error",
                None,
                None,
                Some(format!("No se pudo consultar GitHub Releases: {err}")),
                None,
            );
            return;
        }
    };

    let body_text = match resp.body_mut().read_to_string() {
        Ok(text) => text,
        Err(err) => {
            emit_status(
                proxy,
                "error",
                None,
                None,
                Some(format!("Error leyendo respuesta de GitHub Releases: {err}")),
                None,
            );
            return;
        }
    };

    let release: GithubRelease = match serde_json::from_str(&body_text) {
        Ok(rel) => rel,
        Err(err) => {
            emit_status(
                proxy,
                "error",
                None,
                None,
                Some(format!("Respuesta inválida de GitHub Releases: {err}")),
                None,
            );
            return;
        }
    };

    let latest = release.tag_name.trim().to_string();
    let notes = release.body.clone();
    if !is_newer_version(CURRENT_VERSION, &latest) {
        emit_status(proxy, "up_to_date", Some(latest), notes, None, None);
        return;
    }

    if !auto_download {
        emit_status(proxy, "available", Some(latest), notes, None, None);
        return;
    }

    let Some(asset) = select_platform_asset(&release.assets) else {
        emit_status(
            proxy,
            "error",
            Some(latest),
            notes,
            Some("La release no incluye un paquete compatible para esta plataforma".to_string()),
            None,
        );
        return;
    };

    let Some(sums_asset) = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
    else {
        emit_status(
            proxy,
            "error",
            Some(latest),
            notes,
            Some(
                "Falta SHA256SUMS.txt en la release; descarga cancelada por seguridad".to_string(),
            ),
            None,
        );
        return;
    };

    emit_status(
        proxy,
        "downloading",
        Some(latest.clone()),
        notes.clone(),
        None,
        None,
    );

    let sums_text = match ureq::get(&sums_asset.browser_download_url)
        .header("User-Agent", USER_AGENT)
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
    {
        Ok(t) => t,
        Err(err) => {
            emit_status(
                proxy,
                "error",
                Some(latest),
                notes,
                Some(format!("No se pudo descargar SHA256SUMS.txt: {err}")),
                None,
            );
            return;
        }
    };

    let sums = parse_sha256_sums(&sums_text);
    let asset_key = asset.name.to_ascii_lowercase();
    let Some(expected_hash) = sums.get(&asset_key) else {
        emit_status(
            proxy,
            "error",
            Some(latest),
            notes,
            Some(format!(
                "SHA256SUMS.txt no contiene hash para {}",
                asset.name
            )),
            None,
        );
        return;
    };

    let dir = match updates_dir_for(&latest) {
        Ok(d) => d,
        Err(err) => {
            emit_status(proxy, "error", Some(latest), notes, Some(err), None);
            return;
        }
    };

    let dest = dir.join(&asset.name);
    if let Err(err) = download_to_path(&asset.browser_download_url, &dest) {
        let _ = fs::remove_file(&dest);
        emit_status(proxy, "error", Some(latest), notes, Some(err), None);
        return;
    }

    if let Err(err) = verify_file_sha256(&dest, expected_hash) {
        let _ = fs::remove_file(&dest);
        emit_status(proxy, "error", Some(latest), notes, Some(err), None);
        return;
    }

    emit_status(proxy, "ready", Some(latest), notes, None, Some(dest));
}

// --- Aplicación de actualización y reinicio ---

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
    if !staged_path.exists() {
        return Err("No se encontró el archivo de actualización descargado".to_string());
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
            if is_dir_writable(exe_dir) {
                return apply_zip_inplace(staged_path, &current_exe, exe_dir);
            }
            return Err(
                "El directorio de instalación requiere elevación; usa el instalador .exe/.msi"
                    .to_string(),
            );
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
        }
    }

    Err(format!(
        "Formato de actualización no soportado: {}",
        staged_path.display()
    ))
}

fn apply_zip_inplace(zip_path: &Path, current_exe: &Path, exe_dir: &Path) -> Result<bool, String> {
    let file = File::open(zip_path).map_err(|err| format!("No se pudo abrir ZIP: {err}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|err| format!("ZIP inválido: {err}"))?;

    let target_name = if cfg!(target_os = "windows") {
        "navito.exe"
    } else {
        "navito"
    };
    let mut extracted_path = None;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|err| format!("Error leyendo entrada ZIP: {err}"))?;
        let entry_name = Path::new(entry.name())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if entry_name == target_name {
            let new_exe = exe_dir.join(format!("{target_name}.new"));
            let mut out = File::create(&new_exe)
                .map_err(|err| format!("No se pudo escribir binario nuevo: {err}"))?;
            io::copy(&mut entry, &mut out)
                .map_err(|err| format!("Error extrayendo binario: {err}"))?;
            extracted_path = Some(new_exe);
            break;
        }
    }

    let new_exe = extracted_path.ok_or_else(|| format!("El ZIP no contiene {target_name}"))?;

    let old_exe = exe_dir.join(if cfg!(target_os = "windows") {
        OLD_BINARY_NAME_WIN
    } else {
        OLD_BINARY_NAME_UNIX
    });
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    fs::rename(current_exe, &old_exe)
        .map_err(|err| format!("No se pudo respaldar ejecutable actual: {err}"))?;
    if let Err(err) = fs::rename(&new_exe, current_exe) {
        let _ = fs::rename(&old_exe, current_exe);
        return Err(format!("No se pudo activar el nuevo binario: {err}"));
    }

    let _ = fs::remove_file(zip_path);
    Command::new(current_exe)
        .spawn()
        .map_err(|err| format!("No se pudo reiniciar NavIto: {err}"))?;
    Ok(true)
}

#[cfg(target_os = "windows")]
fn launch_windows_installer_exe(path: &Path) -> Result<bool, String> {
    let spawned = Command::new(path).arg("/S").spawn();
    if spawned.is_ok() {
        return Ok(true);
    }
    let script = format!(
        "Start-Process -FilePath '{}' -ArgumentList '/S' -Verb RunAs",
        path.display().to_string().replace('\'', "''")
    );
    Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .spawn()
        .map_err(|err| format!("No se pudo lanzar el instalador: {err}"))?;
    Ok(true)
}

#[cfg(target_os = "windows")]
fn launch_windows_installer_msi(path: &Path) -> Result<bool, String> {
    let arg = format!("/i \"{}\" /passive", path.display());
    let script = format!(
        "Start-Process -FilePath 'msiexec.exe' -ArgumentList '{}' -Verb RunAs",
        arg.replace('\'', "''")
    );
    Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .spawn()
        .map_err(|err| format!("No se pudo lanzar el instalador MSI: {err}"))?;
    Ok(true)
}

// --- Pruebas unitarias del actualizador ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_correctly() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.2.0", "0.10.0"));
        assert!(is_newer_version("v0.1.3-alpha", "v0.1.4"));
        assert!(!is_newer_version("0.1.4", "0.1.4"));
        assert!(!is_newer_version("v0.2.0", "0.1.9"));
        assert!(!is_newer_version("invalid", "0.1.4"));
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
}
