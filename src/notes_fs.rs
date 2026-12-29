// --- Gestión local-first de notas Markdown (.md) ---

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ipc::NoteFileSummary;

pub const MAX_NOTE_BYTES: usize = 256 * 1024;
pub const MAX_NOTE_FILENAME_LEN: usize = 120;

const WINDOWS_RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

// --- Resolución de carpeta ---

pub fn default_notes_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            return Some(PathBuf::from(profile).join("Documents").join("NavIto Notes"));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Some(PathBuf::from(home).join("Documents").join("NavIto Notes"));
        }
    }
    crate::addons::navito_root().map(|root| root.join("notes"))
}

pub fn resolve_notes_dir(configured: Option<&str>) -> Result<PathBuf, String> {
    let dir = match configured.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => PathBuf::from(raw),
        None => default_notes_dir()
            .ok_or_else(|| "Could not resolve default notes directory".to_string())?,
    };
    fs::create_dir_all(&dir)
        .map_err(|err| format!("Failed to create notes folder '{}': {err}", dir.display()))?;
    Ok(dir)
}

// --- Sanitización estricta contra path traversal ---

pub fn sanitize_note_filename(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Note filename cannot be empty".to_string());
    }
    if trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err("Invalid note filename: path traversal is not allowed".to_string());
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '<' | '>' | ':' | '"' | '|' | '?' | '*'
            )
    }) {
        return Err("Invalid note filename: contains forbidden characters".to_string());
    }

    let cleaned = trimmed.trim_matches([' ', '.']);
    if cleaned.is_empty() || trimmed.starts_with('.') {
        return Err("Note filename cannot be empty or start with a dot".to_string());
    }

    let with_ext = if cleaned.to_ascii_lowercase().ends_with(".md") {
        cleaned.to_string()
    } else {
        format!("{cleaned}.md")
    };

    let stem = with_ext
        .strip_suffix(".md")
        .or_else(|| with_ext.strip_suffix(".MD"))
        .unwrap_or(&with_ext)
        .trim_end_matches([' ', '.']);
    if stem.is_empty() {
        return Err("Note filename cannot be empty".to_string());
    }
    let upper_stem = stem.to_ascii_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&upper_stem.as_str()) {
        return Err("Invalid note filename: reserved system name".to_string());
    }
    if with_ext.chars().count() > MAX_NOTE_FILENAME_LEN {
        return Err("Note filename is too long".to_string());
    }
    Ok(format!("{stem}.md"))
}

pub fn resolve_note_path(dir: &Path, raw_name: &str) -> Result<(String, PathBuf), String> {
    let safe_name = sanitize_note_filename(raw_name)?;
    let candidate = dir.join(&safe_name);
    if candidate.parent() != Some(dir) {
        return Err("Resolved note path escapes notes folder".to_string());
    }
    if let Ok(canon_dir) = fs::canonicalize(dir)
        && candidate.exists()
        && let Ok(canon_file) = fs::canonicalize(&candidate)
        && canon_file.parent() != Some(canon_dir.as_path())
    {
        return Err("Resolved note symlink escapes notes folder".to_string());
    }
    Ok((safe_name, candidate))
}

fn note_title_from_filename(name: &str) -> String {
    if name.len() >= 3 && name[name.len() - 3..].eq_ignore_ascii_case(".md") {
        name[..name.len() - 3].to_string()
    } else {
        name.to_string()
    }
}

