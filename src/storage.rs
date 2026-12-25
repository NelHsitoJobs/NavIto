// --- Persistencia SQLite con FTS5 ---

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::ipc::{
    AddonKind, ClearRange, HistoryEntry, InstalledAddon, PasswordSummary, PermissionDecision,
    PermissionKind, SearchResult, SearchSource, Shortcut, WorkspaceSnapshotSummary,
};

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    visit_count INTEGER NOT NULL DEFAULT 1,
    last_visit INTEGER NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
    title,
    url,
    content='history',
    content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);

CREATE TRIGGER IF NOT EXISTS history_ai AFTER INSERT ON history BEGIN
    INSERT INTO history_fts(rowid, title, url)
    VALUES (new.id, new.title, new.url);
END;

CREATE TRIGGER IF NOT EXISTS history_ad AFTER DELETE ON history BEGIN
    INSERT INTO history_fts(history_fts, rowid, title, url)
    VALUES ('delete', old.id, old.title, old.url);
END;

CREATE TRIGGER IF NOT EXISTS history_au AFTER UPDATE ON history BEGIN
    INSERT INTO history_fts(history_fts, rowid, title, url)
    VALUES ('delete', old.id, old.title, old.url);
    INSERT INTO history_fts(rowid, title, url)
    VALUES (new.id, new.title, new.url);
END;

CREATE TABLE IF NOT EXISTS bookmarks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    folder TEXT NOT NULL DEFAULT 'general',
    created_at INTEGER NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS bookmarks_fts USING fts5(
    title,
    url,
    folder,
    content='bookmarks',
    content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);

CREATE TRIGGER IF NOT EXISTS bookmarks_ai AFTER INSERT ON bookmarks BEGIN
    INSERT INTO bookmarks_fts(rowid, title, url, folder)
    VALUES (new.id, new.title, new.url, new.folder);
END;

CREATE TRIGGER IF NOT EXISTS bookmarks_ad AFTER DELETE ON bookmarks BEGIN
    INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url, folder)
    VALUES ('delete', old.id, old.title, old.url, old.folder);
END;

CREATE TRIGGER IF NOT EXISTS bookmarks_au AFTER UPDATE ON bookmarks BEGIN
    INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url, folder)
    VALUES ('delete', old.id, old.title, old.url, old.folder);
    INSERT INTO bookmarks_fts(rowid, title, url, folder)
    VALUES (new.id, new.title, new.url, new.folder);
END;

