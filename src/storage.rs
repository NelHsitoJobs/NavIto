// --- Persistencia SQLite con FTS5 ---

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use serde::{Deserialize, Serialize};

use crate::ipc::{
    AddonKind, BackdropMode, BrowserSettings, ClearRange, HistoryEntry, HistoryFtsHit,
    InstalledAddon, LinkedAccount, PasswordSummary, PermissionDecision, PermissionKind,
    SearchResult, SearchSource, Shortcut, SiteScriptlets, UiLayoutMode, UserProfileData,
    WorkspaceSnapshotSummary,
};

pub const MAX_HISTORY_BODY_BYTES: usize = 16 * 1024;
pub const MAX_DOMAIN_NOTE_BYTES: usize = 64 * 1024;
pub const MAX_SCRIPTLET_CSS_BYTES: usize = 16 * 1024;
pub const FTS_MARK_START: char = '\u{E000}';
pub const FTS_MARK_END: char = '\u{E001}';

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

CREATE TABLE IF NOT EXISTS user_profile (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    display_name TEXT NOT NULL DEFAULT 'NelHsito',
    primary_email TEXT NOT NULL DEFAULT '',
    avatar_path TEXT NOT NULL DEFAULT '',
    ring_mode TEXT NOT NULL DEFAULT 'auto',
    google_connected INTEGER NOT NULL DEFAULT 0,
    google_is_pro INTEGER NOT NULL DEFAULT 0,
    storage_used_bytes INTEGER NOT NULL DEFAULT 0,
    storage_limit_bytes INTEGER NOT NULL DEFAULT 0,
    last_sync_at INTEGER NOT NULL DEFAULT 0
);

INSERT OR IGNORE INTO user_profile (id) VALUES (1);