fn file_modified_unix(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn summary_from_path(name: String, path: &Path) -> NoteFileSummary {
    let meta = fs::metadata(path).ok();
    let modified_at = meta.as_ref().map(file_modified_unix).unwrap_or(0);
    let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    NoteFileSummary {
        title: note_title_from_filename(&name),
        name,
        modified_at,
        size_bytes,
    }
}

fn unix_now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn domain_to_safe_stem(domain: &str) -> String {
    let mut out = String::with_capacity(domain.len());
    for ch in domain.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches(['.', '-', '_']);
    if trimmed.is_empty() {
        "site-note".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

// --- Operaciones CRUD seguras ---

pub fn list_notes(dir: &Path) -> Result<Vec<NoteFileSummary>, String> {
    fs::create_dir_all(dir).map_err(|err| format!("Failed to access notes folder: {err}"))?;
    let entries = fs::read_dir(dir).map_err(|err| format!("Failed to list notes folder: {err}"))?;
    let mut items = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name_os) = path.file_name() else {
            continue;
        };
        let name = name_os.to_string_lossy().to_string();
        if name.starts_with('.') || !name.to_ascii_lowercase().ends_with(".md") {
            continue;
        }
        items.push(summary_from_path(name, &path));
    }
    items.sort_by(|a, b| {
        b.modified_at
            .cmp(&a.modified_at)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    Ok(items)
}

pub fn read_note(dir: &Path, raw_name: &str) -> Result<String, String> {
    let (_, path) = resolve_note_path(dir, raw_name)?;
    let meta = fs::metadata(&path).map_err(|err| format!("Note not found: {err}"))?;
    if meta.len() as usize > MAX_NOTE_BYTES {
        return Err("Note exceeds 256 KB limit".to_string());
    }
    fs::read_to_string(&path).map_err(|err| format!("Failed to read note: {err}"))
}

pub fn write_note_atomic(
    dir: &Path,
    raw_name: &str,
    content: &str,
) -> Result<NoteFileSummary, String> {
    if content.len() > MAX_NOTE_BYTES {
        return Err("Note exceeds 256 KB limit".to_string());
    }
    fs::create_dir_all(dir).map_err(|err| format!("Failed to access notes folder: {err}"))?;
    let (safe_name, target_path) = resolve_note_path(dir, raw_name)?;
    let tmp_name = format!(
        ".navito-note-{}-{}.tmp",
        std::process::id(),
        unix_now_nanos()
    );
    let tmp_path = dir.join(tmp_name);

    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to write temporary note file: {err}"));
    }

    if let Err(err) = fs::rename(&tmp_path, &target_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to replace note file: {err}"));
    }
    Ok(summary_from_path(safe_name, &target_path))
}

pub fn create_note(dir: &Path, requested_name: Option<&str>) -> Result<NoteFileSummary, String> {
    fs::create_dir_all(dir).map_err(|err| format!("Failed to access notes folder: {err}"))?;
    let base = match requested_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => note_title_from_filename(&sanitize_note_filename(raw)?),
        None => {
            let secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            format!("note-{secs}")
        }
    };

    let mut candidate = format!("{base}.md");
    let mut counter: u32 = 2;
    while dir.join(&candidate).exists() {
        candidate = format!("{base}-{counter}.md");
        counter = counter.saturating_add(1);
    }
    write_note_atomic(dir, &candidate, "")
}

pub fn rename_note(
    dir: &Path,
    old_name: &str,
    new_name: &str,
) -> Result<NoteFileSummary, String> {
    let (safe_old, old_path) = resolve_note_path(dir, old_name)?;
    let (safe_new, new_path) = resolve_note_path(dir, new_name)?;
    if !old_path.exists() {
        return Err("Source note does not exist".to_string());
    }
    if safe_old.eq_ignore_ascii_case(&safe_new) && safe_old == safe_new {
        return Ok(summary_from_path(safe_new, &new_path));
    }
    if !safe_old.eq_ignore_ascii_case(&safe_new) && new_path.exists() {
        return Err("A note with that name already exists".to_string());
    }
    fs::rename(&old_path, &new_path).map_err(|err| format!("Failed to rename note: {err}"))?;
    Ok(summary_from_path(safe_new, &new_path))
}

pub fn delete_note(dir: &Path, raw_name: &str) -> Result<(), String> {
    let (_, path) = resolve_note_path(dir, raw_name)?;
    if !path.exists() {
        return Err("Note does not exist".to_string());
    }
    fs::remove_file(&path).map_err(|err| format!("Failed to delete note: {err}"))
}

// --- Migración inicial no destructiva desde SQLite ---

pub fn migrate_legacy_domain_notes(
    dir: &Path,
    legacy_notes: &[(String, String)],
) -> Result<usize, String> {
    if legacy_notes.is_empty() {
        return Ok(0);
    }
    let existing = list_notes(dir)?;
    if !existing.is_empty() {
        return Ok(0);
    }
    let mut migrated = 0usize;
    for (domain, content) in legacy_notes {
        if content.trim().is_empty() {
            continue;
        }
        let stem = domain_to_safe_stem(domain);
        let mut filename = format!("{stem}.md");
        let mut idx: u32 = 2;
        while dir.join(&filename).exists() {
            filename = format!("{stem}-{idx}.md");
            idx = idx.saturating_add(1);
        }
        write_note_atomic(dir, &filename, content)?;
        migrated += 1;
    }
    Ok(migrated)
}

// --- Abrir carpeta en el explorador del sistema ---

pub fn open_notes_folder(dir: &Path, custom_file_manager: Option<&str>) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| format!("Failed to create notes folder: {err}"))?;
    #[cfg(target_os = "windows")]
    {
        if let Some(custom) = custom_file_manager.map(str::trim).filter(|s| !s.is_empty()) {
            let p = PathBuf::from(custom);
            if p.is_file()
                && std::process::Command::new(p).arg(dir).spawn().is_ok()
            {
                return Ok(());
            }
        }
        std::process::Command::new("explorer.exe")
            .arg(dir)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("Failed to open notes folder: {err}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = custom_file_manager;
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("Failed to open notes folder: {err}"))
    }
}