CREATE TABLE IF NOT EXISTS shortcuts (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    url TEXT NOT NULL,
    icon TEXT NOT NULL,
    position INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS addons (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    description TEXT NOT NULL,
    match_patterns TEXT NOT NULL,
    source_url TEXT NOT NULL,
    file_path TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS gm_values (
    addon_id TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (addon_id, key)
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS adblock_whitelist (
    domain TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS session_state (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS permissions (
    origin TEXT NOT NULL,
    kind TEXT NOT NULL,
    decision TEXT NOT NULL,
    PRIMARY KEY (origin, kind)
);

CREATE TABLE IF NOT EXISTS domain_zoom (
    domain TEXT PRIMARY KEY,
    factor REAL NOT NULL
);

CREATE TABLE IF NOT EXISTS passwords (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    origin TEXT NOT NULL,
    username TEXT NOT NULL,
    password_nonce BLOB NOT NULL,
    password_ciphertext BLOB NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(origin, username)
);

CREATE TABLE IF NOT EXISTS downloads (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    path TEXT NOT NULL,
    url TEXT NOT NULL,
    status TEXT NOT NULL,
    received_bytes INTEGER NOT NULL DEFAULT 0,
    total_bytes INTEGER,
    started_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS security_exceptions (
    host TEXT PRIMARY KEY,
    allow_http INTEGER NOT NULL DEFAULT 0,
    allow_invalid_cert INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS workspace_snapshots (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    layout_json TEXT NOT NULL,
    tab_count INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
";

const DEFAULT_SHORTCUTS: [(&str, &str, &str, &str, i64); 4] = [
    (
        "youtube",
        "YouTube",
        "https://www.youtube.com",
        "youtube",
        0,
    ),
    ("gemini", "Gemini", "https://gemini.google.com", "gemini", 1),
    ("gmail", "Gmail", "https://mail.google.com", "gmail", 2),
    (
        "telegram",
        "Telegram",
        "https://web.telegram.org",
        "telegram",
        3,
    ),
];

pub struct Storage {
    conn: Connection,
}

impl Storage {
    // --- Inicialización ---

    pub fn open_default() -> rusqlite::Result<Self> {
        match default_db_path() {
            Some(path) => {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                Self::open_at(&path).or_else(|_| Self::open_in_memory())
            }
            None => Self::open_in_memory(),
        }
    }

    pub fn open_at(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        let storage = Self { conn };
        storage.init()?;
        Ok(storage)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        let storage = Self { conn };
        storage.init()?;
        Ok(storage)
    }

    fn init(&self) -> rusqlite::Result<()> {
        self.conn
            .execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        self.conn.execute_batch(SCHEMA_SQL)?;
        self.migrate_settings_schema();
        self.seed_default_shortcuts()?;
        self.seed_default_bookmarks()?;
        Ok(())
    }

    pub fn migrate_settings_schema(&self) {
        const SETTING_MIGRATION_COLUMNS: [(&str, &str); 5] = [
            ("language", "TEXT NOT NULL DEFAULT 'en'"),
            ("onboarding_completed", "INTEGER NOT NULL DEFAULT 0"),
            ("transparent_mode", "INTEGER NOT NULL DEFAULT 1"),
            ("theme_accent", "TEXT NOT NULL DEFAULT '#6c5ce7'"),
            ("startup_mode", "TEXT NOT NULL DEFAULT 'newtab'"),
        ];
        for (col, spec) in SETTING_MIGRATION_COLUMNS {
            let sql = format!("ALTER TABLE settings ADD COLUMN {col} {spec}");
            if let Err(err) = self.conn.execute(&sql, []) {
                let msg = err.to_string().to_ascii_lowercase();
                if !msg.contains("duplicate column") {
                    eprintln!("[NavIto] SQLite migration warning ({col}): {err}");
                }
            }
        }
        if let Err(err) = self.conn.execute(
            "ALTER TABLE adblock_whitelist ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0",
            [],
        ) {
            let msg = err.to_string().to_ascii_lowercase();
            if !msg.contains("duplicate column") {
                eprintln!(
                    "[NavIto] SQLite migration warning (adblock_whitelist.created_at): {err}"
                );
            }
        }
    }

    pub fn sync_settings_columns(
        &self,
        key: &str,
        language: &str,
        onboarding_completed: bool,
        transparent_mode: bool,
        theme_accent: &str,
        startup_mode: &str,
    ) {
        let _ = self.conn.execute(
            "UPDATE settings
             SET language = ?2,
                 onboarding_completed = ?3,
                 transparent_mode = ?4,
                 theme_accent = ?5,
                 startup_mode = ?6
             WHERE key = ?1",
            params![
                key,
                language,
                if onboarding_completed { 1_i64 } else { 0_i64 },
                if transparent_mode { 1_i64 } else { 0_i64 },
                theme_accent,
                startup_mode,
            ],
        );
    }

    fn seed_default_shortcuts(&self) -> rusqlite::Result<()> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM shortcuts", [], |row| row.get(0))?;
        if count > 0 {
            return Ok(());
        }

        let mut stmt = self.conn.prepare(
            "INSERT INTO shortcuts (id, title, url, icon, position) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (id, title, url, icon, position) in DEFAULT_SHORTCUTS {
            stmt.execute(params![id, title, url, icon, position])?;
        }
        Ok(())
    }

    fn seed_default_bookmarks(&self) -> rusqlite::Result<()> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM bookmarks", [], |row| row.get(0))?;
        if count > 0 {
            return Ok(());
        }

        let now = unix_timestamp();
        let mut stmt = self.conn.prepare(
            "INSERT OR IGNORE INTO bookmarks (url, title, folder, created_at) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (_, title, url, _, _) in DEFAULT_SHORTCUTS {
            stmt.execute(params![url, title, "speed_dial", now])?;
        }
        Ok(())
    }

    // --- Historial FTS5 ---

    pub fn record_visit(&self, url: &str, title: &str) -> rusqlite::Result<()> {
        let now = unix_timestamp();
        let display_title = if title.trim().is_empty() { url } else { title };
        self.conn.execute(
            "INSERT INTO history (url, title, visit_count, last_visit)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(url) DO UPDATE SET
                 title = CASE WHEN length(excluded.title) > 0 THEN excluded.title ELSE history.title END,
                 visit_count = history.visit_count + 1,
                 last_visit = excluded.last_visit",
            params![url, display_title, now],
        )?;
        Ok(())
    }

    pub fn search_history_fts(
        &self,
        raw_query: &str,
        limit: usize,
    ) -> rusqlite::Result<Vec<SearchResult>> {
        let fts_query = sanitize_fts_query(raw_query);
        if fts_query.is_empty() {
            return self.recent_history(limit);
        }

        let now = unix_timestamp();
        let mut stmt = self.conn.prepare(
            "SELECT h.title, h.url, bm25(history_fts, 2.5, 1.0) AS rank, h.visit_count, h.last_visit
             FROM history_fts
             JOIN history h ON h.id = history_fts.rowid
             WHERE history_fts MATCH ?1
             ORDER BY rank ASC, h.visit_count DESC, h.last_visit DESC
             LIMIT ?2",
        )?;

        let rows = stmt.query_map(params![fts_query, limit as i64], |row| {
            let title: String = row.get(0)?;
            let url: String = row.get(1)?;
            let rank: f64 = row.get(2)?;
            let visits: i64 = row.get(3)?;
            let last_visit: i64 = row.get(4)?;
            let age_hours = ((now - last_visit).max(0) as f64) / 3600.0;
            let recency_boost = 1.0 / (1.0 + age_hours * 0.02);
            let score = (-rank).max(0.0) + (visits as f64).ln_1p() * 0.35 + recency_boost;
            Ok(SearchResult {
                title,
                url,
                source: SearchSource::History,
                score,
            })
        })?;

        rows.collect()
    }

    pub fn recent_history(&self, limit: usize) -> rusqlite::Result<Vec<SearchResult>> {
        let mut stmt = self.conn.prepare(
            "SELECT title, url, visit_count
             FROM history
             ORDER BY last_visit DESC, visit_count DESC
             LIMIT ?1",
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            let title: String = row.get(0)?;
            let url: String = row.get(1)?;
            let visits: i64 = row.get(2)?;
            Ok(SearchResult {
                title,
                url,
                source: SearchSource::History,
                score: (visits as f64).ln_1p() + 0.5,
            })
        })?;

        rows.collect()
    }

    // --- Marcadores FTS5 ---

    pub fn add_bookmark(&self, url: &str, title: &str, folder: &str) -> rusqlite::Result<()> {
        let now = unix_timestamp();
        let display_title = if title.trim().is_empty() { url } else { title };
        let clean_folder = if folder.trim().is_empty() {
            "general"
        } else {
            folder
        };
        self.conn.execute(
            "INSERT INTO bookmarks (url, title, folder, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(url) DO UPDATE SET
                 title = excluded.title,
                 folder = excluded.folder",
            params![url, display_title, clean_folder, now],
        )?;
        Ok(())
    }

    pub fn add_bookmark_if_missing(
        &self,
        url: &str,
        title: &str,
        folder: &str,
    ) -> rusqlite::Result<bool> {
        let now = unix_timestamp();
        let display_title = if title.trim().is_empty() { url } else { title };
        let clean_folder = if folder.trim().is_empty() {
            "general"
        } else {
            folder
        };
        let changed = self.conn.execute(
            "INSERT OR IGNORE INTO bookmarks (url, title, folder, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![url, display_title, clean_folder, now],
        )?;
        Ok(changed > 0)
    }

    pub fn add_bookmarks_batch(
        &mut self,
        items: &[(String, String, String)],
    ) -> rusqlite::Result<(usize, usize)> {
        if items.is_empty() {
            return Ok((0, 0));
        }
        let now = unix_timestamp();
        let tx = self.conn.transaction()?;
        let mut seen: HashSet<String> = {
            let mut stmt = tx.prepare("SELECT url FROM bookmarks")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            let mut set = HashSet::new();
            for row in rows {
                let existing = row?;
                let normalized = crate::importer::normalize_bookmark_url(&existing)
                    .unwrap_or_else(|| existing.trim().to_ascii_lowercase());
                set.insert(normalized);
            }
            set
        };

        let mut imported = 0_usize;
        let mut skipped = 0_usize;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO bookmarks (url, title, folder, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (url, title, folder) in items {
                let normalized = crate::importer::normalize_bookmark_url(url)
                    .unwrap_or_else(|| url.trim().to_ascii_lowercase());
                if !seen.insert(normalized.clone()) {
                    skipped += 1;
                    continue;
                }
                let display_title = if title.trim().is_empty() {
                    normalized.as_str()
                } else {
                    title.trim()
                };
                let clean_folder = if folder.trim().is_empty() {
                    "imported"
                } else {
                    folder.trim()
                };
                let changed = stmt.execute(params![normalized, display_title, clean_folder, now])?;
                if changed > 0 {
                    imported += 1;
                } else {
                    skipped += 1;
                }
            }
        }
        tx.commit()?;
        Ok((imported, skipped))
    }

    pub fn is_bookmarked(&self, url: &str) -> rusqlite::Result<bool> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM bookmarks WHERE url = ?1 LIMIT 1",
                params![url],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn list_bookmarks(&self, limit: usize) -> rusqlite::Result<Vec<crate::ipc::BookmarkItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, url, title, folder
             FROM bookmarks
             ORDER BY created_at DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(crate::ipc::BookmarkItem {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                folder: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn autocomplete_domain_or_url(&self, raw_prefix: &str) -> rusqlite::Result<Option<String>> {
        let prefix = raw_prefix.trim().to_ascii_lowercase();
        if prefix.len() < 2 || prefix.contains(' ') {
            return Ok(None);
        }
        let like_pattern = format!("%{prefix}%");
        let mut stmt = self.conn.prepare(
            "SELECT url, visit_count
             FROM history
             WHERE lower(url) LIKE ?1
             ORDER BY visit_count DESC, last_visit DESC
             LIMIT 30",
        )?;
        let rows = stmt.query_map(params![like_pattern], |row| row.get::<_, String>(0))?;
        for url in rows.flatten() {
            let trimmed = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"))
                .unwrap_or(&url);
            let stripped = trimmed.strip_prefix("www.").unwrap_or(trimmed);
            let lower = stripped.to_ascii_lowercase();
            let host = lower.split('/').next().unwrap_or(&lower);
            if host.starts_with(&prefix) && host.len() > prefix.len() {
                return Ok(Some(host.to_string()));
            }
            if lower.starts_with(&prefix) && lower.len() > prefix.len() {
                return Ok(Some(stripped.trim_end_matches('/').to_string()));
            }
        }
        Ok(None)
    }

    pub fn remove_bookmark(&self, url: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE url = ?1", params![url])?;
        Ok(())
    }

    pub fn search_bookmarks_fts(
        &self,
        raw_query: &str,
        limit: usize,
    ) -> rusqlite::Result<Vec<SearchResult>> {
        let fts_query = sanitize_fts_query(raw_query);
        if fts_query.is_empty() {
            return self.recent_bookmarks(limit);
        }

        let mut stmt = self.conn.prepare(
            "SELECT b.title, b.url, bm25(bookmarks_fts, 3.0, 1.5, 0.8) AS rank
             FROM bookmarks_fts
             JOIN bookmarks b ON b.id = bookmarks_fts.rowid
             WHERE bookmarks_fts MATCH ?1
             ORDER BY rank ASC, b.created_at DESC
             LIMIT ?2",
        )?;

        let rows = stmt.query_map(params![fts_query, limit as i64], |row| {
            let title: String = row.get(0)?;
            let url: String = row.get(1)?;
            let rank: f64 = row.get(2)?;
            let score = (-rank).max(0.0) + 1.8;
            Ok(SearchResult {
                title,
                url,
                source: SearchSource::Bookmark,
                score,
            })
        })?;

        rows.collect()
    }

    pub fn recent_bookmarks(&self, limit: usize) -> rusqlite::Result<Vec<SearchResult>> {
        let mut stmt = self.conn.prepare(
            "SELECT title, url
             FROM bookmarks
             ORDER BY created_at DESC
             LIMIT ?1",
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(SearchResult {
                title: row.get(0)?,
                url: row.get(1)?,
                source: SearchSource::Bookmark,
                score: 1.4,
            })
        })?;

        rows.collect()
    }

    // --- Accesos directos ---

    pub fn get_shortcuts(&self) -> rusqlite::Result<Vec<Shortcut>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, url, icon
             FROM shortcuts
             ORDER BY position ASC",
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(Shortcut {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                icon: row.get(3)?,
            })
        })?;

        rows.collect()
    }

    pub fn save_shortcuts(&mut self, shortcuts: &[Shortcut]) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM shortcuts", [])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO shortcuts (id, title, url, icon, position)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (index, shortcut) in shortcuts.iter().enumerate() {
                stmt.execute(params![
                    shortcut.id,
                    shortcut.title,
                    shortcut.url,
                    shortcut.icon,
                    index as i64,
                ])?;
            }
        }
        tx.commit()
    }

    // --- Addons, valores GM y ajustes ---

    pub fn upsert_addon(&self, addon: &InstalledAddon) -> rusqlite::Result<()> {
        let kind = match addon.kind {
            AddonKind::UserScript => "user_script",
            AddonKind::UserStyle => "user_style",
            AddonKind::Crx => "crx",
        };
        let patterns_json =
            serde_json::to_string(&addon.match_patterns).unwrap_or_else(|_| "[]".to_string());
        self.conn.execute(
            "INSERT INTO addons (id, kind, name, version, description, match_patterns, source_url, file_path, enabled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 kind = excluded.kind,
                 name = excluded.name,
                 version = excluded.version,
                 description = excluded.description,
                 match_patterns = excluded.match_patterns,
                 source_url = excluded.source_url,
                 file_path = excluded.file_path,
                 enabled = excluded.enabled",
            params![
                addon.id,
                kind,
                addon.name,
                addon.version,
                addon.description,
                patterns_json,
                addon.source_url,
                addon.file_path,
                if addon.enabled { 1_i64 } else { 0_i64 },
            ],
        )?;
        Ok(())
    }

    pub fn list_addons(&self) -> rusqlite::Result<Vec<InstalledAddon>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, name, version, description, match_patterns, source_url, file_path, enabled
             FROM addons
             ORDER BY name ASC",
        )?;

        let rows = stmt.query_map([], |row| {
            let kind_str: String = row.get(1)?;
            let kind = match kind_str.as_str() {
                "user_script" => AddonKind::UserScript,
                "user_style" => AddonKind::UserStyle,
                _ => AddonKind::Crx,
            };
            let patterns_json: String = row.get(5)?;
            let match_patterns: Vec<String> =
                serde_json::from_str(&patterns_json).unwrap_or_default();
            let enabled_num: i64 = row.get(8)?;
            Ok(InstalledAddon {
                id: row.get(0)?,
                kind,
                name: row.get(2)?,
                version: row.get(3)?,
                description: row.get(4)?,
                match_patterns,
                source_url: row.get(6)?,
                file_path: row.get(7)?,
                enabled: enabled_num != 0,
            })
        })?;

        rows.collect()
    }

    pub fn set_addon_enabled(&self, id: &str, enabled: bool) -> rusqlite::Result<()> {
        self.conn.execute(
            "UPDATE addons SET enabled = ?1 WHERE id = ?2",
            params![if enabled { 1_i64 } else { 0_i64 }, id],
        )?;
        Ok(())
    }

    pub fn delete_addon(&self, id: &str) -> rusqlite::Result<Option<String>> {
        let file_path: Option<String> = self
            .conn
            .query_row(
                "SELECT file_path FROM addons WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        self.conn
            .execute("DELETE FROM gm_values WHERE addon_id = ?1", params![id])?;
        self.conn
            .execute("DELETE FROM addons WHERE id = ?1", params![id])?;
        Ok(file_path)
    }

    pub fn set_gm_value(&self, addon_id: &str, key: &str, value: &str) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO gm_values (addon_id, key, value)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(addon_id, key) DO UPDATE SET value = excluded.value",
            params![addon_id, key, value],
        )?;
        Ok(())
    }

    pub fn get_gm_values(&self, addon_id: &str) -> rusqlite::Result<HashMap<String, String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, value FROM gm_values WHERE addon_id = ?1")?;
        let rows = stmt.query_map(params![addon_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;

        let mut map = HashMap::new();
        for entry in rows {
            let (k, v) = entry?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn get_setting(&self, key: &str) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value)
             VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // --- Lista blanca de adblock ---

    pub fn load_adblock_whitelist(&self) -> rusqlite::Result<HashSet<String>> {
        let mut stmt = self.conn.prepare("SELECT domain FROM adblock_whitelist")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut set = HashSet::new();
        for entry in rows {
            let normalized = crate::adblock_engine::normalize_domain(&entry?);
            if !normalized.is_empty() {
                set.insert(normalized);
            }
        }
        Ok(set)
    }

    pub fn set_adblock_whitelisted(&self, domain: &str, whitelisted: bool) -> rusqlite::Result<()> {
        let clean = crate::adblock_engine::normalize_domain(domain);
        if clean.is_empty() {
            return Ok(());
        }
        if whitelisted {
            let now = unix_timestamp();
            self.conn.execute(
                "INSERT OR IGNORE INTO adblock_whitelist (domain, created_at) VALUES (?1, ?2)",
                params![clean, now],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM adblock_whitelist WHERE domain = ?1",
                params![clean],
            )?;
        }
        Ok(())
    }

    // --- Persistencia de sesión ---

    pub fn save_session(
        &self,
        urls: &[String],
        active_index: usize,
        layout_json: &str,
    ) -> rusqlite::Result<()> {
        let urls_json = serde_json::to_string(urls).unwrap_or_else(|_| "[]".to_string());
        self.set_setting("session_urls", &urls_json)?;
        self.conn.execute(
            "INSERT INTO session_state (key, value) VALUES ('urls', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![urls_json],
        )?;
        self.conn.execute(
            "INSERT INTO session_state (key, value) VALUES ('active_index', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![active_index.to_string()],
        )?;
        self.conn.execute(
            "INSERT INTO session_state (key, value) VALUES ('layout_mode', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![layout_json],
        )?;
        Ok(())
    }

    pub fn save_pinned_indices(&self, pinned: &[usize]) -> rusqlite::Result<()> {
        let json = serde_json::to_string(pinned).unwrap_or_else(|_| "[]".to_string());
        self.conn.execute(
            "INSERT INTO session_state (key, value) VALUES ('pinned_indices', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }

    pub fn load_pinned_indices(&self) -> rusqlite::Result<Vec<usize>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM session_state WHERE key = 'pinned_indices'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|s| serde_json::from_str::<Vec<usize>>(&s).ok())
            .unwrap_or_default())
    }

    pub fn load_session(&self) -> rusqlite::Result<Option<(Vec<String>, usize, String)>> {
        let urls_raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM session_state WHERE key = 'urls'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(urls_json) = urls_raw else {
            return Ok(None);
        };
        let urls: Vec<String> = serde_json::from_str(&urls_json).unwrap_or_default();
        if urls.is_empty() {
            return Ok(None);
        }
        let active_index: usize = self
            .conn
            .query_row(
                "SELECT value FROM session_state WHERE key = 'active_index'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
            .min(urls.len() - 1);
        let layout_json = self
            .conn
            .query_row(
                "SELECT value FROM session_state WHERE key = 'layout_mode'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or_else(|| "{\"mode\":\"single\"}".to_string());
        Ok(Some((urls, active_index, layout_json)))
    }

    // --- Permisos por origen ---

    pub fn load_all_permissions(
        &self,
    ) -> rusqlite::Result<HashMap<(String, String), PermissionDecision>> {
        let mut stmt = self
            .conn
            .prepare("SELECT origin, kind, decision FROM permissions")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut map = HashMap::new();
        for entry in rows {
            let (origin, kind, dec) = entry?;
            let decision = match dec.as_str() {
                "allow" => PermissionDecision::Allow,
                "deny" => PermissionDecision::Deny,
                _ => continue,
            };
            map.insert((origin, kind), decision);
        }
        Ok(map)
    }

    pub fn set_permission(
        &self,
        origin: &str,
        kind: PermissionKind,
        decision: PermissionDecision,
    ) -> rusqlite::Result<()> {
        let kind_key = permission_kind_key(kind);
        let dec_val = match decision {
            PermissionDecision::Allow => "allow",
            PermissionDecision::Deny => "deny",
        };
        self.conn.execute(
            "INSERT INTO permissions (origin, kind, decision) VALUES (?1, ?2, ?3)
             ON CONFLICT(origin, kind) DO UPDATE SET decision = excluded.decision",
            params![origin, kind_key, dec_val],
        )?;
        Ok(())
    }

    // --- Excepciones de seguridad (HTTP / certificado autofirmado) ---

    pub fn list_security_exceptions(
        &self,
    ) -> rusqlite::Result<Vec<crate::ipc::SecurityExceptionEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT host, allow_http, allow_invalid_cert, created_at
             FROM security_exceptions
             ORDER BY created_at DESC, host ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(crate::ipc::SecurityExceptionEntry {
                host: row.get(0)?,
                allow_http: row.get::<_, i64>(1)? != 0,
                allow_invalid_cert: row.get::<_, i64>(2)? != 0,
                created_at: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn upsert_security_exception(
        &self,
        raw_host: &str,
        kind: crate::ipc::UnsafeExceptionKind,
    ) -> rusqlite::Result<()> {
        let host = raw_host.trim().to_ascii_lowercase();
        if host.is_empty() {
            return Ok(());
        }
        let now = unix_timestamp();
        let (http_flag, cert_flag) = match kind {
            crate::ipc::UnsafeExceptionKind::Http => (1_i64, 0_i64),
            crate::ipc::UnsafeExceptionKind::InvalidCert => (0_i64, 1_i64),
        };
        self.conn.execute(
            "INSERT INTO security_exceptions (host, allow_http, allow_invalid_cert, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(host) DO UPDATE SET
                 allow_http = MAX(allow_http, excluded.allow_http),
                 allow_invalid_cert = MAX(allow_invalid_cert, excluded.allow_invalid_cert),
                 created_at = excluded.created_at",
            params![host, http_flag, cert_flag, now],
        )?;
        Ok(())
    }

    pub fn revoke_security_exception(&self, raw_host: &str) -> rusqlite::Result<()> {
        let host = raw_host.trim().to_ascii_lowercase();
        self.conn.execute(
            "DELETE FROM security_exceptions WHERE host = ?1",
            params![host],
        )?;
        Ok(())
    }

    // --- Zoom por dominio ---

    pub fn get_domain_zoom(&self, domain: &str) -> rusqlite::Result<Option<f64>> {
        let clean = domain.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return Ok(None);
        }
        self.conn
            .query_row(
                "SELECT factor FROM domain_zoom WHERE domain = ?1",
                params![clean],
                |row| row.get(0),
            )
            .optional()
    }

    pub fn set_domain_zoom(&self, domain: &str, factor: f64) -> rusqlite::Result<()> {
        let clean = domain.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO domain_zoom (domain, factor) VALUES (?1, ?2)
             ON CONFLICT(domain) DO UPDATE SET factor = excluded.factor",
            params![clean, factor],
        )?;
        Ok(())
    }

    // --- Gestión y limpieza de historial ---

    pub fn get_history(
        &self,
        query: Option<&str>,
        limit: usize,
    ) -> rusqlite::Result<Vec<HistoryEntry>> {
        let clamped_limit = limit.clamp(1, 500) as i64;
        let q = query.unwrap_or_default().trim();
        if !q.is_empty() {
            let fts = sanitize_fts_query(q);
            if !fts.is_empty() {
                let mut stmt = self.conn.prepare(
                    "SELECT h.id, h.url, h.title, h.visit_count, h.last_visit
                     FROM history_fts
                     JOIN history h ON h.id = history_fts.rowid
                     WHERE history_fts MATCH ?1
                     ORDER BY h.last_visit DESC
                     LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![fts, clamped_limit], |row| {
                    Ok(HistoryEntry {
                        id: row.get(0)?,
                        url: row.get(1)?,
                        title: row.get(2)?,
                        visit_count: row.get(3)?,
                        last_visit: row.get(4)?,
                    })
                })?;
                return rows.collect();
            }
        }

        let mut stmt = self.conn.prepare(
            "SELECT id, url, title, visit_count, last_visit
             FROM history
             ORDER BY last_visit DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![clamped_limit], |row| {
            Ok(HistoryEntry {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                visit_count: row.get(3)?,
                last_visit: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    pub fn delete_history_item(&self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM history WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_history(&self, range: ClearRange) -> rusqlite::Result<()> {
        let now = unix_timestamp();
        let cutoff = match range {
            ClearRange::LastHour => Some(now - 3600),
            ClearRange::Last24Hours => Some(now - 86_400),
            ClearRange::Last7Days => Some(now - 604_800),
            ClearRange::AllTime => None,
        };
        match cutoff {
            Some(since) => {
                self.conn
                    .execute("DELETE FROM history WHERE last_visit >= ?1", params![since])?;
            }
            None => {
                self.conn.execute("DELETE FROM history", [])?;
            }
        }
        Ok(())
    }

    // --- Bóveda cifrada de contraseñas ---

    pub fn save_encrypted_password(
        &self,
        origin: &str,
        username: &str,
        nonce: &[u8],
        ciphertext: &[u8],
    ) -> rusqlite::Result<()> {
        let now = unix_timestamp();
        self.conn.execute(
            "INSERT INTO passwords (origin, username, password_nonce, password_ciphertext, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(origin, username) DO UPDATE SET
                 password_nonce = excluded.password_nonce,
                 password_ciphertext = excluded.password_ciphertext,
                 updated_at = excluded.updated_at",
            params![origin, username, nonce, ciphertext, now],
        )?;
        Ok(())
    }

    pub fn import_encrypted_passwords_batch(
        &mut self,
        items: &[(String, String, Vec<u8>, Vec<u8>)],
    ) -> rusqlite::Result<(usize, usize)> {
        if items.is_empty() {
            return Ok((0, 0));
        }
        let now = unix_timestamp();
        let tx = self.conn.transaction()?;
        let mut imported = 0_usize;
        let mut skipped = 0_usize;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO passwords (origin, username, password_nonce, password_ciphertext, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (origin, username, nonce, ciphertext) in items {
                let changed = stmt.execute(params![origin, username, nonce, ciphertext, now])?;
                if changed > 0 {
                    imported += 1;
                } else {
                    skipped += 1;
                }
            }
        }
        tx.commit()?;
        Ok((imported, skipped))
    }

    pub fn list_password_summaries(&self) -> rusqlite::Result<Vec<PasswordSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, origin, username, updated_at
             FROM passwords
             ORDER BY origin ASC, username ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(PasswordSummary {
                id: row.get(0)?,
                origin: row.get(1)?,
                username: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn get_encrypted_password(&self, id: i64) -> rusqlite::Result<Option<(Vec<u8>, Vec<u8>)>> {
        self.conn
            .query_row(
                "SELECT password_nonce, password_ciphertext FROM passwords WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
    }

    pub fn get_encrypted_password_by_origin_user(
        &self,
        origin: &str,
        username: &str,
    ) -> rusqlite::Result<Option<(Vec<u8>, Vec<u8>)>> {
        self.conn
            .query_row(
                "SELECT password_nonce, password_ciphertext
                 FROM passwords
                 WHERE origin = ?1 AND username = ?2",
                params![origin, username],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
    }

    pub fn delete_password(&self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM passwords WHERE id = ?1", params![id])?;
        Ok(())
    }

    // --- Historial persistente de descargas ---

    pub fn upsert_download(&self, item: &crate::ipc::DownloadInfo) -> rusqlite::Result<()> {
        let status = match item.status {
            crate::ipc::DownloadStatus::InProgress => "in_progress",
            crate::ipc::DownloadStatus::Completed => "completed",
            crate::ipc::DownloadStatus::Failed => "failed",
        };
        let total = item.total_bytes.map(|v| v as i64);
        self.conn.execute(
            "INSERT INTO downloads (id, name, path, url, status, received_bytes, total_bytes, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 path = excluded.path,
                 url = excluded.url,
                 status = excluded.status,
                 received_bytes = excluded.received_bytes,
                 total_bytes = excluded.total_bytes,
                 started_at = excluded.started_at",
            params![
                item.id as i64,
                item.name,
                item.path,
                item.url,
                status,
                item.received_bytes as i64,
                total,
                item.started_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_downloads(&self, limit: usize) -> rusqlite::Result<Vec<crate::ipc::DownloadInfo>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, path, url, status, received_bytes, total_bytes, started_at
             FROM downloads
             ORDER BY started_at DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.clamp(1, 500) as i64], |row| {
            let status_raw: String = row.get(4)?;
            let status = match status_raw.as_str() {
                "in_progress" => crate::ipc::DownloadStatus::InProgress,
                "completed" => crate::ipc::DownloadStatus::Completed,
                _ => crate::ipc::DownloadStatus::Failed,
            };
            let total_raw: Option<i64> = row.get(6)?;
            Ok(crate::ipc::DownloadInfo {
                id: row.get::<_, i64>(0)?.max(0) as u64,
                name: row.get(1)?,
                path: row.get(2)?,
                url: row.get(3)?,
                status,
                received_bytes: row.get::<_, i64>(5)?.max(0) as u64,
                total_bytes: total_raw.filter(|v| *v >= 0).map(|v| v as u64),
                started_at: row.get(7)?,
            })
        })?;
        rows.collect()
    }

    pub fn clear_downloads(&self) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM downloads", [])?;
        Ok(())
    }

    // --- Snapshots de workspaces BSP ---

    pub fn save_workspace_snapshot(
        &mut self,
        id: &str,
        name: &str,
        layout_json: &str,
        tab_count: usize,
    ) -> rusqlite::Result<()> {
        let now = unix_timestamp();
        self.conn.execute(
            "INSERT INTO workspace_snapshots (id, name, layout_json, tab_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 layout_json = excluded.layout_json,
                 tab_count = excluded.tab_count,
                 created_at = excluded.created_at",
            params![id, name, layout_json, tab_count as i64, now],
        )?;
        Ok(())
    }

    pub fn list_workspace_snapshots(&self) -> rusqlite::Result<Vec<WorkspaceSnapshotSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, tab_count, created_at
             FROM workspace_snapshots
             ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(WorkspaceSnapshotSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                tab_count: row.get::<_, i64>(2)?.max(0) as usize,
                created_at: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn get_workspace_snapshot(&self, id: &str) -> rusqlite::Result<Option<(String, String)>> {
        self.conn
            .query_row(
                "SELECT name, layout_json FROM workspace_snapshots WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
    }

    pub fn delete_workspace_snapshot(&mut self, id: &str) -> rusqlite::Result<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM workspace_snapshots WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }
}

fn permission_kind_key(kind: PermissionKind) -> &'static str {
    match kind {
        PermissionKind::Microphone => "microphone",
        PermissionKind::Camera => "camera",
        PermissionKind::Notifications => "notifications",
        PermissionKind::ClipboardRead => "clipboard_read",
    }
}

// --- Utilidades de almacenamiento ---

fn default_db_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|base| base.join("NavIto").join("navito.db"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .map(|base| base.join("navito").join("navito.db"))
    }
}

fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn sanitize_fts_query(raw: &str) -> String {
    raw.split_whitespace()
        .filter_map(|token| {
            let cleaned: String = token
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
                .collect();
            if cleaned.is_empty() {
                None
            } else {
                Some(format!("\"{cleaned}\"*"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_adblock_whitelist_and_normalizes_domains() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE adblock_whitelist (domain TEXT PRIMARY KEY);")
            .unwrap();
        conn.execute(
            "INSERT INTO adblock_whitelist (domain) VALUES (?1)",
            params!["www.Example.COM"],
        )
        .unwrap();

        let storage = Storage { conn };
        storage.init().unwrap();
        storage.migrate_settings_schema();

        let loaded = storage.load_adblock_whitelist().unwrap();
        assert!(loaded.contains("example.com"));

        storage
            .set_adblock_whitelisted("  WWW.YouTube.COM ", true)
            .unwrap();
        let created_at: i64 = storage
            .conn
            .query_row(
                "SELECT created_at FROM adblock_whitelist WHERE domain = ?1",
                params!["youtube.com"],
                |row| row.get(0),
            )
            .unwrap();
        assert!(created_at > 0);

        storage
            .set_adblock_whitelisted("www.youtube.com", false)
            .unwrap();
        let loaded_after = storage.load_adblock_whitelist().unwrap();
        assert!(!loaded_after.contains("youtube.com"));
        assert!(loaded_after.contains("example.com"));
    }

    #[test]
    fn batch_imports_bookmarks_and_passwords_without_overwriting() {
        let mut storage = Storage::open_in_memory().unwrap();
        storage
            .add_bookmark("https://rust-lang.org/", "Rust Original", "barra")
            .unwrap();

        let bm_batch = vec![
            (
                "https://rust-lang.org".to_string(),
                "Rust Dup".to_string(),
                "imported".to_string(),
            ),
            (
                "https://docs.rs/".to_string(),
                "Docs.rs".to_string(),
                "Dev".to_string(),
            ),
            (
                "https://docs.rs".to_string(),
                "Docs Dup".to_string(),
                "Dev".to_string(),
            ),
        ];
        let (bm_imported, bm_skipped) = storage.add_bookmarks_batch(&bm_batch).unwrap();
        assert_eq!((bm_imported, bm_skipped), (1, 2));

        let pw_existing = vec![(
            "https://github.com".to_string(),
            "nel".to_string(),
            vec![1u8; 12],
            vec![2u8; 16],
        )];
        assert_eq!(
            storage
                .import_encrypted_passwords_batch(&pw_existing)
                .unwrap(),
            (1, 0)
        );
        let pw_second = vec![
            (
                "https://github.com".to_string(),
                "nel".to_string(),
                vec![9u8; 12],
                vec![9u8; 16],
            ),
            (
                "https://gitlab.com".to_string(),
                "nel".to_string(),
                vec![3u8; 12],
                vec![4u8; 16],
            ),
        ];
        assert_eq!(
            storage
                .import_encrypted_passwords_batch(&pw_second)
                .unwrap(),
            (1, 1)
        );
        let stored = storage
            .get_encrypted_password_by_origin_user("https://github.com", "nel")
            .unwrap()
            .unwrap();
        assert_eq!(stored, (vec![1u8; 12], vec![2u8; 16]));
    }

    #[test]
    fn workspace_snapshots_crud_and_idempotent_init() {
        let mut storage = Storage::open_in_memory().unwrap();
        storage.init().unwrap();

        assert!(storage.list_workspace_snapshots().unwrap().is_empty());

        storage
            .save_workspace_snapshot(
                "ws-1",
                "Research",
                r#"{"kind":"leaf","url":"https://rust-lang.org","title":"Rust"}"#,
                1,
            )
            .unwrap();
        storage
            .save_workspace_snapshot(
                "ws-2",
                "Split Dev",
                r#"{"kind":"split","direction":"horizontal","ratio":0.5,"first":{"kind":"leaf","url":"https://docs.rs","title":"Docs"},"second":{"kind":"leaf","url":"app://newtab","title":"New Tab"}}"#,
                2,
            )
            .unwrap();

        let list = storage.list_workspace_snapshots().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "ws-2");
        assert_eq!(list[0].tab_count, 2);
        assert_eq!(list[1].id, "ws-1");
        assert_eq!(list[1].tab_count, 1);

        let loaded = storage.get_workspace_snapshot("ws-1").unwrap().unwrap();
        assert_eq!(loaded.0, "Research");
        assert!(loaded.1.contains("https://rust-lang.org"));
        assert!(storage.get_workspace_snapshot("missing").unwrap().is_none());

        storage.init().unwrap();
        assert_eq!(storage.list_workspace_snapshots().unwrap().len(), 2);

        assert!(storage.delete_workspace_snapshot("ws-1").unwrap());
        assert!(!storage.delete_workspace_snapshot("ws-1").unwrap());
        let after = storage.list_workspace_snapshots().unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "ws-2");
    }
}
