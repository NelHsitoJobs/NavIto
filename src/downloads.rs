// --- Gestor nativo de descargas ---

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ipc::{DownloadId, DownloadInfo, DownloadStatus};
use crate::storage::Storage;

pub struct DownloadManager {
    items: HashMap<DownloadId, DownloadInfo>,
    next_id: DownloadId,
}

impl Default for DownloadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadManager {
    // --- Ciclo de vida de descargas ---

    pub fn new() -> Self {
        Self {
            items: HashMap::new(),
            next_id: 1,
        }
    }

    pub fn load_from_storage(&mut self, storage: &Storage) {
        let Ok(rows) = storage.list_downloads(500) else {
            return;
        };
        let mut max_id = 0_u64;
        for mut item in rows {
            if item.id > max_id {
                max_id = item.id;
            }
            if item.status == DownloadStatus::InProgress {
                item.status = DownloadStatus::Failed;
            }
            if item.total_bytes.is_none()
                && item.status == DownloadStatus::Completed
                && let Ok(meta) = fs::metadata(&item.path)
            {
                let len = meta.len();
                item.received_bytes = len;
                item.total_bytes = Some(len);
            }
            self.items.insert(item.id, item);
        }
        self.next_id = max_id.saturating_add(1).max(1);
    }

    pub fn next_sequence_start(&self) -> DownloadId {
        self.next_id
    }