// --- Pruebas unitarias ---

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "navito_notes_fs_{label}_{}_{}",
            std::process::id(),
            unix_now_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_path_traversal_and_invalid_names() {
        for bad in [
            "",
            "   ",
            "..",
            "../secret.md",
            "..\\secret.md",
            "sub/note.md",
            "sub\\note.md",
            "bad:name.md",
            "bad*name.md",
            "CON",
            "nul.md",
            "COM1.md",
            "foo\0bar.md",
            ".md",
        ] {
            assert!(
                sanitize_note_filename(bad).is_err(),
                "expected rejection for {bad:?}"
            );
        }
        assert_eq!(sanitize_note_filename("My Note").unwrap(), "My Note.md");
        assert_eq!(sanitize_note_filename("readme.MD").unwrap(), "readme.md");
    }

    #[test]
    fn crud_atomic_overwrite_rename_and_delete() {
        let dir = temp_test_dir("crud");
        let created = create_note(&dir, Some("Project Plan")).unwrap();
        assert_eq!(created.name, "Project Plan.md");
        assert_eq!(created.title, "Project Plan");

        write_note_atomic(&dir, &created.name, "v1").unwrap();
        assert_eq!(read_note(&dir, &created.name).unwrap(), "v1");

        write_note_atomic(&dir, &created.name, "v2 updated").unwrap();
        assert_eq!(read_note(&dir, &created.name).unwrap(), "v2 updated");

        let renamed = rename_note(&dir, &created.name, "Roadmap").unwrap();
        assert_eq!(renamed.name, "Roadmap.md");
        assert_eq!(read_note(&dir, "Roadmap.md").unwrap(), "v2 updated");

        let listed = list_notes(&dir).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Roadmap.md");

        delete_note(&dir, "Roadmap.md").unwrap();
        assert!(list_notes(&dir).unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_legacy_notes_only_when_folder_is_empty() {
        let dir = temp_test_dir("migrate");
        let legacy = vec![
            ("github.com".to_string(), "Review PR #42".to_string()),
            ("empty.example".to_string(), "   ".to_string()),
        ];
        assert_eq!(migrate_legacy_domain_notes(&dir, &legacy).unwrap(), 1);
        assert_eq!(read_note(&dir, "github.com.md").unwrap(), "Review PR #42");

        // Second run must skip because folder is no longer empty.
        assert_eq!(migrate_legacy_domain_notes(&dir, &legacy).unwrap(), 0);
        assert_eq!(list_notes(&dir).unwrap().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
