// --- Importador de marcadores de Google Chrome ---

use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use crate::storage::Storage;

pub fn chrome_bookmarks_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(
            PathBuf::from(local)
                .join("Google")
                .join("Chrome")
                .join("User Data")
                .join("Default")
                .join("Bookmarks"),
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("google-chrome")
                .join("Default")
                .join("Bookmarks"),
        )
    }
}

pub fn parse_chrome_bookmarks_json(raw: &str) -> Vec<(String, String, String)> {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(roots) = root.get("roots") {
        if let Some(bar) = roots.get("bookmark_bar") {
            collect_chrome_nodes(bar, "barra", &mut out);
        }
        if let Some(other) = roots.get("other") {
            collect_chrome_nodes(other, "otros", &mut out);
        }
    }
    out
}

fn collect_chrome_nodes(node: &Value, folder: &str, out: &mut Vec<(String, String, String)>) {
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "url" {
        let Some(url) = node.get("url").and_then(Value::as_str) else {
            return;
        };
        let lower = url.to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            return;
        }
        let title = node
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(url);
        out.push((url.to_string(), title.to_string(), folder.to_string()));
        return;
    }

    if let Some(children) = node.get("children").and_then(Value::as_array) {
        let next_folder = node
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(folder);
        for child in children {
            collect_chrome_nodes(child, next_folder, out);
        }
    }
}

pub fn import_chrome_bookmarks(storage: &Storage) -> Result<usize, String> {
    let path = chrome_bookmarks_path()
        .ok_or_else(|| "No se pudo determinar la ruta de marcadores de Chrome".to_string())?;
    let raw = fs::read_to_string(&path)
        .map_err(|_| "No se encontró el archivo Bookmarks de Google Chrome".to_string())?;
    let items = parse_chrome_bookmarks_json(&raw);
    let mut imported = 0_usize;
    for (url, title, folder) in items {
        if let Ok(true) = storage.add_bookmark_if_missing(&url, &title, &folder) {
            imported += 1;
        }
    }
    Ok(imported)
}

// --- Pruebas unitarias de importación ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chrome_bookmarks_recursively() {
        let sample = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        { "type": "url", "name": "Rust", "url": "https://www.rust-lang.org" },
                        {
                            "type": "folder",
                            "name": "Dev",
                            "children": [
                                { "type": "url", "name": "GitHub", "url": "https://github.com" },
                                { "type": "url", "name": "Local", "url": "chrome://settings" }
                            ]
                        }
                    ]
                },
                "other": {
                    "type": "folder",
                    "name": "Other bookmarks",
                    "children": [
                        { "type": "url", "name": "Docs", "url": "https://docs.rs" }
                    ]
                }
            }
        }"#;
        let parsed = parse_chrome_bookmarks_json(sample);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].0, "https://www.rust-lang.org");
        assert_eq!(parsed[1].2, "Dev");
        assert_eq!(parsed[2].0, "https://docs.rs");
    }

    #[test]
    fn imports_without_duplicating_urls() {
        let storage = Storage::open_in_memory().unwrap();
        assert!(
            storage
                .add_bookmark_if_missing("https://example.com", "Example", "barra")
                .unwrap()
        );
        assert!(
            !storage
                .add_bookmark_if_missing("https://example.com", "Example Dup", "otros")
                .unwrap()
        );
    }
}