    pub fn allocate_id(&mut self) -> DownloadId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn register_started(&mut self, id: DownloadId, url: String, path: String) -> DownloadInfo {
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "download".to_string());
        let started_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let info = DownloadInfo {
            id,
            name,
            path,
            url,
            status: DownloadStatus::InProgress,
            received_bytes: 0,
            total_bytes: None,
            started_at,
        };
        if id >= self.next_id {
            self.next_id = id.saturating_add(1);
        }
        self.items.insert(id, info.clone());
        info
    }

    pub fn update_progress(
        &mut self,
        id: DownloadId,
        received_bytes: u64,
        total_bytes: Option<u64>,
    ) -> Option<DownloadInfo> {
        let item = self.items.get_mut(&id)?;
        if item.status != DownloadStatus::InProgress {
            return None;
        }
        item.received_bytes = received_bytes;
        if let Some(total) = total_bytes.filter(|v| *v > 0) {
            item.total_bytes = Some(total);
        }
        Some(item.clone())
    }

    pub fn mark_completed(
        &mut self,
        id: DownloadId,
        path: Option<String>,
        success: bool,
    ) -> Option<DownloadInfo> {
        let item = self.items.get_mut(&id)?;
        if let Some(final_path) = path {
            if let Some(name) = Path::new(&final_path).file_name() {
                item.name = name.to_string_lossy().to_string();
            }
            item.path = final_path;
        }
        if success && let Ok(meta) = fs::metadata(&item.path) {
            let len = meta.len();
            item.received_bytes = len;
            item.total_bytes = Some(len);
        }
        item.status = if success {
            DownloadStatus::Completed
        } else {
            DownloadStatus::Failed
        };
        Some(item.clone())
    }

    pub fn get(&self, id: DownloadId) -> Option<&DownloadInfo> {
        self.items.get(&id)
    }

    pub fn all_sorted(&self) -> Vec<DownloadInfo> {
        let mut list: Vec<DownloadInfo> = self.items.values().cloned().collect();
        list.sort_by(|a, b| {
            b.started_at
                .cmp(&a.started_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        list
    }

    pub fn clear_all(&mut self, storage: &Storage) {
        self.items
            .retain(|_, item| item.status == DownloadStatus::InProgress);
        let _ = storage.clear_downloads();
        for item in self.items.values() {
            let _ = storage.upsert_download(item);
        }
    }

    // --- Acciones nativas del SO ---

    pub fn open_downloads_folder(&self, custom_file_manager: Option<&str>) -> Result<(), String> {
        let dir = user_downloads_dir();
        #[cfg(target_os = "windows")]
        {
            if let Some(arke_path) = resolve_arke_executable(custom_file_manager)
                && Command::new(arke_path).arg(&dir).spawn().is_ok()
            {
                return Ok(());
            }
            Command::new("explorer.exe")
                .arg(&dir)
                .spawn()
                .map(|_| ())
                .map_err(|err| err.to_string())
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = custom_file_manager;
            Command::new("xdg-open")
                .arg(&dir)
                .spawn()
                .map(|_| ())
                .map_err(|err| err.to_string())
        }
    }

    pub fn open_file(&self, id: DownloadId) -> Result<(), String> {
        let item = self
            .items
            .get(&id)
            .ok_or_else(|| "Download not found".to_string())?;
        open_with_os(&item.path)
    }

    pub fn show_in_folder(
        &self,
        id: DownloadId,
        custom_file_manager: Option<&str>,
    ) -> Result<(), String> {
        let item = self
            .items
            .get(&id)
            .ok_or_else(|| "Download not found".to_string())?;
        reveal_in_os(&item.path, custom_file_manager)
    }
}

// --- Cálculo puro de progreso combinado ---

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CombinedDownloadProgress {
    None,
    Indeterminate,
    Determinate {
        received_bytes: u64,
        total_bytes: u64,
        fraction: f64,
        percent: u8,
    },
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn compute_combined_progress(items: &[DownloadInfo]) -> CombinedDownloadProgress {
    let mut active_count = 0_usize;
    let mut has_indeterminate = false;
    let mut received_sum = 0_u64;
    let mut total_sum = 0_u64;

    for item in items {
        if item.status != DownloadStatus::InProgress {
            continue;
        }
        active_count += 1;
        match item.total_bytes {
            Some(total) if total > 0 => {
                received_sum = received_sum.saturating_add(item.received_bytes.min(total));
                total_sum = total_sum.saturating_add(total);
            }
            _ => {
                has_indeterminate = true;
            }
        }
    }

    if active_count == 0 {
        return CombinedDownloadProgress::None;
    }
    if has_indeterminate || total_sum == 0 {
        return CombinedDownloadProgress::Indeterminate;
    }
    let fraction = (received_sum as f64 / total_sum as f64).clamp(0.0, 1.0);
    let percent = (fraction * 100.0).round() as u8;
    CombinedDownloadProgress::Determinate {
        received_bytes: received_sum,
        total_bytes: total_sum,
        fraction,
        percent,
    }
}

// --- Resolución de rutas y sufijos sin sobrescritura ---

pub fn user_downloads_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let dir = PathBuf::from(profile).join("Downloads");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DOWNLOAD_DIR") {
            let dir = PathBuf::from(xdg);
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
        if let Some(home) = std::env::var_os("HOME") {
            let dir = PathBuf::from(home).join("Downloads");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
    }
    std::env::temp_dir()
}

pub fn resolve_download_destination(url: &str, suggested: &Path) -> PathBuf {
    let dir = user_downloads_dir();
    let raw_name = suggested
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| filename_from_url(url));
    unique_download_path(&dir, &raw_name)
}

pub fn unique_download_path(dir: &Path, filename: &str) -> PathBuf {
    let clean_name = sanitize_filename(filename);
    let candidate = dir.join(&clean_name);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(&clean_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| clean_name.clone());
    let ext = path.extension().map(|e| e.to_string_lossy().to_string());

    for index in 1..1000 {
        let next_name = match &ext {
            Some(extension) if !extension.is_empty() => format!("{stem} ({index}).{extension}"),
            _ => format!("{stem} ({index})"),
        };
        let next_path = dir.join(next_name);
        if !next_path.exists() {
            return next_path;
        }
    }

    dir.join(clean_name)
}

fn filename_from_url(url: &str) -> String {
    url.split(['?', '#'])
        .next()
        .and_then(|base| base.rsplit('/').next())
        .filter(|seg| !seg.trim().is_empty())
        .unwrap_or("download")
        .to_string()
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "download".to_string()
    } else {
        trimmed.to_string()
    }
}

fn open_with_os(path: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
}