CREATE TABLE IF NOT EXISTS linked_accounts (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL,
    email TEXT NOT NULL,
    provider TEXT NOT NULL,
    google_slot INTEGER,
    custom_url TEXT NOT NULL DEFAULT '',
    is_primary INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE VIRTUAL TABLE IF NOT EXISTS history_content_fts USING fts5(
    url UNINDEXED,
    domain,
    title,
    body,
    visited_at UNINDEXED,
    tokenize='unicode61 remove_diacritics 2'
);

CREATE TABLE IF NOT EXISTS domain_notes (
    domain TEXT PRIMARY KEY,
    content TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS site_scriptlets (
    domain TEXT PRIMARY KEY,
    hide_shorts INTEGER NOT NULL DEFAULT 0,
    force_dark INTEGER NOT NULL DEFAULT 0,
    clean_mode INTEGER NOT NULL DEFAULT 0,
    custom_css TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS zapped_elements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    host TEXT NOT NULL,
    selector TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(host, selector)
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

pub type EncryptedPasswordRow = (i64, String, String, Vec<u8>, Vec<u8>, i64);

pub struct Storage {
    conn: Connection,
    db_path: Option<PathBuf>,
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
        let storage = Self {
            conn,
            db_path: Some(path.to_path_buf()),
        };
        storage.init()?;
        Ok(storage)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        let storage = Self {
            conn,
            db_path: None,
        };
        storage.init()?;
        Ok(storage)
    }

    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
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
        const SETTING_MIGRATION_COLUMNS: [(&str, &str); 18] = [
            ("language", "TEXT NOT NULL DEFAULT 'en'"),
            ("onboarding_completed", "INTEGER NOT NULL DEFAULT 0"),
            ("transparent_mode", "INTEGER NOT NULL DEFAULT 1"),
            ("theme_accent", "TEXT NOT NULL DEFAULT '#6c5ce7'"),
            ("startup_mode", "TEXT NOT NULL DEFAULT 'newtab'"),
            ("hardware_acceleration", "INTEGER NOT NULL DEFAULT 1"),
            ("webrtc_protection", "INTEGER NOT NULL DEFAULT 1"),
            ("search_engine", "TEXT NOT NULL DEFAULT 'google'"),
            ("custom_search_url", "TEXT NOT NULL DEFAULT ''"),
            ("startup_behavior", "TEXT NOT NULL DEFAULT 'new_tab'"),
            ("ai_enabled", "INTEGER NOT NULL DEFAULT 0"),
            ("ai_provider", "TEXT NOT NULL DEFAULT 'ollama'"),
            ("ai_endpoint", "TEXT NOT NULL DEFAULT 'http://127.0.0.1:11434'"),
            ("ai_model", "TEXT NOT NULL DEFAULT ''"),
            ("vertical_tabs", "INTEGER NOT NULL DEFAULT 0"),
            ("vertical_tabs_collapsed", "INTEGER NOT NULL DEFAULT 0"),
            ("smartscreen_enabled", "INTEGER NOT NULL DEFAULT 0"),
            ("notes_dir", "TEXT NOT NULL DEFAULT ''"),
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

    #[allow(clippy::too_many_arguments)]
    pub fn sync_browser_8a_columns(
        &self,
        key: &str,
        hardware_acceleration: bool,
        webrtc_protection: bool,
        search_engine: &str,
        custom_search_url: &str,
        startup_behavior: &str,
    ) {
        if let Err(err) = self.conn.execute(
            "UPDATE settings
             SET hardware_acceleration = ?2,
                 webrtc_protection = ?3,
                 search_engine = ?4,
                 custom_search_url = ?5,
                 startup_behavior = ?6
             WHERE key = ?1",
            params![
                key,
                if hardware_acceleration { 1_i64 } else { 0_i64 },
                if webrtc_protection { 1_i64 } else { 0_i64 },
                search_engine,
                custom_search_url,
                startup_behavior,
            ],
        ) {
            eprintln!("[NavIto] SQLite sync_browser_8a_columns warning: {err}");
        }
    }

    pub fn sync_browser_8b_columns(
        &self,
        key: &str,
        ai_enabled: bool,
        ai_provider: &str,
        ai_endpoint: &str,
        ai_model: &str,
    ) {
        if let Err(err) = self.conn.execute(
            "UPDATE settings
             SET ai_enabled = ?2,
                 ai_provider = ?3,
                 ai_endpoint = ?4,
                 ai_model = ?5
             WHERE key = ?1",
            params![
                key,
                if ai_enabled { 1_i64 } else { 0_i64 },
                ai_provider,
                ai_endpoint,
                ai_model,
            ],
        ) {
            eprintln!("[NavIto] SQLite sync_browser_8b_columns warning: {err}");
        }
    }

    pub fn sync_browser_8c_columns(
        &self,
        key: &str,
        vertical_tabs: bool,
        vertical_tabs_collapsed: bool,
    ) {
        if let Err(err) = self.conn.execute(
            "UPDATE settings
             SET vertical_tabs = ?2,
                 vertical_tabs_collapsed = ?3
             WHERE key = ?1",
            params![
                key,
                if vertical_tabs { 1_i64 } else { 0_i64 },
                if vertical_tabs_collapsed { 1_i64 } else { 0_i64 },
            ],
        ) {
            eprintln!("[NavIto] SQLite sync_browser_8c_columns warning: {err}");
        }
    }

    pub fn sync_browser_9a_columns(&self, key: &str, smartscreen_enabled: bool) {
        if let Err(err) = self.conn.execute(
            "UPDATE settings
             SET smartscreen_enabled = ?2
             WHERE key = ?1",
            params![key, if smartscreen_enabled { 1_i64 } else { 0_i64 }],
        ) {
            eprintln!("[NavIto] SQLite sync_browser_9a_columns warning: {err}");
        }
    }

    pub fn sync_browser_9c_columns(&self, key: &str, notes_dir: &str) {
        if let Err(err) = self.conn.execute(
            "UPDATE settings
             SET notes_dir = ?2
             WHERE key = ?1",
            params![key, notes_dir],
        ) {
            eprintln!("[NavIto] SQLite sync_browser_9c_columns warning: {err}");
        }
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

    pub fn save_last_closed_session(&self, urls: &[String]) -> rusqlite::Result<()> {
        let filtered: Vec<&str> = urls
            .iter()
            .map(|u| u.trim())
            .filter(|u| {
                let lower = u.to_ascii_lowercase();
                lower.starts_with("http://") || lower.starts_with("https://")
            })
            .collect();
        if filtered.is_empty() {
            self.conn.execute(
                "DELETE FROM session_state WHERE key = 'last_closed_session'",
                [],
            )?;
            return Ok(());
        }
        let json = serde_json::to_string(&filtered).unwrap_or_else(|_| "[]".to_string());
        self.conn.execute(
            "INSERT INTO session_state (key, value) VALUES ('last_closed_session', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }

    pub fn take_last_closed_session(&self) -> rusqlite::Result<Vec<String>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM session_state WHERE key = 'last_closed_session'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        self.conn.execute(
            "DELETE FROM session_state WHERE key = 'last_closed_session'",
            [],
        )?;
        let Some(json) = raw else {
            return Ok(Vec::new());
        };
        let urls: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
        Ok(urls
            .into_iter()
            .map(|u| u.trim().to_string())
            .filter(|u| {
                let lower = u.to_ascii_lowercase();
                lower.starts_with("http://") || lower.starts_with("https://")
            })
            .collect())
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
        let url: Option<String> = self
            .conn
            .query_row(
                "SELECT url FROM history WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        self.conn
            .execute("DELETE FROM history WHERE id = ?1", params![id])?;
        if let Some(url) = url {
            self.conn.execute(
                "DELETE FROM history_content_fts WHERE url = ?1",
                params![url],
            )?;
        }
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
                self.conn.execute(
                    "DELETE FROM history_content_fts WHERE CAST(visited_at AS INTEGER) >= ?1",
                    params![since],
                )?;
            }
            None => {
                self.conn.execute("DELETE FROM history", [])?;
                self.conn.execute("DELETE FROM history_content_fts", [])?;
            }
        }
        Ok(())
    }

    // --- Historial full-text privado (FTS5), Sticky Notes y Visual Scriptlets ---

    pub fn upsert_history_content(
        &mut self,
        url: &str,
        domain: &str,
        title: &str,
        body: &str,
    ) -> rusqlite::Result<bool> {
        if !is_indexable_history_url(url) {
            return Ok(false);
        }
        let normalized_url = url.trim();
        let normalized_domain = {
            let d = normalize_site_domain(domain);
            if d.is_empty() {
                normalize_site_domain(normalized_url)
            } else {
                d
            }
        };
        let collapsed_body = collapse_whitespace_and_truncate(body, MAX_HISTORY_BODY_BYTES);
        if collapsed_body.is_empty() {
            return Ok(false);
        }
        let clean_title = collapse_whitespace_and_truncate(title, 512);
        let now = unix_timestamp().to_string();

        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM history_content_fts WHERE url = ?1",
            params![normalized_url],
        )?;
        tx.execute(
            "INSERT INTO history_content_fts(url, domain, title, body, visited_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                normalized_url,
                normalized_domain,
                clean_title,
                collapsed_body,
                now
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn search_history_content_fts(
        &self,
        query: &str,
        limit: usize,
    ) -> rusqlite::Result<Vec<HistoryFtsHit>> {
        let fts_query = sanitize_fts_query(query);
        if fts_query.is_empty() {
            return Ok(Vec::new());
        }
        let clamped_limit = limit.clamp(1, 50) as i64;
        let mark_start = FTS_MARK_START.to_string();
        let mark_end = FTS_MARK_END.to_string();
        let mut stmt = self.conn.prepare(
            "SELECT url, domain, title,
                    snippet(history_content_fts, 3, ?1, ?2, '…', 18),
                    CAST(visited_at AS INTEGER)
             FROM history_content_fts
             WHERE history_content_fts MATCH ?3
             ORDER BY bm25(history_content_fts, 0.0, 1.5, 2.5, 1.0, 0.0)
             LIMIT ?4",
        )?;
        let rows = stmt.query_map(
            params![mark_start, mark_end, fts_query, clamped_limit],
            |row| {
                Ok(HistoryFtsHit {
                    url: row.get(0)?,
                    domain: row.get(1)?,
                    title: row.get(2)?,
                    snippet: row.get(3)?,
                    visited_at: row.get(4)?,
                })
            },
        )?;
        rows.collect()
    }

    pub fn get_domain_note(&self, domain: &str) -> rusqlite::Result<String> {
        let key = normalize_site_domain(domain);
        if key.is_empty() {
            return Ok(String::new());
        }
        Ok(self
            .conn
            .query_row(
                "SELECT content FROM domain_notes WHERE domain = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_default())
    }

    pub fn save_domain_note(&mut self, domain: &str, content: &str) -> rusqlite::Result<bool> {
        let key = normalize_site_domain(domain);
        if key.is_empty() {
            return Ok(false);
        }
        if content.len() > MAX_DOMAIN_NOTE_BYTES {
            return Err(rusqlite::Error::InvalidParameterName(
                "Domain note exceeds 64 KB limit".to_string(),
            ));
        }
        if content.trim().is_empty() {
            self.conn
                .execute("DELETE FROM domain_notes WHERE domain = ?1", params![key])?;
            return Ok(false);
        }
        let now = unix_timestamp();
        self.conn.execute(
            "INSERT INTO domain_notes (domain, content, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(domain) DO UPDATE SET
               content = excluded.content,
               updated_at = excluded.updated_at",
            params![key, content, now],
        )?;
        Ok(true)
    }

    pub fn list_all_domain_notes(&self) -> rusqlite::Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT domain, content FROM domain_notes ORDER BY updated_at DESC, domain ASC",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    #[cfg(test)]
    pub fn has_domain_note(&self, domain: &str) -> bool {
        let key = normalize_site_domain(domain);
        if key.is_empty() {
            return false;
        }
        self.conn
            .query_row(
                "SELECT 1 FROM domain_notes WHERE domain = ?1 LIMIT 1",
                params![key],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn get_site_scriptlets(&self, domain: &str) -> SiteScriptlets {
        let key = normalize_site_domain(domain);
        if key.is_empty() {
            return SiteScriptlets::default();
        }
        self.conn
            .query_row(
                "SELECT hide_shorts, force_dark, clean_mode, custom_css
                 FROM site_scriptlets
                 WHERE domain = ?1",
                params![key],
                |row| {
                    Ok(SiteScriptlets {
                        domain: key.clone(),
                        hide_shorts: row.get::<_, i64>(0)? != 0,
                        force_dark: row.get::<_, i64>(1)? != 0,
                        clean_mode: row.get::<_, i64>(2)? != 0,
                        custom_css: row.get(3)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
            .unwrap_or(SiteScriptlets {
                domain: key,
                ..SiteScriptlets::default()
            })
    }

    pub fn save_site_scriptlets(&mut self, config: &SiteScriptlets) -> rusqlite::Result<()> {
        let key = normalize_site_domain(&config.domain);
        if key.is_empty() {
            return Ok(());
        }
        if config.custom_css.len() > MAX_SCRIPTLET_CSS_BYTES {
            return Err(rusqlite::Error::InvalidParameterName(
                "Custom CSS exceeds 16 KB limit".to_string(),
            ));
        }
        let all_off = !config.hide_shorts
            && !config.force_dark
            && !config.clean_mode
            && config.custom_css.trim().is_empty();
        if all_off {
            self.conn.execute(
                "DELETE FROM site_scriptlets WHERE domain = ?1",
                params![key],
            )?;
            return Ok(());
        }
        let now = unix_timestamp();
        self.conn.execute(
            "INSERT INTO site_scriptlets (domain, hide_shorts, force_dark, clean_mode, custom_css, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(domain) DO UPDATE SET
               hide_shorts = excluded.hide_shorts,
               force_dark = excluded.force_dark,
               clean_mode = excluded.clean_mode,
               custom_css = excluded.custom_css,
               updated_at = excluded.updated_at",
            params![
                key,
                i64::from(config.hide_shorts),
                i64::from(config.force_dark),
                i64::from(config.clean_mode),
                config.custom_css,
                now
            ],
        )?;
        Ok(())
    }

    // --- Element Zapper (selectores CSS persistentes por dominio) ---

    pub fn add_zapped_element(&mut self, host: &str, selector: &str) -> rusqlite::Result<bool> {
        let key = normalize_site_domain(host);
        let trimmed = selector.trim();
        if key.is_empty() || !is_valid_zapper_selector(trimmed) {
            return Err(rusqlite::Error::InvalidParameterName(
                "Invalid zapper selector".to_string(),
            ));
        }
        let now = unix_timestamp();
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO zapped_elements (host, selector, created_at)
             VALUES (?1, ?2, ?3)",
            params![key, trimmed, now],
        )?;
        Ok(inserted > 0)
    }

    pub fn list_zapped_elements(&self, host: &str) -> Vec<String> {
        let key = normalize_site_domain(host);
        if key.is_empty() {
            return Vec::new();
        }
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT selector FROM zapped_elements WHERE host = ?1 ORDER BY id ASC")
        else {
            return Vec::new();
        };
        stmt.query_map(params![key], |row| row.get::<_, String>(0))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|sel| is_valid_zapper_selector(sel))
            .collect()
    }

    pub fn undo_last_zapped_element(&mut self, host: &str) -> Option<String> {
        let key = normalize_site_domain(host);
        if key.is_empty() {
            return None;
        }
        let (id, selector): (i64, String) = self
            .conn
            .query_row(
                "SELECT id, selector FROM zapped_elements WHERE host = ?1 ORDER BY id DESC LIMIT 1",
                params![key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok()?;
        self.conn
            .execute("DELETE FROM zapped_elements WHERE id = ?1", params![id])
            .ok()?;
        Some(selector)
    }

    pub fn clear_zapped_elements(&mut self, host: &str) -> usize {
        let key = normalize_site_domain(host);
        if key.is_empty() {
            return 0;
        }
        self.conn
            .execute("DELETE FROM zapped_elements WHERE host = ?1", params![key])
            .unwrap_or(0)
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

    pub fn update_encrypted_password(
        &self,
        id: i64,
        origin: &str,
        username: &str,
        nonce: &[u8],
        ciphertext: &[u8],
    ) -> rusqlite::Result<usize> {
        let now = unix_timestamp();
        self.conn.execute(
            "UPDATE passwords
             SET origin = ?1, username = ?2, password_nonce = ?3, password_ciphertext = ?4, updated_at = ?5
             WHERE id = ?6",
            params![origin, username, nonce, ciphertext, now, id],
        )
    }

    pub fn list_encrypted_passwords(&self) -> rusqlite::Result<Vec<EncryptedPasswordRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, origin, username, password_nonce, password_ciphertext, updated_at
             FROM passwords
             ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?;
        rows.collect()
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

    // --- Perfil de usuario y cuentas de correo vinculadas ---

    pub fn get_user_profile(&self) -> rusqlite::Result<UserProfileData> {
        let row = self
            .conn
            .query_row(
                "SELECT display_name, primary_email, avatar_path, ring_mode,
                        google_connected, google_is_pro, storage_used_bytes,
                        storage_limit_bytes, last_sync_at
                 FROM user_profile WHERE id = 1",
                [],
                |row| {
                    Ok(UserProfileData {
                        display_name: row.get(0)?,
                        primary_email: row.get(1)?,
                        avatar_path: row.get(2)?,
                        ring_mode: row.get(3)?,
                        google_connected: row.get::<_, i64>(4)? != 0,
                        google_is_pro: row.get::<_, i64>(5)? != 0,
                        storage_used_bytes: row.get::<_, i64>(6)?.max(0) as u64,
                        storage_limit_bytes: row.get::<_, i64>(7)?.max(0) as u64,
                        last_sync_at: row.get(8)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or_default())
    }

    pub fn update_local_profile(
        &mut self,
        display_name: &str,
        primary_email: &str,
        ring_mode: &str,
    ) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO user_profile (id, display_name, primary_email, ring_mode)
             VALUES (1, ?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
                 display_name = excluded.display_name,
                 primary_email = excluded.primary_email,
                 ring_mode = excluded.ring_mode",
            params![display_name, primary_email, ring_mode],
        )?;
        Ok(())
    }

    pub fn update_profile_avatar(&mut self, avatar_path: &str) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO user_profile (id, avatar_path)
             VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET avatar_path = excluded.avatar_path",
            params![avatar_path],
        )?;
        Ok(())
    }

    pub fn update_google_profile_status(
        &mut self,
        connected: bool,
        email: Option<&str>,
        name: Option<&str>,
        is_pro: bool,
        used_bytes: u64,
        limit_bytes: u64,
    ) -> rusqlite::Result<()> {
        self.conn
            .execute("INSERT OR IGNORE INTO user_profile (id) VALUES (1)", [])?;
        let used = used_bytes.min(i64::MAX as u64) as i64;
        let limit = limit_bytes.min(i64::MAX as u64) as i64;
        self.conn.execute(
            "UPDATE user_profile
             SET google_connected = ?1,
                 primary_email = CASE WHEN ?2 IS NOT NULL AND length(?2) > 0 THEN ?2 ELSE primary_email END,
                 display_name = CASE WHEN ?3 IS NOT NULL AND length(?3) > 0 THEN ?3 ELSE display_name END,
                 google_is_pro = ?4,
                 storage_used_bytes = ?5,
                 storage_limit_bytes = ?6
             WHERE id = 1",
            params![
                if connected { 1_i64 } else { 0_i64 },
                email,
                name,
                if is_pro { 1_i64 } else { 0_i64 },
                used,
                limit,
            ],
        )?;
        Ok(())
    }

    pub fn set_profile_last_sync(&mut self, ts: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO user_profile (id, last_sync_at)
             VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET last_sync_at = excluded.last_sync_at",
            params![ts],
        )?;
        Ok(())
    }

    pub fn list_linked_accounts(&self) -> rusqlite::Result<Vec<LinkedAccount>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, label, email, provider, google_slot, custom_url, is_primary, sort_order
             FROM linked_accounts
             ORDER BY is_primary DESC, sort_order ASC, label ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let slot_raw: Option<i64> = row.get(4)?;
            let google_slot = slot_raw.and_then(|v| u8::try_from(v).ok());
            Ok(LinkedAccount {
                id: row.get(0)?,
                label: row.get(1)?,
                email: row.get(2)?,
                provider: row.get(3)?,
                google_slot,
                custom_url: row.get(5)?,
                is_primary: row.get::<_, i64>(6)? != 0,
                sort_order: row.get(7)?,
            })
        })?;
        rows.collect()
    }

    pub fn upsert_linked_account(&mut self, account: &LinkedAccount) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        if account.is_primary {
            tx.execute("UPDATE linked_accounts SET is_primary = 0", [])?;
        }
        let slot_val: Option<i64> = account.google_slot.map(i64::from);
        tx.execute(
            "INSERT INTO linked_accounts
                (id, label, email, provider, google_slot, custom_url, is_primary, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                 label = excluded.label,
                 email = excluded.email,
                 provider = excluded.provider,
                 google_slot = excluded.google_slot,
                 custom_url = excluded.custom_url,
                 is_primary = excluded.is_primary,
                 sort_order = excluded.sort_order",
            params![
                account.id,
                account.label,
                account.email,
                account.provider,
                slot_val,
                account.custom_url,
                if account.is_primary { 1_i64 } else { 0_i64 },
                account.sort_order,
            ],
        )?;
        tx.commit()
    }

    pub fn delete_linked_account(&mut self, id: &str) -> rusqlite::Result<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM linked_accounts WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    // --- Exportación y merge no destructivo para Drive appDataFolder ---

    pub fn export_sync_snapshot(
        &self,
        settings: &BrowserSettings,
    ) -> rusqlite::Result<SyncSnapshotV1> {
        let bookmarks = self
            .list_bookmarks(5000)?
            .into_iter()
            .map(|bm| SyncBookmark {
                url: bm.url,
                title: bm.title,
                folder: bm.folder,
            })
            .collect();

        let summaries = self.list_workspace_snapshots()?;
        let mut workspace_snapshots = Vec::with_capacity(summaries.len());
        for summary in summaries {
            if let Some((name, layout_json)) = self.get_workspace_snapshot(&summary.id)? {
                workspace_snapshots.push(SyncWorkspaceSnapshot {
                    id: summary.id,
                    name,
                    layout_json,
                    tab_count: summary.tab_count,
                    created_at: summary.created_at,
                });
            }
        }

        let linked_accounts = self.list_linked_accounts()?;
        let appearance_prefs = SyncAppearancePrefs {
            theme_accent: settings.theme_accent.clone(),
            backdrop_mode: settings.backdrop_mode,
            layout_mode: settings.layout_mode,
            language: settings.language.clone(),
            density: "comfortable".to_string(),
            tab_style: "equal".to_string(),
        };

        Ok(SyncSnapshotV1 {
            version: SYNC_SNAPSHOT_VERSION,
            updated_at: unix_timestamp(),
            bookmarks,
            workspace_snapshots,
            linked_accounts,
            appearance_prefs,
        })
    }

    pub fn merge_sync_snapshot(&mut self, remote: &SyncSnapshotV1) -> rusqlite::Result<MergeStats> {
        let bm_items: Vec<(String, String, String)> = remote
            .bookmarks
            .iter()
            .filter(|b| !b.url.trim().is_empty())
            .map(|b| (b.url.clone(), b.title.clone(), b.folder.clone()))
            .collect();
        let (bookmarks_added, _) = self.add_bookmarks_batch(&bm_items)?;

        let existing_snapshot_ids: HashSet<String> = self
            .list_workspace_snapshots()?
            .into_iter()
            .map(|s| s.id)
            .collect();
        let mut snapshots_added = 0_usize;
        for snap in &remote.workspace_snapshots {
            if snap.id.trim().is_empty() || existing_snapshot_ids.contains(&snap.id) {
                continue;
            }
            if serde_json::from_str::<serde_json::Value>(&snap.layout_json).is_err() {
                continue;
            }
            let clean_name = crate::security::sanitize_snapshot_name(Some(&snap.name), 1);
            self.save_workspace_snapshot(&snap.id, &clean_name, &snap.layout_json, snap.tab_count)?;
            snapshots_added += 1;
        }

        let existing_accounts = self.list_linked_accounts()?;
        let mut existing_keys: HashSet<(String, String)> = existing_accounts
            .iter()
            .map(|a| {
                (
                    a.provider.trim().to_ascii_lowercase(),
                    a.email.trim().to_ascii_lowercase(),
                )
            })
            .collect();
        let mut existing_ids: HashSet<String> =
            existing_accounts.iter().map(|a| a.id.clone()).collect();
        let mut accounts_added = 0_usize;
        for remote_acc in &remote.linked_accounts {
            let key = (
                remote_acc.provider.trim().to_ascii_lowercase(),
                remote_acc.email.trim().to_ascii_lowercase(),
            );
            if key.0.is_empty() || key.1.is_empty() || existing_keys.contains(&key) {
                continue;
            }
            let mut candidate = remote_acc.clone();
            if candidate.id.trim().is_empty() || existing_ids.contains(&candidate.id) {
                candidate.id = format!("sync-{}-{}", key.0, existing_ids.len() + accounts_added);
            }
            candidate.is_primary = false;
            self.upsert_linked_account(&candidate)?;
            existing_keys.insert(key);
            existing_ids.insert(candidate.id);
            accounts_added += 1;
        }

        Ok(MergeStats {
            bookmarks_added,
            snapshots_added,
            accounts_added,
        })
    }
}

pub const SYNC_SNAPSHOT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBookmark {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncWorkspaceSnapshot {
    pub id: String,
    pub name: String,
    pub layout_json: String,
    pub tab_count: usize,
    #[serde(default)]
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncAppearancePrefs {
    #[serde(default)]
    pub theme_accent: String,
    #[serde(default)]
    pub backdrop_mode: BackdropMode,
    #[serde(default = "default_sync_layout_mode")]
    pub layout_mode: UiLayoutMode,
    #[serde(default = "default_sync_language")]
    pub language: String,
    #[serde(default = "default_sync_density")]
    pub density: String,
    #[serde(default = "default_sync_tab_style")]
    pub tab_style: String,
}

fn default_sync_layout_mode() -> UiLayoutMode {
    UiLayoutMode::TopBar
}

fn default_sync_language() -> String {
    "en".to_string()
}

fn default_sync_density() -> String {
    "comfortable".to_string()
}

fn default_sync_tab_style() -> String {
    "equal".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSnapshotV1 {
    pub version: u32,
    pub updated_at: i64,
    #[serde(default)]
    pub bookmarks: Vec<SyncBookmark>,
    #[serde(default)]
    pub workspace_snapshots: Vec<SyncWorkspaceSnapshot>,
    #[serde(default)]
    pub linked_accounts: Vec<LinkedAccount>,
    pub appearance_prefs: SyncAppearancePrefs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MergeStats {
    pub bookmarks_added: usize,
    pub snapshots_added: usize,
    pub accounts_added: usize,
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

pub const MAX_ZAPPER_SELECTOR_LEN: usize = 256;

pub fn is_valid_zapper_selector(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ZAPPER_SELECTOR_LEN {
        return false;
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '{' | '}' | '<' | '>' | ';'))
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("</style")
        || lower.contains("@import")
        || lower.contains("navito-zapper-overlay")
        || lower.contains("navito-zapper-badge")
        || lower.contains("navito-zapper-rules")
    {
        return false;
    }
    !matches!(
        lower.as_str(),
        "html" | "body" | ":root" | "*" | "head" | "script" | "style"
    )
}

pub fn normalize_site_domain(raw: &str) -> String {
    let mut value = raw.trim().to_ascii_lowercase();
    if value.is_empty() {
        return String::new();
    }
    if let Some((_, after_scheme)) = value.split_once("://") {
        value = after_scheme.to_string();
    }
    let authority = value.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    host.trim()
        .strip_prefix("www.")
        .unwrap_or(host.trim())
        .trim_end_matches('.')
        .to_string()
}

pub fn is_indexable_history_url(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(after) = lower.strip_prefix("https://") {
        after
    } else if let Some(after) = lower.strip_prefix("http://") {
        after
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority
        .rsplit('@')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    if host.is_empty() {
        return false;
    }
    const SENSITIVE_MARKERS: [&str; 8] = [
        "login", "signin", "auth", "checkout", "bank", "oauth", "password", "token",
    ];
    !SENSITIVE_MARKERS.iter().any(|marker| lower.contains(marker))
}

fn collapse_whitespace_and_truncate(raw: &str, max_bytes: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_bytes));
    let mut last_was_ws = true;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !last_was_ws {
                if out.len() + 1 > max_bytes {
                    break;
                }
                out.push(' ');
                last_was_ws = true;
            }
        } else {
            let need = ch.len_utf8();
            if out.len() + need > max_bytes {
                break;
            }
            out.push(ch);
            last_was_ws = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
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

        let storage = Storage {
            conn,
            db_path: None,
        };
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

    #[test]
    fn user_profile_and_linked_accounts_crud_is_idempotent() {
        let mut storage = Storage::open_in_memory().unwrap();
        storage.init().unwrap();

        let initial = storage.get_user_profile().unwrap();
        assert_eq!(initial.display_name, "NelHsito");
        assert_eq!(initial.ring_mode, "auto");
        assert!(!initial.google_connected);
        assert!(!initial.google_is_pro);

        storage
            .update_local_profile("Nel", "nel@example.com", "pro")
            .unwrap();
        storage
            .update_profile_avatar("C:\\profile\\local_avatar.png")
            .unwrap();
        storage
            .update_google_profile_status(
                true,
                Some("nel.pro@gmail.com"),
                Some("Nel Pro"),
                true,
                100_000,
                2_199_023_255_552,
            )
            .unwrap();
        storage.set_profile_last_sync(1_700_000_500).unwrap();

        let updated = storage.get_user_profile().unwrap();
        assert_eq!(updated.display_name, "Nel Pro");
        assert_eq!(updated.primary_email, "nel.pro@gmail.com");
        assert_eq!(updated.avatar_path, "C:\\profile\\local_avatar.png");
        assert_eq!(updated.ring_mode, "pro");
        assert!(updated.google_connected);
        assert!(updated.google_is_pro);
        assert_eq!(updated.storage_used_bytes, 100_000);
        assert_eq!(updated.storage_limit_bytes, 2_199_023_255_552);
        assert_eq!(updated.last_sync_at, 1_700_000_500);

        storage
            .upsert_linked_account(&LinkedAccount {
                id: "acc-1".to_string(),
                label: "Personal".to_string(),
                email: "me@gmail.com".to_string(),
                provider: "gmail".to_string(),
                google_slot: Some(0),
                custom_url: String::new(),
                is_primary: true,
                sort_order: 0,
            })
            .unwrap();
        storage
            .upsert_linked_account(&LinkedAccount {
                id: "acc-2".to_string(),
                label: "Work".to_string(),
                email: "work@company.com".to_string(),
                provider: "outlook".to_string(),
                google_slot: None,
                custom_url: String::new(),
                is_primary: true,
                sort_order: 1,
            })
            .unwrap();

        let accounts = storage.list_linked_accounts().unwrap();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].id, "acc-2");
        assert!(accounts[0].is_primary);
        assert!(!accounts[1].is_primary);

        storage.init().unwrap();
        assert_eq!(storage.list_linked_accounts().unwrap().len(), 2);
        assert!(storage.delete_linked_account("acc-1").unwrap());
        assert!(!storage.delete_linked_account("acc-1").unwrap());
        assert_eq!(storage.list_linked_accounts().unwrap().len(), 1);
    }

    #[test]
    fn sync_snapshot_export_omits_passwords_and_merges_non_destructively() {
        let mut storage = Storage::open_in_memory().unwrap();
        storage
            .save_encrypted_password("https://secret.example", "admin", &[1; 12], &[2; 16])
            .unwrap();
        storage
            .add_bookmark("https://local.example", "Local", "work")
            .unwrap();
        storage
            .save_workspace_snapshot(
                "ws-local",
                "Local WS",
                r#"{"kind":"leaf","url":"https://local.example","title":"Local"}"#,
                1,
            )
            .unwrap();
        storage
            .upsert_linked_account(&LinkedAccount {
                id: "local-1".to_string(),
                label: "Local Gmail".to_string(),
                email: "same@gmail.com".to_string(),
                provider: "gmail".to_string(),
                google_slot: Some(0),
                custom_url: String::new(),
                is_primary: true,
                sort_order: 0,
            })
            .unwrap();

        let settings = BrowserSettings::default();
        let exported = storage.export_sync_snapshot(&settings).unwrap();
        let exported_json = serde_json::to_string(&exported).unwrap();
        assert_eq!(exported.version, SYNC_SNAPSHOT_VERSION);
        assert!(!exported_json.contains("password"));
        assert!(!exported_json.contains("secret.example"));
        assert!(!exported_json.contains("access_token"));
        assert!(!exported_json.contains("refresh_token"));

        let remote = SyncSnapshotV1 {
            version: 1,
            updated_at: 1_700_000_000,
            bookmarks: vec![
                SyncBookmark {
                    url: "https://local.example".to_string(),
                    title: "Overwrite Attempt".to_string(),
                    folder: "remote".to_string(),
                },
                SyncBookmark {
                    url: "https://remote.example".to_string(),
                    title: "Remote BM".to_string(),
                    folder: "sync".to_string(),
                },
            ],
            workspace_snapshots: vec![
                SyncWorkspaceSnapshot {
                    id: "ws-local".to_string(),
                    name: "Remote Overwrite".to_string(),
                    layout_json: r#"{"kind":"leaf","url":"https://evil.example","title":"X"}"#
                        .to_string(),
                    tab_count: 1,
                    created_at: 100,
                },
                SyncWorkspaceSnapshot {
                    id: "ws-remote".to_string(),
                    name: "Remote WS".to_string(),
                    layout_json: r#"{"kind":"leaf","url":"https://remote.example","title":"R"}"#
                        .to_string(),
                    tab_count: 1,
                    created_at: 200,
                },
                SyncWorkspaceSnapshot {
                    id: "ws-bad".to_string(),
                    name: "Bad JSON".to_string(),
                    layout_json: "{not-json".to_string(),
                    tab_count: 1,
                    created_at: 201,
                },
            ],
            linked_accounts: vec![
                LinkedAccount {
                    id: "remote-dup".to_string(),
                    label: "Should Not Overwrite".to_string(),
                    email: "SAME@gmail.com".to_string(),
                    provider: "GMAIL".to_string(),
                    google_slot: Some(3),
                    custom_url: String::new(),
                    is_primary: true,
                    sort_order: 9,
                },
                LinkedAccount {
                    id: "local-1".to_string(),
                    label: "Second Inbox".to_string(),
                    email: "second@proton.me".to_string(),
                    provider: "proton".to_string(),
                    google_slot: None,
                    custom_url: String::new(),
                    is_primary: true,
                    sort_order: 2,
                },
            ],
            appearance_prefs: exported.appearance_prefs.clone(),
        };

        let stats = storage.merge_sync_snapshot(&remote).unwrap();
        assert_eq!(stats.bookmarks_added, 1);
        assert_eq!(stats.snapshots_added, 1);
        assert_eq!(stats.accounts_added, 1);

        let local_ws = storage.get_workspace_snapshot("ws-local").unwrap().unwrap();
        assert_eq!(local_ws.0, "Local WS");
        assert!(storage.get_workspace_snapshot("ws-remote").unwrap().is_some());
        assert!(storage.get_workspace_snapshot("ws-bad").unwrap().is_none());

        let accounts = storage.list_linked_accounts().unwrap();
        assert_eq!(accounts.len(), 2);
        let gmail = accounts.iter().find(|a| a.provider == "gmail").unwrap();
        assert_eq!(gmail.label, "Local Gmail");
        assert!(gmail.is_primary);
        let proton = accounts.iter().find(|a| a.provider == "proton").unwrap();
        assert!(!proton.is_primary);
        assert_ne!(proton.id, "local-1");
    }

    #[test]
    fn indexes_searches_and_purges_history_content_fts() {
        let mut storage = Storage::open_in_memory().unwrap();
        storage
            .record_visit("https://docs.example.com/guide", "Guide Title")
            .unwrap();
        let inserted = storage
            .upsert_history_content(
                "https://docs.example.com/guide",
                "www.docs.example.com",
                "Guide Title",
                "Learn   how   supercalifragilistic   memory   safety   works   in   Rust.",
            )
            .unwrap();
        assert!(inserted);

        // Search by word present only in body
        let hits = storage
            .search_history_content_fts("supercalifragilistic", 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "https://docs.example.com/guide");
        assert_eq!(hits[0].domain, "docs.example.com");
        assert!(hits[0].snippet.contains(FTS_MARK_START));
        assert!(hits[0].snippet.contains(FTS_MARK_END));

        // Special FTS5 operators must not error
        let special = storage
            .search_history_content_fts("\"supercal*\" -bar: (safety)", 10)
            .unwrap();
        assert!(special.is_empty());
        let special_match = storage
            .search_history_content_fts("\"supercal*\" (safety):", 10)
            .unwrap();
        assert_eq!(special_match.len(), 1);
        assert!(
            storage
                .search_history_content_fts("\"\" * - :", 10)
                .unwrap()
                .is_empty()
        );

        // Delete by history item id also purges FTS5 row
        let id = storage.get_history(None, 10).unwrap()[0].id;
        storage.delete_history_item(id).unwrap();
        assert!(
            storage
                .search_history_content_fts("supercalifragilistic", 10)
                .unwrap()
                .is_empty()
        );

        // Full purge via clear_history(AllTime)
        storage
            .upsert_history_content(
                "https://example.org/post",
                "example.org",
                "Post",
                "Unique ephemeraltoken phrase inside article body.",
            )
            .unwrap();
        assert_eq!(
            storage
                .search_history_content_fts("ephemeraltoken", 10)
                .unwrap()
                .len(),
            1
        );
        storage.clear_history(ClearRange::AllTime).unwrap();
        assert!(
            storage
                .search_history_content_fts("ephemeraltoken", 10)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn filters_sensitive_and_non_http_urls_from_fts() {
        assert!(is_indexable_history_url("https://rust-lang.org/learn"));
        assert!(is_indexable_history_url("http://example.com/article"));
        assert!(!is_indexable_history_url("app://settings"));
        assert!(!is_indexable_history_url("about:blank"));
        assert!(!is_indexable_history_url("file:///C:/secret.txt"));
        assert!(!is_indexable_history_url("javascript:alert(1)"));
        assert!(!is_indexable_history_url("data:text/html,hi"));
        assert!(!is_indexable_history_url("https://example.com/login"));
        assert!(!is_indexable_history_url("https://accounts.example.com/oauth?code=1"));
        assert!(!is_indexable_history_url("https://mybank.example.com/home"));
        assert!(!is_indexable_history_url("https://shop.example.com/checkout"));
        assert!(!is_indexable_history_url("https://example.com/?token=abc"));

        let mut storage = Storage::open_in_memory().unwrap();
        assert!(
            !storage
                .upsert_history_content(
                    "https://example.com/login",
                    "example.com",
                    "Sign In",
                    "secretpassword"
                )
                .unwrap()
        );
        assert!(
            !storage
                .upsert_history_content("app://settings", "settings", "Settings", "vault")
                .unwrap()
        );
    }

    #[test]
    fn zapped_elements_crud_and_validation() {
        let mut storage = Storage::open_in_memory().unwrap();
        assert!(storage.list_zapped_elements("example.com").is_empty());

        assert!(
            storage
                .add_zapped_element("https://www.example.com/page", ".cookie-banner")
                .unwrap()
        );
        assert!(
            !storage
                .add_zapped_element("example.com", ".cookie-banner")
                .unwrap()
        );
        assert!(
            storage
                .add_zapped_element("example.com", "#signup-modal")
                .unwrap()
        );

        let list = storage.list_zapped_elements("example.com");
        assert_eq!(list, vec![".cookie-banner", "#signup-modal"]);

        assert_eq!(
            storage.undo_last_zapped_element("example.com").as_deref(),
            Some("#signup-modal")
        );
        assert_eq!(
            storage.list_zapped_elements("example.com"),
            vec![".cookie-banner"]
        );

        assert_eq!(storage.clear_zapped_elements("example.com"), 1);
        assert!(storage.list_zapped_elements("example.com").is_empty());
        assert!(storage.undo_last_zapped_element("example.com").is_none());

        for bad in [
            "",
            "   ",
            "html",
            "BODY",
            ":root",
            "*",
            "div { display: none; }",
            "div</style><script>",
            "#navito-zapper-overlay",
        ] {
            assert!(
                storage.add_zapped_element("example.com", bad).is_err(),
                "expected rejection for selector: {bad}"
            );
        }
        assert!(
            storage
                .add_zapped_element("example.com", &".a".repeat(200))
                .is_err()
        );
    }

    #[test]
    fn domain_notes_and_site_scriptlets_crud_and_delete_when_empty() {
        let mut storage = Storage::open_in_memory().unwrap();

        assert!(!storage.has_domain_note("www.github.com"));
        assert!(
            storage
                .save_domain_note("WWW.GitHub.com", "Review PR #12")
                .unwrap()
        );
        assert!(storage.has_domain_note("github.com"));
        assert_eq!(storage.get_domain_note("github.com").unwrap(), "Review PR #12");

        // Clearing removes the row
        assert!(!storage.save_domain_note("github.com", "   \n ").unwrap());
        assert!(!storage.has_domain_note("github.com"));
        assert_eq!(storage.get_domain_note("github.com").unwrap(), "");

        // Size limit check
        let huge_note = "x".repeat(MAX_DOMAIN_NOTE_BYTES + 1);
        assert!(storage.save_domain_note("github.com", &huge_note).is_err());

        // Site scriptlets CRUD
        let default_cfg = storage.get_site_scriptlets("www.youtube.com");
        assert_eq!(default_cfg.domain, "youtube.com");
        assert!(!default_cfg.hide_shorts);

        let active_cfg = SiteScriptlets {
            domain: "WWW.YouTube.com".to_string(),
            hide_shorts: true,
            force_dark: false,
            clean_mode: true,
            custom_css: "body { background: #000; }".to_string(),
        };
        storage.save_site_scriptlets(&active_cfg).unwrap();
        let loaded = storage.get_site_scriptlets("youtube.com");
        assert!(loaded.hide_shorts);
        assert!(!loaded.force_dark);
        assert!(loaded.clean_mode);
        assert_eq!(loaded.custom_css, "body { background: #000; }");

        // Clearing all flags + css deletes row
        storage
            .save_site_scriptlets(&SiteScriptlets {
                domain: "youtube.com".to_string(),
                hide_shorts: false,
                force_dark: false,
                clean_mode: false,
                custom_css: "   ".to_string(),
            })
            .unwrap();
        let after = storage.get_site_scriptlets("youtube.com");
        assert!(!after.hide_shorts && !after.clean_mode && after.custom_css.is_empty());

        let huge_css = "a".repeat(MAX_SCRIPTLET_CSS_BYTES + 1);
        assert!(
            storage
                .save_site_scriptlets(&SiteScriptlets {
                    domain: "youtube.com".to_string(),
                    hide_shorts: false,
                    force_dark: false,
                    clean_mode: false,
                    custom_css: huge_css,
                })
                .is_err()
        );
    }

    #[test]
    fn saves_filters_and_consumes_last_closed_session_once() {
        let storage = Storage::open_in_memory().unwrap();
        assert!(storage.take_last_closed_session().unwrap().is_empty());

        let mixed = vec![
            "app://newtab".to_string(),
            "https://example.com/a".to_string(),
            "javascript:alert(1)".to_string(),
            "http://docs.rs/".to_string(),
            "file:///C:/secret.txt".to_string(),
        ];
        storage.save_last_closed_session(&mixed).unwrap();

        let restored = storage.take_last_closed_session().unwrap();
        assert_eq!(
            restored,
            vec!["https://example.com/a".to_string(), "http://docs.rs/".to_string()]
        );
        assert!(storage.take_last_closed_session().unwrap().is_empty());

        storage
            .save_last_closed_session(&["https://keep.example".to_string()])
            .unwrap();
        storage
            .save_last_closed_session(&["app://settings".to_string()])
            .unwrap();
        assert!(storage.take_last_closed_session().unwrap().is_empty());
    }
}