#[cfg(target_os = "windows")]
pub fn resolve_arke_executable(custom_path: Option<&str>) -> Option<PathBuf> {
    if let Some(raw) = custom_path {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let custom = PathBuf::from(trimmed);
            if custom.is_file() {
                return Some(custom);
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("arke.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local_app_data);
        let candidates = [
            base.join("Programs").join("Arke").join("arke.exe"),
            base.join("Arke").join("arke.exe"),
        ];
        for candidate in candidates {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        let candidate = PathBuf::from(program_files).join("Arke").join("arke.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    None
}

fn reveal_in_os(path: &str, custom_file_manager: Option<&str>) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let file_path = Path::new(path);
        if let Some(arke_path) = resolve_arke_executable(custom_file_manager)
            && Command::new(arke_path).arg(file_path).spawn().is_ok()
        {
            return Ok(());
        }
        Command::new("explorer")
            .arg(format!("/select,{}", file_path.display()))
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = custom_file_manager;
        let parent = Path::new(path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string());
        Command::new("xdg-open")
            .arg(parent)
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
}

// --- Pruebas unitarias de descargas ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_path_appends_numeric_suffix() {
        let base = std::env::temp_dir().join(format!("navito_dl_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let first = unique_download_path(&base, "reporte.pdf");
        assert_eq!(first.file_name().unwrap(), "reporte.pdf");
        fs::write(&first, b"a").unwrap();

        let second = unique_download_path(&base, "reporte.pdf");
        assert_eq!(second.file_name().unwrap(), "reporte (1).pdf");
        fs::write(&second, b"b").unwrap();

        let third = unique_download_path(&base, "reporte.pdf");
        assert_eq!(third.file_name().unwrap(), "reporte (2).pdf");

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn resolves_custom_arke_path_first() {
        let base = std::env::temp_dir().join(format!("navito_arke_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let fake_arke = base.join("arke.exe");
        fs::write(&fake_arke, b"").unwrap();

        let resolved = resolve_arke_executable(Some(fake_arke.to_string_lossy().as_ref()));
        assert_eq!(resolved, Some(fake_arke));

        let missing = base.join("no_existe.exe");
        let fallback = resolve_arke_executable(Some(missing.to_string_lossy().as_ref()));
        assert_ne!(fallback.as_ref(), Some(&missing));

        let _ = fs::remove_dir_all(&base);
    }

    fn make_dl(id: u64, status: DownloadStatus, received: u64, total: Option<u64>) -> DownloadInfo {
        DownloadInfo {
            id,
            name: format!("file_{id}.bin"),
            path: String::new(),
            url: format!("https://example.com/{id}"),
            status,
            received_bytes: received,
            total_bytes: total,
            started_at: 0,
        }
    }

    #[test]
    fn computes_combined_download_progress() {
        assert_eq!(
            compute_combined_progress(&[]),
            CombinedDownloadProgress::None
        );
        assert_eq!(
            compute_combined_progress(&[make_dl(1, DownloadStatus::Completed, 100, Some(100))]),
            CombinedDownloadProgress::None
        );
        assert_eq!(
            compute_combined_progress(&[make_dl(1, DownloadStatus::InProgress, 50, None)]),
            CombinedDownloadProgress::Indeterminate
        );
        assert_eq!(
            compute_combined_progress(&[
                make_dl(1, DownloadStatus::InProgress, 50, Some(100)),
                make_dl(2, DownloadStatus::InProgress, 10, Some(0)),
            ]),
            CombinedDownloadProgress::Indeterminate
        );
        assert_eq!(
            compute_combined_progress(&[
                make_dl(1, DownloadStatus::InProgress, 50, Some(100)),
                make_dl(2, DownloadStatus::InProgress, 50, Some(300)),
                make_dl(3, DownloadStatus::Completed, 999, Some(999)),
            ]),
            CombinedDownloadProgress::Determinate {
                received_bytes: 100,
                total_bytes: 400,
                fraction: 0.25,
                percent: 25,
            }
        );
        assert_eq!(
            compute_combined_progress(&[make_dl(1, DownloadStatus::InProgress, 250, Some(100))]),
            CombinedDownloadProgress::Determinate {
                received_bytes: 100,
                total_bytes: 100,
                fraction: 1.0,
                percent: 100,
            }
        );
    }
}
