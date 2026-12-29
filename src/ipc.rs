// --- Identificadores y tipos compartidos ---

use serde::{Deserialize, Serialize};
use tao::window::WindowId;

pub type TabId = u64;
pub type DownloadId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebViewSource {
    ChromeUi,
    AddonsPanel,
    Tab(TabId),
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    Ipc {
        source: WebViewSource,
        message: String,
    },
    ChromeReady,
    TabUrlChanged {
        tab_id: TabId,
        url: String,
        finished: bool,
    },
    TabUrlUpdated {
        tab_id: TabId,
        url: String,
        can_go_back: bool,
        can_go_forward: bool,
    },
    TabTitleChanged {
        tab_id: TabId,
        title: String,
    },
    TabFaviconUpdated {
        tab_id: TabId,
        favicon: String,
    },
    AddonFetched {
        addon: AddonMetadata,
        content: String,
    },
    AddonError {
        source_url: String,
        error: String,
    },
    CrxInstalled {
        id: String,
        path: String,
    },
    ResourceBlocked {
        tab_id: TabId,
        domain: String,
        blocked_count: u64,
    },
    AdblockListsUpdated {
        ok: bool,
        rules_count: usize,
        error: Option<String>,
    },
    OpenUrlInTab {
        url: String,
        focus: bool,
    },
    FullscreenChanged {
        fullscreen: bool,
    },
    TabZoomFactorChanged {
        window_id: WindowId,
        tab_id: TabId,
        factor: f64,
    },
    IncognitoRevealTab {
        window_id: WindowId,
        tab_id: TabId,
    },
    DownloadStarted {
        id: DownloadId,
        url: String,
        path: String,
    },
    DownloadProgress {
        url: String,
        received_bytes: u64,
        total_bytes: Option<u64>,
        state: DownloadProgressState,
    },
    DownloadCompleted {
        id: DownloadId,
        path: Option<String>,
        success: bool,
    },
    PermissionRequested {
        request_id: u64,
        origin: String,
        kind: PermissionKind,
    },
    TabAudioChanged {
        tab_id: TabId,
        is_playing: bool,
        is_muted: bool,
    },
    TabFocused {
        window_id: WindowId,
        tab_id: TabId,
    },
    SetSplitRatio {
        window_id: WindowId,
        split_id: u64,
        ratio: f32,
        commit: bool,
    },
    SplitDragGuide {
        window_id: WindowId,
        rect: Option<crate::settings::PhysRect>,
    },
    BackgroundFilePicked {
        path: String,
    },
    FileManagerPicked {
        path: String,
    },
    NotesDirPicked {
        path: String,
    },
    NotesListReady {
        dir: String,
        items: Vec<NoteFileSummary>,
        select_name: Option<String>,
        error: Option<String>,
    },
    NoteFileLoaded {
        name: String,
        content: String,
        error: Option<String>,
    },
    NoteFileSaved {
        name: String,
        ok: bool,
        error: Option<String>,
        refresh_list: bool,
    },
    NoteFileDeleted {
        name: String,
        error: Option<String>,
    },
    BookmarksImportParsed {
        result: Result<crate::importer::BookmarkParseResult, String>,
    },
    PasswordsImportParsed {
        result: Result<crate::importer::PasswordParseResult, String>,
    },
    ImportCancelled {
        kind: String,
    },
    BrowsingDataCleared {
        ok: bool,
        error: Option<String>,
    },
    ShortcutTriggered {
        window_id: WindowId,
        action: crate::shortcuts::ShortcutAction,
    },
    WindowDragEnded {
        window_id: WindowId,
    },
    BeginNativeDrag {
        window_id: WindowId,
    },
    DetachedIpc {
        window_id: WindowId,
        source: WebViewSource,
        message: String,
    },
    DetachedReady {
        window_id: WindowId,
    },
    DetachedUrlChanged {
        window_id: WindowId,
        tab_id: TabId,
        url: String,
        finished: bool,
    },
    DetachedTabUrlUpdated {
        window_id: WindowId,
        tab_id: TabId,
        url: String,
        can_go_back: bool,
        can_go_forward: bool,
    },
    DetachedTitleChanged {
        window_id: WindowId,
        tab_id: TabId,
        title: String,
    },
    DetachedTabFaviconUpdated {
        window_id: WindowId,
        tab_id: TabId,
        favicon: String,
    },
    DetachedOpenUrlInTab {
        window_id: WindowId,
        url: String,
        focus: bool,
    },
    ScheduleRecalculateBounds {
        window_id: WindowId,
    },
    ReconcileLayout {
        window_id: WindowId,
        attempt: u8,
        dpi_event: bool,
    },
    ExternalOpen {
        url: Option<String>,
    },
    RedirectToUrl {
        tab_id: TabId,
        url: String,
    },
    HttpFallbackCheckResult {
        tab_id: TabId,
        original_url: String,
        upgraded_url: String,
        host: String,
        https_ok: bool,
    },
    McpRequest {
        request: crate::mcp::McpCommand,
        response: std::sync::mpsc::Sender<crate::mcp::McpReply>,
    },
    UpdateStatusChanged {
        state: String,
        current_version: String,
        latest_version: Option<String>,
        release_notes: Option<String>,
        error: Option<String>,
        staged_path: Option<std::path::PathBuf>,
        downloaded_bytes: Option<u64>,
        total_bytes: Option<u64>,
        percent: Option<u8>,
        log_path: Option<String>,
    },
    AutoHibernateTick,
    ReaderModeResult {
        tab_id: TabId,
        active: bool,
    },
    PopupCreated {
        hwnd: isize,
        parent_hwnd: isize,
        url: String,
        title: String,
    },
    PopupUpdated {
        hwnd: isize,
        url: Option<String>,
        title: Option<String>,
    },
    PopupCloseRequested {
        hwnd: isize,
    },
    PopupClosed {
        hwnd: isize,
    },
    PeekCloseRequested {
        window_id: WindowId,
    },
    ScreenshotCaptured {
        window_id: WindowId,
        result: Result<crate::screenshot::CapturedScreenshot, String>,
    },
    ScreenshotSaved {
        window_id: WindowId,
        result: Result<String, String>,
    },
    ScreenshotSaveCancelled {
        window_id: WindowId,
    },
    GoogleAuthCompleted {
        result: Result<crate::google_sync::GoogleAuthSuccess, String>,
    },
    GoogleAuthOpenUrl {
        url: String,
    },
    GoogleSyncCompleted {
        result: Result<crate::google_sync::GoogleSyncOutcome, String>,
        silent: bool,
    },
    AutoSyncTick {
        generation: u64,
    },
    PasswordsCsvSaved {
        source: WebViewSource,
        window_id: Option<WindowId>,
        result: Result<(usize, usize), String>,
    },
    PasswordsCsvSaveCancelled {
        source: WebViewSource,
        window_id: Option<WindowId>,
    },
    BookmarksHtmlSaved {
        result: Result<usize, String>,
    },
    BookmarksHtmlSaveCancelled,
    LocalAvatarPicked {
        result: Result<String, String>,
    },
    OsAuthResult {
        request_id: u64,
        outcome: crate::auth::OsAuthOutcome,
    },
    HistoryContentCaptured {
        url: String,
        domain: String,
        title: String,
        body: String,
    },
    LocalAiModels {
        ok: bool,
        models: Vec<String>,
        error: Option<String>,
    },
    LocalAiReply {
        request_id: u64,
        ok: bool,
        reply: String,
        error: Option<String>,
    },
    LocalAiContextCaptured {
        request_id: u64,
        prompt: String,
        context: String,
    },
}

// --- Modelos serializables ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserProfileData {
    pub display_name: String,
    pub primary_email: String,
    pub avatar_path: String,
    pub ring_mode: String,
    pub google_connected: bool,
    pub google_is_pro: bool,
    pub storage_used_bytes: u64,
    pub storage_limit_bytes: u64,
    pub last_sync_at: i64,
}

impl Default for UserProfileData {
    fn default() -> Self {
        Self {
            display_name: "NelHsito".to_string(),
            primary_email: String::new(),
            avatar_path: String::new(),
            ring_mode: "auto".to_string(),
            google_connected: false,
            google_is_pro: false,
            storage_used_bytes: 0,
            storage_limit_bytes: 0,
            last_sync_at: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedAccount {
    pub id: String,
    pub label: String,
    pub email: String,
    pub provider: String,
    #[serde(default)]
    pub google_slot: Option<u8>,
    #[serde(default)]
    pub custom_url: String,
    #[serde(default)]
    pub is_primary: bool,
    #[serde(default)]
    pub sort_order: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GoogleSyncState {
    pub configured: bool,
    #[serde(default)]
    pub config_source: String,
    pub connected: bool,
    pub syncing: bool,
    pub is_pro: bool,
    pub storage_used_bytes: u64,
    pub storage_limit_bytes: u64,
    pub last_sync_at: i64,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SyncResultSummary {
    pub bookmarks_added: usize,
    pub snapshots_added: usize,
    pub accounts_added: usize,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OverlayRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSnapshotSummary {
    pub id: String,
    pub name: String,
    pub tab_count: usize,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TiledPaneInfo {
    pub tab_id: TabId,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub header_height: f64,
    pub title: String,
    pub domain: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabInfo {
    pub id: TabId,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub favicon: String,
    pub is_transparent: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    #[serde(default)]
    pub is_playing_audio: bool,
    #[serde(default)]
    pub is_muted: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub hibernated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookmarkItem {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub folder: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnsafeExceptionKind {
    Http,
    InvalidCert,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityExceptionEntry {
    pub host: String,
    pub allow_http: bool,
    pub allow_invalid_cert: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TabResourceStatus {
    Active,
    Background,
    Hibernated,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProcessMetric {
    pub pid: u32,
    pub name: String,
    pub role: String,
    pub ram_mb: f64,
    pub cpu_pct: f64,
    pub is_self: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabResourceInfo {
    pub tab_id: TabId,
    pub title: String,
    pub url: String,
    pub status: TabResourceStatus,
    pub is_playing_audio: bool,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SearchSource {
    History,
    Bookmark,
    Shortcut,
    WebSuggestion,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub source: SearchSource,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shortcut {
    pub id: String,
    pub title: String,
    pub url: String,
    pub icon: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AddonKind {
    UserScript,
    UserStyle,
    Crx,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonMetadata {
    pub id: String,
    pub kind: AddonKind,
    pub name: String,
    pub version: String,
    pub description: String,
    pub match_patterns: Vec<String>,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledAddon {
    pub id: String,
    pub kind: AddonKind,
    pub name: String,
    pub version: String,
    pub description: String,
    pub match_patterns: Vec<String>,
    pub source_url: String,
    pub file_path: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    InProgress,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum DownloadProgressState {
    InProgress,
    Completed,
    Interrupted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadInfo {
    pub id: DownloadId,
    pub name: String,
    pub path: String,
    pub url: String,
    pub status: DownloadStatus,
    #[serde(default)]
    pub received_bytes: u64,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    #[serde(default)]
    pub started_at: i64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    Microphone,
    Camera,
    Notifications,
    ClipboardRead,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    Allow,
    Deny,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiLayoutMode {
    TopBar,
    SidebarLeft,
    CompactTop,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundMode {
    Acrylic,
    Transparent,
    Solid,
    Gradient,
    Image,
    Video,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BackdropMode {
    Solid,
    #[default]
    FrostedAcrylic,
    PureTransparent,
}

impl BackdropMode {
    #[allow(dead_code)]
    pub fn as_css_attr(self) -> &'static str {
        match self {
            BackdropMode::Solid => "solid",
            BackdropMode::FrostedAcrylic => "acrylic",
            BackdropMode::PureTransparent => "transparent",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BrowserSettings {
    pub layout_mode: UiLayoutMode,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    pub accent_color: String,
    pub surface_color: String,
    pub glass_opacity: f64,
    pub glass_blur_px: u32,
    pub newtab_bg_type: BackgroundMode,
    pub newtab_bg_value: String,
    #[serde(default = "default_true")]
    pub enable_tab_detach: bool,
    #[serde(default = "default_true")]
    pub enable_tiling: bool,
    #[serde(default = "default_tiling_gap")]
    pub tiling_gap_px: u32,
    #[serde(default)]
    pub show_bookmarks_bar: bool,
    #[serde(default = "default_true")]
    pub block_local_network_scan: bool,
    #[serde(default = "default_true")]
    pub https_only_mode: bool,
    #[serde(default = "default_true")]
    pub webrtc_ip_protection: bool,
    #[serde(default)]
    pub smartscreen_enabled: bool,
    #[serde(default = "default_true")]
    pub hardware_acceleration: bool,
    #[serde(default = "default_search_engine")]
    pub search_engine: String,
    #[serde(default)]
    pub custom_search_url: String,
    #[serde(default = "default_startup_behavior")]
    pub startup_behavior: String,
    #[serde(default)]
    pub file_manager_path: Option<String>,
    #[serde(default)]
    pub mcp_enabled: bool,
    #[serde(default)]
    pub mcp_allow_interactions: bool,
    #[serde(default = "default_mcp_port")]
    pub mcp_port: u16,
    #[serde(default)]
    pub ai_enabled: bool,
    #[serde(default = "default_ai_provider")]
    pub ai_provider: String,
    #[serde(default = "default_ai_endpoint")]
    pub ai_endpoint: String,
    #[serde(default)]
    pub ai_model: String,
    #[serde(default)]
    pub vertical_tabs: bool,
    #[serde(default)]
    pub vertical_tabs_collapsed: bool,
    #[serde(default)]
    pub notes_dir: Option<String>,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub onboarding_completed: bool,
    #[serde(default = "default_true")]
    pub transparent_mode: bool,
    #[serde(default)]
    pub backdrop_mode: BackdropMode,
    #[serde(default = "default_theme_accent")]
    pub theme_accent: String,
    #[serde(default = "default_startup_mode")]
    pub startup_mode: String,
    #[serde(default)]
    pub eco_mode: bool,
    #[serde(default = "default_auto_hibernate_minutes")]
    pub auto_hibernate_minutes: u32,
    #[serde(default = "default_true")]
    pub require_os_auth_for_passwords: bool,
    #[serde(default = "default_true")]
    pub index_page_content_fts: bool,
}

fn default_auto_hibernate_minutes() -> u32 {
    15
}

fn default_language() -> String {
    "en".to_string()
}

fn default_theme_accent() -> String {
    "#6c5ce7".to_string()
}

fn default_startup_mode() -> String {
    "newtab".to_string()
}

fn default_search_engine() -> String {
    "google".to_string()
}

fn default_startup_behavior() -> String {
    "new_tab".to_string()
}

fn default_ai_provider() -> String {
    "ollama".to_string()
}

fn default_ai_endpoint() -> String {
    "http://127.0.0.1:11434".to_string()
}

fn default_tiling_gap() -> u32 {
    4
}

fn default_mcp_port() -> u16 {
    crate::mcp::DEFAULT_MCP_PORT
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            layout_mode: UiLayoutMode::TopBar,
            sidebar_collapsed: false,
            accent_color: "#6c5ce7".to_string(),
            surface_color: "#151821".to_string(),
            glass_opacity: 0.80,
            glass_blur_px: 20,
            newtab_bg_type: BackgroundMode::Acrylic,
            newtab_bg_value: String::new(),
            enable_tab_detach: true,
            enable_tiling: true,
            tiling_gap_px: 0,
            show_bookmarks_bar: false,
            block_local_network_scan: true,
            https_only_mode: true,
            webrtc_ip_protection: true,
            smartscreen_enabled: false,
            hardware_acceleration: true,
            search_engine: default_search_engine(),
            custom_search_url: String::new(),
            startup_behavior: default_startup_behavior(),
            file_manager_path: None,
            mcp_enabled: false,
            mcp_allow_interactions: false,
            mcp_port: default_mcp_port(),
            ai_enabled: false,
            ai_provider: default_ai_provider(),
            ai_endpoint: default_ai_endpoint(),
            ai_model: String::new(),
            vertical_tabs: false,
            vertical_tabs_collapsed: false,
            notes_dir: None,
            auto_check_updates: true,
            language: default_language(),
            onboarding_completed: false,
            transparent_mode: true,
            backdrop_mode: BackdropMode::FrostedAcrylic,
            theme_accent: default_theme_accent(),
            startup_mode: default_startup_mode(),
            eco_mode: false,
            auto_hibernate_minutes: default_auto_hibernate_minutes(),
            require_os_auth_for_passwords: true,
            index_page_content_fts: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DockZone {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub visit_count: i64,
    pub last_visit: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryFtsHit {
    pub url: String,
    pub domain: String,
    pub title: String,
    pub snippet: String,
    pub visited_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SiteScriptlets {
    pub domain: String,
    #[serde(default)]
    pub hide_shorts: bool,
    #[serde(default)]
    pub force_dark: bool,
    #[serde(default)]
    pub clean_mode: bool,
    #[serde(default)]
    pub custom_css: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClearRange {
    LastHour,
    Last24Hours,
    Last7Days,
    AllTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordSummary {
    pub id: i64,
    pub origin: String,
    pub username: String,
    pub updated_at: i64,
}

// --- Comandos UI -> Rust ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
#[allow(clippy::large_enum_variant)]
pub enum UiCommand {
    NewTab {
        #[serde(default)]
        url: Option<String>,
    },
    SwitchTab {
        id: TabId,
    },
    CloseTab {
        id: TabId,
    },
    Navigate {
        url: String,
    },
    Back,
    Forward,
    Reload,
    HardReload,
    StopLoading,
    WindowMinimize,
    WindowMaximize,
    WindowClose,
    WindowDrag,
    SearchQuery {
        query: String,
    },
    GetShortcuts,
    SaveShortcuts {
        shortcuts: Vec<Shortcut>,
    },
    ConfirmInstallAddon {
        id: String,
    },
    CancelInstallAddon {
        id: String,
    },
    ToggleAdblock {
        #[serde(default)]
        enabled: Option<bool>,
    },
    SetGmValue {
        addon_id: String,
        key: String,
        value: String,
    },
    InstallCrx {
        id: String,
    },
    ToggleAddonsPanel,
    ToggleShieldsPanel,
    CloseAddonsPanel {
        #[serde(default)]
        blur: bool,
    },
    GetAddons,
    ToggleAddon {
        id: String,
        enabled: bool,
    },
    DeleteAddon {
        id: String,
    },
    ToggleAdblockGlobal,
    ToggleAdblockSite {
        domain: String,
    },
    StartElementZapper,
    SaveZappedElement {
        selector: String,
    },
    CancelElementZapper,
    UndoLastZappedElement {
        host: String,
    },
    ClearZappedElements {
        host: String,
    },
    ToggleAdblockWhitelist {
        domain: String,
    },
    GetAdblockStatus {
        #[serde(default)]
        domain: String,
    },
    SetAdblockMode {
        mode: String,
    },
    CopyCleanUrl,
    UpdateAdblockLists,
    OpenDownloadedFile {
        id: DownloadId,
    },
    ConfirmOpenDownloadedFile {
        id: DownloadId,
    },
    ShowDownloadInFolder {
        id: DownloadId,
    },
    ToggleDownloadsPanel {
        #[serde(default)]
        anchor_x: Option<f64>,
        #[serde(default)]
        anchor_right: Option<f64>,
        #[serde(default)]
        anchor_bottom: Option<f64>,
    },
    SetDownloadsPanelHeight {
        height: f64,
    },
    OpenDownloadsPage,
    GetDownloads,
    ClearDownloads,
    OpenDownloadsFolder,
    UiReady {
        #[serde(default)]
        surface: Option<String>,
    },
    RespondPermission {
        request_id: u64,
        allow: bool,
        remember: bool,
    },
    SetZoom {
        delta: f64,
    },
    ResetZoom,
    FindInPage {
        query: String,
        #[serde(default = "default_true")]
        forward: bool,
    },
    ClearFind,
    ToggleTabMute {
        tab_id: TabId,
    },
    OpenSettings,
    GetSettings,
    UpdateSettings {
        settings: BrowserSettings,
    },
    SetBackdropMode {
        mode: BackdropMode,
    },
    PickBackgroundFile,
    PickFileManager,
    GetHistory {
        #[serde(default)]
        query: Option<String>,
        #[serde(default = "default_history_limit")]
        limit: usize,
    },
    DeleteHistoryItem {
        id: i64,
    },
    ClearHistory {
        range: ClearRange,
    },
    ClearBrowsingData {
        cache: bool,
        cookies: bool,
        history: bool,
    },
    ListPasswords,
    RevealPassword {
        id: i64,
    },
    SavePassword {
        origin: String,
        username: String,
        password: String,
    },
    UpdatePassword {
        id: i64,
        origin: String,
        username: String,
        password: String,
    },
    DeletePassword {
        id: i64,
    },
    ExportPasswordsCsv,
    CleanPasswordVault,
    AutofillPassword {
        origin: String,
        username: String,
    },
    ReopenClosedTab,
    Shortcut {
        action: String,
        #[serde(default)]
        index: Option<usize>,
    },
    SplitTab {
        direction: crate::tabs::SplitDir,
    },
    ExitSplit,
    SetSplitRatio {
        split_id: u64,
        ratio: f32,
    },
    ReorderTab {
        tab_id: TabId,
        new_index: usize,
    },
    DetachTab {
        tab_id: TabId,
        #[serde(default)]
        screen_x: f64,
        #[serde(default)]
        screen_y: f64,
    },
    UntileTab {
        tab_id: TabId,
    },
    MoveTabToNewWindow {
        tab_id: TabId,
    },
    StartSingleTabDrag,
    TileAttachTab {
        tab_id: TabId,
        zone: DockZone,
    },
    SwapTiledPanes {
        source_tab_id: TabId,
        target_tab_id: TabId,
    },
    PaneDragMove {
        tab_id: TabId,
        screen_x: f64,
        screen_y: f64,
    },
    PaneDragEnd {
        tab_id: TabId,
        screen_x: f64,
        screen_y: f64,
    },
    PaneDragCancel {
        tab_id: TabId,
    },
    TabDragMove {
        tab_id: TabId,
        screen_x: f64,
        screen_y: f64,
    },
    TabDragEnd {
        tab_id: TabId,
        screen_x: f64,
        screen_y: f64,
    },
    TileGrid2x2,
    NewIncognitoWindow,
    ToggleDevTools,
    ToggleAlwaysOnTop,
    TogglePinTab {
        tab_id: TabId,
    },
    ToggleBookmarksBar,
    ToggleVerticalTabsCollapsed,
    ToggleBookmarkCurrent,
    GetBookmarks,
    ImportChromeBookmarks,
    ImportBookmarksHtml,
    ExportBookmarksHtml,
    ImportPasswordsCsv,
    StartDownloadDrag {
        download_id: DownloadId,
    },
    OmniboxAutocomplete {
        prefix: String,
    },
    OpenResourceMonitor,
    GetResourceStats,
    ToggleEcoMode,
    TerminateProcess {
        pid: u32,
    },
    HibernateTab {
        tab_id: TabId,
    },
    HibernateAllInactive,
    AllowUnsafeHost {
        host: String,
        target_url: String,
        kind: UnsafeExceptionKind,
        remember: bool,
    },
    ListSecurityExceptions,
    RevokeSecurityException {
        host: String,
    },
    RunDisplayAudit,
    GetMcpStatus,
    RegenerateMcpToken,
    SetMcpEnabled {
        enabled: bool,
    },
    ToggleMcpPanelAuth,
    SetLocalAiDrawerOpen {
        open: bool,
    },
    LocalAiListModels {
        provider: String,
        endpoint: String,
    },
    LocalAiChat {
        request_id: u64,
        prompt: String,
        #[serde(default)]
        include_page_context: bool,
        #[serde(default)]
        include_selection: bool,
    },
    CheckForUpdates,
    ApplyUpdateAndRestart,
    RestorePreviousSession,
    DismissSessionRestore,
    CompleteOnboarding {
        language: String,
        transparent_mode: bool,
        theme_accent: String,
        startup_mode: String,
    },
    OpenDefaultBrowserSettings,
    OpenWindowsTransparencySettings,
    SetChromeOverlayRects {
        rects: Vec<OverlayRect>,
    },
    ToggleReaderMode,
    ExitReaderMode {
        token: String,
    },
    NewWindow,
    ListWorkspaceSnapshots,
    SaveWorkspaceSnapshot {
        #[serde(default)]
        name: Option<String>,
    },
    RestoreWorkspaceSnapshot {
        id: String,
    },
    DeleteWorkspaceSnapshot {
        id: String,
    },
    FocusActiveTab,
    OpenPeek {
        url: String,
    },
    ClosePeek,
    PromotePeekToTab,
    PromotePeekToSplit,
    CopyPeekCleanUrl,
    CaptureScreenshot,
    CopyPendingScreenshot,
    SavePendingScreenshot,
    DismissPendingScreenshot,
    GetProfileState,
    UpdateProfile {
        display_name: String,
        primary_email: String,
        ring_mode: String,
    },
    PickLocalAvatar,
    UpsertLinkedAccount {
        account: LinkedAccount,
    },
    DeleteLinkedAccount {
        id: String,
    },
    OpenLinkedAccount {
        id: String,
    },
    SaveGoogleOAuthConfig {
        client_id: String,
        client_secret: String,
    },
    SignInGoogle,
    SignOutGoogle,
    SyncNowGoogle,
    OpenSettingsSection {
        section: String,
    },
    GetVaultAuthState,
    LockVaultNow,
    SetRequireOsAuth {
        enabled: bool,
    },
    SearchHistoryFts {
        query: String,
        #[serde(default)]
        limit: Option<usize>,
    },
    GetDomainNote {
        domain: String,
    },
    SaveDomainNote {
        domain: String,
        content: String,
    },
    GetSiteScriptlets {
        domain: String,
    },
    SaveSiteScriptlets {
        config: SiteScriptlets,
    },
    ListNotes,
    ReadNoteFile {
        name: String,
    },
    SaveNoteFile {
        name: String,
        content: String,
    },
    CreateNoteFile {
        #[serde(default)]
        name: Option<String>,
    },
    RenameNoteFile {
        old_name: String,
        new_name: String,
    },
    DeleteNoteFile {
        name: String,
    },
    PickNotesDir,
    OpenNotesDir,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteFileSummary {
    pub name: String,
    pub title: String,
    pub modified_at: i64,
    pub size_bytes: u64,
}

fn default_true() -> bool {
    true
}

fn default_current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn default_history_limit() -> usize {
    100
}

// --- Eventos Rust -> UI ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum HostEvent {
    TabsUpdated {
        tabs: Vec<TabInfo>,
        active_id: Option<TabId>,
    },
    UrlChanged {
        tab_id: TabId,
        url: String,
        title: String,
        is_transparent: bool,
    },
    TabUrlUpdated {
        tab_id: TabId,
        url: String,
        can_go_back: bool,
        can_go_forward: bool,
    },
    TabFaviconUpdated {
        tab_id: TabId,
        favicon: String,
    },
    CleanUrlCopied {
        url: String,
    },
    SearchResults {
        query: String,
        results: Vec<SearchResult>,
    },
    ShortcutsLoaded {
        shortcuts: Vec<Shortcut>,
    },
    PromptInstallAddon {
        addon: AddonMetadata,
    },
    AddonInstalled {
        addon: InstalledAddon,
    },
    AddonError {
        source_url: String,
        error: String,
    },
    AdblockStateChanged {
        enabled: bool,
    },
    CrxInstalled {
        id: String,
        path: String,
    },
    AddonsList {
        addons: Vec<InstalledAddon>,
        adblock_enabled: bool,
        is_windows: bool,
    },
    PanelMode {
        mode: String,
    },
    AdblockStatsUpdated {
        tab_id: TabId,
        domain: String,
        global_enabled: bool,
        site_enabled: bool,
        blocked_count: u64,
    },
    ZapperStatsUpdated {
        tab_id: TabId,
        host: String,
        count: usize,
    },
    AdblockListsUpdated {
        ok: bool,
        rules_count: usize,
        error: Option<String>,
    },
    AdblockStatusUpdated {
        enabled: bool,
        mode: String,
        updated_at: i64,
        rules_count: usize,
    },
    DownloadUpdated {
        download: DownloadInfo,
    },
    DownloadProgress {
        id: DownloadId,
        received_bytes: u64,
        total_bytes: u64,
        state: DownloadProgressState,
    },
    DownloadsList {
        items: Vec<DownloadInfo>,
    },
    PromptPermission {
        request_id: u64,
        origin: String,
        kind: PermissionKind,
    },
    ZoomChanged {
        domain: String,
        factor: f64,
        #[serde(default)]
        percent: u32,
    },
    SettingsUpdated {
        settings: BrowserSettings,
        #[serde(default = "default_current_version")]
        current_version: String,
        #[serde(default = "default_true")]
        windows_transparency_enabled: bool,
    },
    HistoryList {
        items: Vec<HistoryEntry>,
    },
    BrowsingDataCleared {
        ok: bool,
        error: Option<String>,
    },
    PasswordsList {
        items: Vec<PasswordSummary>,
    },
    PasswordRevealed {
        id: i64,
        password: String,
    },
    PromptSavePassword {
        origin: String,
        username: String,
        password: String,
    },
    PasswordError {
        error: String,
    },
    PasswordsExported {
        exported: usize,
        unreadable_skipped: usize,
        #[serde(default)]
        cancelled: bool,
        #[serde(default)]
        error: Option<String>,
    },
    PasswordVaultCleaned {
        unreadable_removed: usize,
        duplicates_removed: usize,
        #[serde(default)]
        error: Option<String>,
    },
    BookmarksExported {
        count: usize,
        #[serde(default)]
        cancelled: bool,
        #[serde(default)]
        error: Option<String>,
    },
    TileLayoutUpdated {
        root: Option<serde_json::Value>,
        active_id: Option<TabId>,
    },
    DropTargetHighlight {
        active: bool,
    },
    DockPreview {
        active: bool,
        insert_index: usize,
    },
    TilePreview {
        visible: bool,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        zone_label: String,
    },
    TiledPanesLayout {
        panes: Vec<TiledPaneInfo>,
    },
    WindowModeChanged {
        is_incognito: bool,
        always_on_top: bool,
    },
    BookmarksUpdated {
        items: Vec<BookmarkItem>,
        is_current_bookmarked: bool,
    },
    BookmarksImported {
        count: usize,
    },
    ImportResult {
        kind: String,
        imported: usize,
        skipped: usize,
        invalid: usize,
        error: Option<String>,
        #[serde(default)]
        cancelled: bool,
    },
    InlineAutocomplete {
        prefix: String,
        completion: Option<String>,
    },
    ResourceStatsUpdated {
        tabs: Vec<TabResourceInfo>,
        active_count: usize,
        hibernated_count: usize,
        #[serde(default)]
        processes: Vec<ProcessMetric>,
        #[serde(default)]
        total_ram_mb: f64,
        #[serde(default)]
        process_count: usize,
        #[serde(default)]
        eco_mode: bool,
        #[serde(default = "default_auto_hibernate_minutes")]
        auto_hibernate_minutes: u32,
    },
    ProcessTerminateError {
        pid: u32,
        error: String,
    },
    OpenResourceMonitor,
    TabLoadingChanged {
        tab_id: TabId,
        is_loading: bool,
    },
    DownloadSecurityWarning {
        id: DownloadId,
        name: String,
    },
    SecurityExceptionsUpdated {
        items: Vec<SecurityExceptionEntry>,
    },
    DisplayAuditReport {
        summary: String,
        passed: bool,
        log_path: String,
        issues: Vec<String>,
        details: String,
    },
    McpStatusUpdated {
        enabled: bool,
        allow_interactions: bool,
        port: u16,
        token: String,
    },
    McpPanelAuthChanged {
        tab_id: Option<TabId>,
        authorized: bool,
        count: usize,
        is_incognito: bool,
        #[serde(default)]
        error: Option<String>,
    },
    ToggleLocalAiDrawer,
    LocalAiModelsResult {
        ok: bool,
        models: Vec<String>,
        error: Option<String>,
    },
    LocalAiReply {
        request_id: u64,
        ok: bool,
        reply: String,
        error: Option<String>,
    },
    UpdateStatus {
        state: String,
        current_version: String,
        latest_version: Option<String>,
        release_notes: Option<String>,
        error: Option<String>,
        #[serde(default)]
        downloaded_bytes: Option<u64>,
        #[serde(default)]
        total_bytes: Option<u64>,
        #[serde(default)]
        percent: Option<u8>,
        #[serde(default)]
        log_path: Option<String>,
    },
    SessionRestoreAvailable {
        tab_count: usize,
    },
    ReaderModeChanged {
        tab_id: TabId,
        active: bool,
    },
    WorkspaceSnapshotsUpdated {
        items: Vec<WorkspaceSnapshotSummary>,
    },
    WorkspaceSnapshotError {
        error: String,
    },
    PeekStateChanged {
        open: bool,
        url: String,
        domain: String,
        title: String,
        #[serde(default)]
        backdrop: Option<OverlayRect>,
        #[serde(default)]
        header: Option<OverlayRect>,
    },
    ScreenshotPreviewReady {
        data_url: String,
        width: u32,
        height: u32,
        filename: String,
    },
    ScreenshotActionResult {
        action: String,
        ok: bool,
        message: String,
    },
    ProfileStateUpdated {
        profile: UserProfileData,
        accounts: Vec<LinkedAccount>,
        google: GoogleSyncState,
        #[serde(default)]
        avatar_url: Option<String>,
    },
    GoogleSyncResult {
        ok: bool,
        message: String,
        is_pro: bool,
    },
    OpenSettingsSection {
        section: String,
    },
    VaultAuthStateChanged {
        unlocked: bool,
        expires_in_secs: u64,
    },
    VaultAuthCancelled,
    HistoryFtsResults {
        query: String,
        items: Vec<HistoryFtsHit>,
    },
    DomainNoteUpdated {
        domain: String,
        content: String,
        has_note: bool,
    },
    NotesListUpdated {
        dir: String,
        items: Vec<NoteFileSummary>,
        #[serde(default)]
        select_name: Option<String>,
        #[serde(default)]
        error: Option<String>,
    },
    NoteContentUpdated {
        name: String,
        content: String,
        #[serde(default)]
        error: Option<String>,
    },
    NoteSaveStatus {
        name: String,
        ok: bool,
        #[serde(default)]
        error: Option<String>,
    },
    SiteScriptletsUpdated {
        config: SiteScriptlets,
    },
    ToggleStickyNotes,
    ToggleSiteControl,
}

// --- Serialización de helpers IPC ---

impl UiCommand {
    pub fn parse(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }
}

impl HostEvent {
    pub fn to_script(&self) -> Result<String, serde_json::Error> {
        let json = serde_json::to_string(self)?
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        Ok(format!(
            "window.__rustyNavReceive && window.__rustyNavReceive({json});"
        ))
    }
}

// --- Pruebas unitarias de serialización IPC ---

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_command_roundtrip(cmd: UiCommand, expected_type: &str) {
        let json = serde_json::to_string(&cmd).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["type"], expected_type);
        let decoded = UiCommand::parse(&json).unwrap();
        let reencoded = serde_json::to_value(&decoded).unwrap();
        assert_eq!(value, reencoded);
    }

    fn assert_event_roundtrip(event: HostEvent, expected_type: &str) {
        let json = serde_json::to_string(&event).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["type"], expected_type);
        let decoded: HostEvent = serde_json::from_str(&json).unwrap();
        let reencoded = serde_json::to_value(&decoded).unwrap();
        assert_eq!(value, reencoded);
        assert!(
            event
                .to_script()
                .unwrap()
                .contains("window.__rustyNavReceive")
        );
    }

    #[test]
    fn all_ui_commands_roundtrip() {
        let commands = vec![
            (UiCommand::NewTab { url: None }, "NewTab"),
            (
                UiCommand::NewTab {
                    url: Some("https://example.com".to_string()),
                },
                "NewTab",
            ),
            (UiCommand::SwitchTab { id: 1 }, "SwitchTab"),
            (UiCommand::CloseTab { id: 2 }, "CloseTab"),
            (
                UiCommand::Navigate {
                    url: "https://rust-lang.org".to_string(),
                },
                "Navigate",
            ),
            (UiCommand::Back, "Back"),
            (UiCommand::Forward, "Forward"),
            (UiCommand::Reload, "Reload"),
            (UiCommand::HardReload, "HardReload"),
            (UiCommand::StopLoading, "StopLoading"),
            (UiCommand::WindowMinimize, "WindowMinimize"),
            (UiCommand::WindowMaximize, "WindowMaximize"),
            (UiCommand::WindowClose, "WindowClose"),
            (UiCommand::WindowDrag, "WindowDrag"),
            (
                UiCommand::SearchQuery {
                    query: "rust".to_string(),
                },
                "SearchQuery",
            ),
            (UiCommand::GetShortcuts, "GetShortcuts"),
            (
                UiCommand::SaveShortcuts {
                    shortcuts: vec![Shortcut {
                        id: "yt".to_string(),
                        title: "YouTube".to_string(),
                        url: "https://www.youtube.com".to_string(),
                        icon: "youtube".to_string(),
                    }],
                },
                "SaveShortcuts",
            ),
            (
                UiCommand::ConfirmInstallAddon {
                    id: "dark-mode".to_string(),
                },
                "ConfirmInstallAddon",
            ),
            (
                UiCommand::CancelInstallAddon {
                    id: "dark-mode".to_string(),
                },
                "CancelInstallAddon",
            ),
            (
                UiCommand::ToggleAdblock {
                    enabled: Some(true),
                },
                "ToggleAdblock",
            ),
            (
                UiCommand::SetGmValue {
                    addon_id: "dark-mode".to_string(),
                    key: "theme".to_string(),
                    value: "oled".to_string(),
                },
                "SetGmValue",
            ),
            (
                UiCommand::InstallCrx {
                    id: "abcdefghijklmnopabcdefghijklmnop".to_string(),
                },
                "InstallCrx",
            ),
            (UiCommand::ToggleAddonsPanel, "ToggleAddonsPanel"),
            (UiCommand::ToggleShieldsPanel, "ToggleShieldsPanel"),
            (
                UiCommand::CloseAddonsPanel { blur: false },
                "CloseAddonsPanel",
            ),
            (UiCommand::GetAddons, "GetAddons"),
            (
                UiCommand::ToggleAddon {
                    id: "dark-mode".to_string(),
                    enabled: false,
                },
                "ToggleAddon",
            ),
            (
                UiCommand::DeleteAddon {
                    id: "dark-mode".to_string(),
                },
                "DeleteAddon",
            ),
            (UiCommand::ToggleAdblockGlobal, "ToggleAdblockGlobal"),
            (
                UiCommand::ToggleAdblockSite {
                    domain: "youtube.com".to_string(),
                },
                "ToggleAdblockSite",
            ),
            (UiCommand::StartElementZapper, "StartElementZapper"),
            (
                UiCommand::SaveZappedElement {
                    selector: ".banner".to_string(),
                },
                "SaveZappedElement",
            ),
            (UiCommand::CancelElementZapper, "CancelElementZapper"),
            (
                UiCommand::UndoLastZappedElement {
                    host: "example.com".to_string(),
                },
                "UndoLastZappedElement",
            ),
            (
                UiCommand::ClearZappedElements {
                    host: "example.com".to_string(),
                },
                "ClearZappedElements",
            ),
            (
                UiCommand::ToggleAdblockWhitelist {
                    domain: "youtube.com".to_string(),
                },
                "ToggleAdblockWhitelist",
            ),
            (
                UiCommand::GetAdblockStatus {
                    domain: "youtube.com".to_string(),
                },
                "GetAdblockStatus",
            ),
            (
                UiCommand::SetAdblockMode {
                    mode: "aggressive".to_string(),
                },
                "SetAdblockMode",
            ),
            (UiCommand::CopyCleanUrl, "CopyCleanUrl"),
            (UiCommand::UpdateAdblockLists, "UpdateAdblockLists"),
            (
                UiCommand::OpenDownloadedFile { id: 7 },
                "OpenDownloadedFile",
            ),
            (
                UiCommand::ConfirmOpenDownloadedFile { id: 7 },
                "ConfirmOpenDownloadedFile",
            ),
            (
                UiCommand::ShowDownloadInFolder { id: 7 },
                "ShowDownloadInFolder",
            ),
            (
                UiCommand::ToggleDownloadsPanel {
                    anchor_x: Some(980.0),
                    anchor_right: Some(1020.0),
                    anchor_bottom: Some(74.0),
                },
                "ToggleDownloadsPanel",
            ),
            (
                UiCommand::SetDownloadsPanelHeight { height: 280.0 },
                "SetDownloadsPanelHeight",
            ),
            (UiCommand::OpenDownloadsPage, "OpenDownloadsPage"),
            (UiCommand::GetDownloads, "GetDownloads"),
            (UiCommand::ClearDownloads, "ClearDownloads"),
            (UiCommand::OpenDownloadsFolder, "OpenDownloadsFolder"),
            (
                UiCommand::UiReady {
                    surface: Some("chrome".to_string()),
                },
                "UiReady",
            ),
            (
                UiCommand::RespondPermission {
                    request_id: 3,
                    allow: true,
                    remember: true,
                },
                "RespondPermission",
            ),
            (UiCommand::SetZoom { delta: 0.1 }, "SetZoom"),
            (UiCommand::ResetZoom, "ResetZoom"),
            (
                UiCommand::FindInPage {
                    query: "navito".to_string(),
                    forward: true,
                },
                "FindInPage",
            ),
            (UiCommand::ClearFind, "ClearFind"),
            (UiCommand::ToggleTabMute { tab_id: 1 }, "ToggleTabMute"),
            (UiCommand::OpenSettings, "OpenSettings"),
            (UiCommand::GetSettings, "GetSettings"),
            (
                UiCommand::UpdateSettings {
                    settings: BrowserSettings::default(),
                },
                "UpdateSettings",
            ),
            (
                UiCommand::SetBackdropMode {
                    mode: BackdropMode::PureTransparent,
                },
                "SetBackdropMode",
            ),
            (UiCommand::PickBackgroundFile, "PickBackgroundFile"),
            (UiCommand::PickFileManager, "PickFileManager"),
            (
                UiCommand::GetHistory {
                    query: Some("rust".to_string()),
                    limit: 50,
                },
                "GetHistory",
            ),
            (UiCommand::DeleteHistoryItem { id: 12 }, "DeleteHistoryItem"),
            (
                UiCommand::ClearHistory {
                    range: ClearRange::Last24Hours,
                },
                "ClearHistory",
            ),
            (
                UiCommand::ClearBrowsingData {
                    cache: true,
                    cookies: false,
                    history: true,
                },
                "ClearBrowsingData",
            ),
            (UiCommand::ListPasswords, "ListPasswords"),
            (UiCommand::RevealPassword { id: 4 }, "RevealPassword"),
            (
                UiCommand::SavePassword {
                    origin: "https://github.com".to_string(),
                    username: "nel".to_string(),
                    password: "secret".to_string(),
                },
                "SavePassword",
            ),
            (
                UiCommand::UpdatePassword {
                    id: 4,
                    origin: "https://github.com".to_string(),
                    username: "nel".to_string(),
                    password: "updated".to_string(),
                },
                "UpdatePassword",
            ),
            (UiCommand::DeletePassword { id: 4 }, "DeletePassword"),
            (UiCommand::ExportPasswordsCsv, "ExportPasswordsCsv"),
            (UiCommand::CleanPasswordVault, "CleanPasswordVault"),
            (
                UiCommand::AutofillPassword {
                    origin: "https://github.com".to_string(),
                    username: "nel".to_string(),
                },
                "AutofillPassword",
            ),
            (UiCommand::ReopenClosedTab, "ReopenClosedTab"),
            (
                UiCommand::Shortcut {
                    action: "close_active_tab".to_string(),
                    index: None,
                },
                "Shortcut",
            ),
            (
                UiCommand::SplitTab {
                    direction: crate::tabs::SplitDir::Horizontal,
                },
                "SplitTab",
            ),
            (UiCommand::ExitSplit, "ExitSplit"),
            (
                UiCommand::SetSplitRatio {
                    split_id: 1,
                    ratio: 0.5,
                },
                "SetSplitRatio",
            ),
            (
                UiCommand::ReorderTab {
                    tab_id: 2,
                    new_index: 0,
                },
                "ReorderTab",
            ),
            (
                UiCommand::DetachTab {
                    tab_id: 2,
                    screen_x: 420.0,
                    screen_y: 260.0,
                },
                "DetachTab",
            ),
            (UiCommand::UntileTab { tab_id: 2 }, "UntileTab"),
            (
                UiCommand::MoveTabToNewWindow { tab_id: 2 },
                "MoveTabToNewWindow",
            ),
            (UiCommand::StartSingleTabDrag, "StartSingleTabDrag"),
            (
                UiCommand::TileAttachTab {
                    tab_id: 3,
                    zone: DockZone::Right,
                },
                "TileAttachTab",
            ),
            (
                UiCommand::SwapTiledPanes {
                    source_tab_id: 1,
                    target_tab_id: 2,
                },
                "SwapTiledPanes",
            ),
            (
                UiCommand::PaneDragMove {
                    tab_id: 1,
                    screen_x: 320.0,
                    screen_y: 220.0,
                },
                "PaneDragMove",
            ),
            (
                UiCommand::PaneDragEnd {
                    tab_id: 1,
                    screen_x: 320.0,
                    screen_y: 220.0,
                },
                "PaneDragEnd",
            ),
            (UiCommand::PaneDragCancel { tab_id: 1 }, "PaneDragCancel"),
            (
                UiCommand::TabDragMove {
                    tab_id: 3,
                    screen_x: 420.0,
                    screen_y: 360.0,
                },
                "TabDragMove",
            ),
            (
                UiCommand::TabDragEnd {
                    tab_id: 3,
                    screen_x: 420.0,
                    screen_y: 360.0,
                },
                "TabDragEnd",
            ),
            (UiCommand::TileGrid2x2, "TileGrid2x2"),
            (UiCommand::NewIncognitoWindow, "NewIncognitoWindow"),
            (UiCommand::ToggleDevTools, "ToggleDevTools"),
            (UiCommand::ToggleAlwaysOnTop, "ToggleAlwaysOnTop"),
            (UiCommand::TogglePinTab { tab_id: 1 }, "TogglePinTab"),
            (UiCommand::ToggleBookmarksBar, "ToggleBookmarksBar"),
            (
                UiCommand::ToggleVerticalTabsCollapsed,
                "ToggleVerticalTabsCollapsed",
            ),
            (UiCommand::ToggleBookmarkCurrent, "ToggleBookmarkCurrent"),
            (UiCommand::GetBookmarks, "GetBookmarks"),
            (UiCommand::ImportChromeBookmarks, "ImportChromeBookmarks"),
            (UiCommand::ImportBookmarksHtml, "ImportBookmarksHtml"),
            (UiCommand::ExportBookmarksHtml, "ExportBookmarksHtml"),
            (UiCommand::ImportPasswordsCsv, "ImportPasswordsCsv"),
            (
                UiCommand::StartDownloadDrag { download_id: 9 },
                "StartDownloadDrag",
            ),
            (
                UiCommand::OmniboxAutocomplete {
                    prefix: "you".to_string(),
                },
                "OmniboxAutocomplete",
            ),
            (UiCommand::OpenResourceMonitor, "OpenResourceMonitor"),
            (UiCommand::GetResourceStats, "GetResourceStats"),
            (UiCommand::ToggleEcoMode, "ToggleEcoMode"),
            (
                UiCommand::TerminateProcess { pid: 4242 },
                "TerminateProcess",
            ),
            (UiCommand::HibernateTab { tab_id: 2 }, "HibernateTab"),
            (UiCommand::HibernateAllInactive, "HibernateAllInactive"),
            (
                UiCommand::AllowUnsafeHost {
                    host: "nas.local".to_string(),
                    target_url: "http://nas.local/".to_string(),
                    kind: UnsafeExceptionKind::Http,
                    remember: true,
                },
                "AllowUnsafeHost",
            ),
            (UiCommand::ListSecurityExceptions, "ListSecurityExceptions"),
            (
                UiCommand::RevokeSecurityException {
                    host: "nas.local".to_string(),
                },
                "RevokeSecurityException",
            ),
            (UiCommand::RunDisplayAudit, "RunDisplayAudit"),
            (UiCommand::GetMcpStatus, "GetMcpStatus"),
            (UiCommand::RegenerateMcpToken, "RegenerateMcpToken"),
            (UiCommand::SetMcpEnabled { enabled: false }, "SetMcpEnabled"),
            (UiCommand::ToggleMcpPanelAuth, "ToggleMcpPanelAuth"),
            (
                UiCommand::SetLocalAiDrawerOpen { open: false },
                "SetLocalAiDrawerOpen",
            ),
            (
                UiCommand::LocalAiListModels {
                    provider: "ollama".to_string(),
                    endpoint: "http://127.0.0.1:11434".to_string(),
                },
                "LocalAiListModels",
            ),
            (
                UiCommand::LocalAiChat {
                    request_id: 1,
                    prompt: "Summarize".to_string(),
                    include_page_context: true,
                    include_selection: false,
                },
                "LocalAiChat",
            ),
            (UiCommand::CheckForUpdates, "CheckForUpdates"),
            (UiCommand::ApplyUpdateAndRestart, "ApplyUpdateAndRestart"),
            (UiCommand::RestorePreviousSession, "RestorePreviousSession"),
            (UiCommand::DismissSessionRestore, "DismissSessionRestore"),
            (
                UiCommand::CompleteOnboarding {
                    language: "es".to_string(),
                    transparent_mode: true,
                    theme_accent: "#6c5ce7".to_string(),
                    startup_mode: "newtab".to_string(),
                },
                "CompleteOnboarding",
            ),
            (
                UiCommand::OpenDefaultBrowserSettings,
                "OpenDefaultBrowserSettings",
            ),
            (
                UiCommand::OpenWindowsTransparencySettings,
                "OpenWindowsTransparencySettings",
            ),
            (
                UiCommand::SetChromeOverlayRects {
                    rects: vec![OverlayRect {
                        x: 12.0,
                        y: 84.0,
                        width: 320.0,
                        height: 96.0,
                    }],
                },
                "SetChromeOverlayRects",
            ),
            (UiCommand::ToggleReaderMode, "ToggleReaderMode"),
            (
                UiCommand::ExitReaderMode {
                    token: "nonce-123".to_string(),
                },
                "ExitReaderMode",
            ),
            (UiCommand::NewWindow, "NewWindow"),
            (UiCommand::ListWorkspaceSnapshots, "ListWorkspaceSnapshots"),
            (
                UiCommand::SaveWorkspaceSnapshot {
                    name: Some("Focus".to_string()),
                },
                "SaveWorkspaceSnapshot",
            ),
            (
                UiCommand::RestoreWorkspaceSnapshot {
                    id: "ws-1".to_string(),
                },
                "RestoreWorkspaceSnapshot",
            ),
            (
                UiCommand::DeleteWorkspaceSnapshot {
                    id: "ws-1".to_string(),
                },
                "DeleteWorkspaceSnapshot",
            ),
            (UiCommand::FocusActiveTab, "FocusActiveTab"),
            (
                UiCommand::OpenPeek {
                    url: "https://example.com".to_string(),
                },
                "OpenPeek",
            ),
            (UiCommand::ClosePeek, "ClosePeek"),
            (UiCommand::PromotePeekToTab, "PromotePeekToTab"),
            (UiCommand::PromotePeekToSplit, "PromotePeekToSplit"),
            (UiCommand::CopyPeekCleanUrl, "CopyPeekCleanUrl"),
            (UiCommand::CaptureScreenshot, "CaptureScreenshot"),
            (UiCommand::CopyPendingScreenshot, "CopyPendingScreenshot"),
            (UiCommand::SavePendingScreenshot, "SavePendingScreenshot"),
            (
                UiCommand::DismissPendingScreenshot,
                "DismissPendingScreenshot",
            ),
            (UiCommand::GetProfileState, "GetProfileState"),
            (
                UiCommand::UpdateProfile {
                    display_name: "NelHsito".to_string(),
                    primary_email: "nel@example.com".to_string(),
                    ring_mode: "auto".to_string(),
                },
                "UpdateProfile",
            ),
            (UiCommand::PickLocalAvatar, "PickLocalAvatar"),
            (
                UiCommand::UpsertLinkedAccount {
                    account: LinkedAccount {
                        id: "acc-1".to_string(),
                        label: "Work Gmail".to_string(),
                        email: "work@example.com".to_string(),
                        provider: "gmail".to_string(),
                        google_slot: Some(1),
                        custom_url: String::new(),
                        is_primary: false,
                        sort_order: 1,
                    },
                },
                "UpsertLinkedAccount",
            ),
            (
                UiCommand::DeleteLinkedAccount {
                    id: "acc-1".to_string(),
                },
                "DeleteLinkedAccount",
            ),
            (
                UiCommand::OpenLinkedAccount {
                    id: "acc-1".to_string(),
                },
                "OpenLinkedAccount",
            ),
            (
                UiCommand::SaveGoogleOAuthConfig {
                    client_id: "id.apps.googleusercontent.com".to_string(),
                    client_secret: "secret".to_string(),
                },
                "SaveGoogleOAuthConfig",
            ),
            (UiCommand::SignInGoogle, "SignInGoogle"),
            (UiCommand::SignOutGoogle, "SignOutGoogle"),
            (UiCommand::SyncNowGoogle, "SyncNowGoogle"),
            (
                UiCommand::OpenSettingsSection {
                    section: "profile".to_string(),
                },
                "OpenSettingsSection",
            ),
            (UiCommand::GetVaultAuthState, "GetVaultAuthState"),
            (UiCommand::LockVaultNow, "LockVaultNow"),
            (
                UiCommand::SetRequireOsAuth { enabled: false },
                "SetRequireOsAuth",
            ),
            (
                UiCommand::SearchHistoryFts {
                    query: "rust fts".to_string(),
                    limit: Some(15),
                },
                "SearchHistoryFts",
            ),
            (
                UiCommand::GetDomainNote {
                    domain: "github.com".to_string(),
                },
                "GetDomainNote",
            ),
            (
                UiCommand::SaveDomainNote {
                    domain: "github.com".to_string(),
                    content: "Check PR #42".to_string(),
                },
                "SaveDomainNote",
            ),
            (UiCommand::ListNotes, "ListNotes"),
            (
                UiCommand::ReadNoteFile {
                    name: "ideas.md".to_string(),
                },
                "ReadNoteFile",
            ),
            (
                UiCommand::SaveNoteFile {
                    name: "ideas.md".to_string(),
                    content: "# Ideas".to_string(),
                },
                "SaveNoteFile",
            ),
            (
                UiCommand::CreateNoteFile {
                    name: Some("todo".to_string()),
                },
                "CreateNoteFile",
            ),
            (
                UiCommand::RenameNoteFile {
                    old_name: "todo.md".to_string(),
                    new_name: "tasks.md".to_string(),
                },
                "RenameNoteFile",
            ),
            (
                UiCommand::DeleteNoteFile {
                    name: "tasks.md".to_string(),
                },
                "DeleteNoteFile",
            ),
            (UiCommand::PickNotesDir, "PickNotesDir"),
            (UiCommand::OpenNotesDir, "OpenNotesDir"),
            (
                UiCommand::GetSiteScriptlets {
                    domain: "youtube.com".to_string(),
                },
                "GetSiteScriptlets",
            ),
            (
                UiCommand::SaveSiteScriptlets {
                    config: SiteScriptlets {
                        domain: "youtube.com".to_string(),
                        hide_shorts: true,
                        force_dark: false,
                        clean_mode: true,
                        custom_css: "body { font-size: 16px; }".to_string(),
                    },
                },
                "SaveSiteScriptlets",
            ),
        ];

        for (cmd, tag) in commands {
            assert_command_roundtrip(cmd, tag);
        }
    }

    #[test]
    fn all_host_events_roundtrip() {
        let meta = AddonMetadata {
            id: "dark-mode".to_string(),
            kind: AddonKind::UserStyle,
            name: "Dark Mode".to_string(),
            version: "1.2.3".to_string(),
            description: "Tema oscuro".to_string(),
            match_patterns: vec!["https://example.com/*".to_string()],
            source_url: "https://userstyles.world/style/1.user.css".to_string(),
        };
        let installed = InstalledAddon {
            id: meta.id.clone(),
            kind: meta.kind,
            name: meta.name.clone(),
            version: meta.version.clone(),
            description: meta.description.clone(),
            match_patterns: meta.match_patterns.clone(),
            source_url: meta.source_url.clone(),
            file_path: "C:\\Users\\test\\.navito\\userstyles\\dark-mode.user.css".to_string(),
            enabled: true,
        };

        let events = vec![
            (
                HostEvent::TabsUpdated {
                    tabs: vec![TabInfo {
                        id: 1,
                        title: "New Tab".to_string(),
                        url: "app://newtab".to_string(),
                        favicon: String::new(),
                        is_transparent: true,
                        can_go_back: false,
                        can_go_forward: false,
                        is_playing_audio: false,
                        is_muted: false,
                        pinned: false,
                        hibernated: false,
                    }],
                    active_id: Some(1),
                },
                "TabsUpdated",
            ),
            (
                HostEvent::UrlChanged {
                    tab_id: 1,
                    url: "https://rust-lang.org".to_string(),
                    title: "Rust".to_string(),
                    is_transparent: false,
                },
                "UrlChanged",
            ),
            (
                HostEvent::TabUrlUpdated {
                    tab_id: 1,
                    url: "https://www.youtube.com/watch?v=abc".to_string(),
                    can_go_back: true,
                    can_go_forward: false,
                },
                "TabUrlUpdated",
            ),
            (
                HostEvent::TabFaviconUpdated {
                    tab_id: 1,
                    favicon: "data:image/png;base64,iVBORw0KGgo=".to_string(),
                },
                "TabFaviconUpdated",
            ),
            (
                HostEvent::CleanUrlCopied {
                    url: "https://www.youtube.com/watch?v=abc".to_string(),
                },
                "CleanUrlCopied",
            ),
            (
                HostEvent::SearchResults {
                    query: "2+2".to_string(),
                    results: vec![SearchResult {
                        title: "= 4".to_string(),
                        url: "calc:4".to_string(),
                        source: SearchSource::WebSuggestion,
                        score: 100.0,
                    }],
                },
                "SearchResults",
            ),
            (
                HostEvent::ShortcutsLoaded {
                    shortcuts: vec![Shortcut {
                        id: "gmail".to_string(),
                        title: "Gmail".to_string(),
                        url: "https://mail.google.com".to_string(),
                        icon: "gmail".to_string(),
                    }],
                },
                "ShortcutsLoaded",
            ),
            (
                HostEvent::PromptInstallAddon { addon: meta },
                "PromptInstallAddon",
            ),
            (
                HostEvent::AddonInstalled { addon: installed },
                "AddonInstalled",
            ),
            (
                HostEvent::AddonError {
                    source_url: "https://example.com/bad.user.js".to_string(),
                    error: "HTTP 404".to_string(),
                },
                "AddonError",
            ),
            (
                HostEvent::AdblockStateChanged { enabled: true },
                "AdblockStateChanged",
            ),
            (
                HostEvent::CrxInstalled {
                    id: "abcdefghijklmnopabcdefghijklmnop".to_string(),
                    path: "C:\\Users\\test\\.navito\\extensions\\test".to_string(),
                },
                "CrxInstalled",
            ),
            (
                HostEvent::AddonsList {
                    addons: Vec::new(),
                    adblock_enabled: true,
                    is_windows: true,
                },
                "AddonsList",
            ),
            (
                HostEvent::PanelMode {
                    mode: "hub".to_string(),
                },
                "PanelMode",
            ),
            (
                HostEvent::AdblockStatsUpdated {
                    tab_id: 1,
                    domain: "youtube.com".to_string(),
                    global_enabled: true,
                    site_enabled: true,
                    blocked_count: 14,
                },
                "AdblockStatsUpdated",
            ),
            (
                HostEvent::ZapperStatsUpdated {
                    tab_id: 1,
                    host: "example.com".to_string(),
                    count: 2,
                },
                "ZapperStatsUpdated",
            ),
            (
                HostEvent::AdblockListsUpdated {
                    ok: true,
                    rules_count: 120000,
                    error: None,
                },
                "AdblockListsUpdated",
            ),
            (
                HostEvent::AdblockStatusUpdated {
                    enabled: true,
                    mode: "standard".to_string(),
                    updated_at: 1_750_000_000,
                    rules_count: 120000,
                },
                "AdblockStatusUpdated",
            ),
            (
                HostEvent::DownloadUpdated {
                    download: DownloadInfo {
                        id: 1,
                        name: "archivo.zip".to_string(),
                        path: "C:\\Users\\test\\Downloads\\archivo.zip".to_string(),
                        url: "https://example.com/archivo.zip".to_string(),
                        status: DownloadStatus::Completed,
                        received_bytes: 1024,
                        total_bytes: Some(1024),
                        started_at: 1700000000,
                    },
                },
                "DownloadUpdated",
            ),
            (
                HostEvent::DownloadProgress {
                    id: 1,
                    received_bytes: 512,
                    total_bytes: 1024,
                    state: DownloadProgressState::InProgress,
                },
                "DownloadProgress",
            ),
            (
                HostEvent::DownloadsList {
                    items: vec![DownloadInfo {
                        id: 1,
                        name: "archivo.zip".to_string(),
                        path: "C:\\Users\\test\\Downloads\\archivo.zip".to_string(),
                        url: "https://example.com/archivo.zip".to_string(),
                        status: DownloadStatus::Completed,
                        received_bytes: 1024,
                        total_bytes: Some(1024),
                        started_at: 1700000000,
                    }],
                },
                "DownloadsList",
            ),
            (
                HostEvent::PromptPermission {
                    request_id: 9,
                    origin: "https://meet.google.com".to_string(),
                    kind: PermissionKind::Microphone,
                },
                "PromptPermission",
            ),
            (
                HostEvent::ZoomChanged {
                    domain: "youtube.com".to_string(),
                    factor: 1.25,
                    percent: 125,
                },
                "ZoomChanged",
            ),
            (
                HostEvent::SettingsUpdated {
                    settings: BrowserSettings::default(),
                    current_version: env!("CARGO_PKG_VERSION").to_string(),
                    windows_transparency_enabled: true,
                },
                "SettingsUpdated",
            ),
            (
                HostEvent::HistoryList {
                    items: vec![HistoryEntry {
                        id: 1,
                        url: "https://rust-lang.org".to_string(),
                        title: "Rust".to_string(),
                        visit_count: 3,
                        last_visit: 1700000000,
                    }],
                },
                "HistoryList",
            ),
            (
                HostEvent::BrowsingDataCleared {
                    ok: true,
                    error: None,
                },
                "BrowsingDataCleared",
            ),
            (
                HostEvent::PasswordsList {
                    items: vec![PasswordSummary {
                        id: 1,
                        origin: "https://github.com".to_string(),
                        username: "nel".to_string(),
                        updated_at: 1700000000,
                    }],
                },
                "PasswordsList",
            ),
            (
                HostEvent::PasswordRevealed {
                    id: 1,
                    password: "demo".to_string(),
                },
                "PasswordRevealed",
            ),
            (
                HostEvent::PromptSavePassword {
                    origin: "https://github.com".to_string(),
                    username: "nel".to_string(),
                    password: "demo".to_string(),
                },
                "PromptSavePassword",
            ),
            (
                HostEvent::PasswordError {
                    error: "vault locked".to_string(),
                },
                "PasswordError",
            ),
            (
                HostEvent::PasswordsExported {
                    exported: 12,
                    unreadable_skipped: 1,
                    cancelled: false,
                    error: None,
                },
                "PasswordsExported",
            ),
            (
                HostEvent::PasswordVaultCleaned {
                    unreadable_removed: 2,
                    duplicates_removed: 1,
                    error: None,
                },
                "PasswordVaultCleaned",
            ),
            (
                HostEvent::BookmarksExported {
                    count: 15,
                    cancelled: false,
                    error: None,
                },
                "BookmarksExported",
            ),
            (
                HostEvent::TileLayoutUpdated {
                    root: Some(serde_json::json!({ "kind": "leaf", "tab_id": 1 })),
                    active_id: Some(1),
                },
                "TileLayoutUpdated",
            ),
            (
                HostEvent::DropTargetHighlight { active: true },
                "DropTargetHighlight",
            ),
            (
                HostEvent::DockPreview {
                    active: true,
                    insert_index: 1,
                },
                "DockPreview",
            ),
            (
                HostEvent::TilePreview {
                    visible: true,
                    x: 10.0,
                    y: 20.0,
                    width: 400.0,
                    height: 300.0,
                    zone_label: "Right".to_string(),
                },
                "TilePreview",
            ),
            (
                HostEvent::WindowModeChanged {
                    is_incognito: true,
                    always_on_top: false,
                },
                "WindowModeChanged",
            ),
            (
                HostEvent::BookmarksUpdated {
                    items: vec![BookmarkItem {
                        id: 1,
                        url: "https://rust-lang.org".to_string(),
                        title: "Rust".to_string(),
                        folder: "barra".to_string(),
                    }],
                    is_current_bookmarked: true,
                },
                "BookmarksUpdated",
            ),
            (
                HostEvent::BookmarksImported { count: 4 },
                "BookmarksImported",
            ),
            (
                HostEvent::ImportResult {
                    kind: "bookmarks".to_string(),
                    imported: 12,
                    skipped: 3,
                    invalid: 1,
                    error: None,
                    cancelled: false,
                },
                "ImportResult",
            ),
            (
                HostEvent::InlineAutocomplete {
                    prefix: "you".to_string(),
                    completion: Some("youtube.com".to_string()),
                },
                "InlineAutocomplete",
            ),
            (
                HostEvent::ResourceStatsUpdated {
                    tabs: vec![TabResourceInfo {
                        tab_id: 1,
                        title: "Rust".to_string(),
                        url: "https://rust-lang.org".to_string(),
                        status: TabResourceStatus::Active,
                        is_playing_audio: false,
                        pinned: false,
                    }],
                    active_count: 1,
                    hibernated_count: 0,
                    processes: vec![ProcessMetric {
                        pid: 1000,
                        name: "NavIto Core".to_string(),
                        role: "core".to_string(),
                        ram_mb: 120.5,
                        cpu_pct: 1.2,
                        is_self: true,
                    }],
                    total_ram_mb: 120.5,
                    process_count: 1,
                    eco_mode: false,
                    auto_hibernate_minutes: 15,
                },
                "ResourceStatsUpdated",
            ),
            (
                HostEvent::ProcessTerminateError {
                    pid: 1000,
                    error: "Refusing to terminate NavIto main process".to_string(),
                },
                "ProcessTerminateError",
            ),
            (HostEvent::OpenResourceMonitor, "OpenResourceMonitor"),
            (
                HostEvent::TabLoadingChanged {
                    tab_id: 1,
                    is_loading: true,
                },
                "TabLoadingChanged",
            ),
            (
                HostEvent::DownloadSecurityWarning {
                    id: 7,
                    name: "setup.exe".to_string(),
                },
                "DownloadSecurityWarning",
            ),
            (
                HostEvent::SecurityExceptionsUpdated {
                    items: vec![SecurityExceptionEntry {
                        host: "nas.local".to_string(),
                        allow_http: true,
                        allow_invalid_cert: false,
                        created_at: 1700000000,
                    }],
                },
                "SecurityExceptionsUpdated",
            ),
            (
                HostEvent::DisplayAuditReport {
                    summary: "OK".to_string(),
                    passed: true,
                    log_path: "display_audit.log".to_string(),
                    issues: Vec::new(),
                    details: "{}".to_string(),
                },
                "DisplayAuditReport",
            ),
            (
                HostEvent::McpStatusUpdated {
                    enabled: false,
                    allow_interactions: false,
                    port: 47891,
                    token: "abc123".to_string(),
                },
                "McpStatusUpdated",
            ),
            (
                HostEvent::UpdateStatus {
                    state: "downloading".to_string(),
                    current_version: "0.2.3".to_string(),
                    latest_version: Some("v0.2.4".to_string()),
                    release_notes: Some("Notas".to_string()),
                    error: None,
                    downloaded_bytes: Some(512),
                    total_bytes: Some(1024),
                    percent: Some(50),
                    log_path: Some("C:\\Users\\test\\.navito\\updater.log".to_string()),
                },
                "UpdateStatus",
            ),
            (
                HostEvent::TiledPanesLayout {
                    panes: vec![TiledPaneInfo {
                        tab_id: 1,
                        x: 0.0,
                        y: 0.0,
                        width: 640.0,
                        height: 700.0,
                        header_height: 24.0,
                        title: "Example".to_string(),
                        domain: "example.com".to_string(),
                        is_active: true,
                    }],
                },
                "TiledPanesLayout",
            ),
            (
                HostEvent::SessionRestoreAvailable { tab_count: 3 },
                "SessionRestoreAvailable",
            ),
            (
                HostEvent::ReaderModeChanged {
                    tab_id: 7,
                    active: true,
                },
                "ReaderModeChanged",
            ),
            (
                HostEvent::WorkspaceSnapshotsUpdated {
                    items: vec![WorkspaceSnapshotSummary {
                        id: "ws-1".to_string(),
                        name: "Dev".to_string(),
                        tab_count: 3,
                        created_at: 1700000000,
                    }],
                },
                "WorkspaceSnapshotsUpdated",
            ),
            (
                HostEvent::WorkspaceSnapshotError {
                    error: "invalid layout".to_string(),
                },
                "WorkspaceSnapshotError",
            ),
            (
                HostEvent::PeekStateChanged {
                    open: true,
                    url: "https://example.com/post".to_string(),
                    domain: "example.com".to_string(),
                    title: "Example".to_string(),
                    backdrop: Some(OverlayRect {
                        x: 0.0,
                        y: 78.0,
                        width: 1280.0,
                        height: 722.0,
                    }),
                    header: Some(OverlayRect {
                        x: 115.0,
                        y: 150.0,
                        width: 1050.0,
                        height: 40.0,
                    }),
                },
                "PeekStateChanged",
            ),
            (
                HostEvent::ScreenshotPreviewReady {
                    data_url: "data:image/png;base64,iVBORw==".to_string(),
                    width: 1280,
                    height: 720,
                    filename: "navito-20261226-000000-example.com.png".to_string(),
                },
                "ScreenshotPreviewReady",
            ),
            (
                HostEvent::ScreenshotActionResult {
                    action: "copy".to_string(),
                    ok: true,
                    message: "copied".to_string(),
                },
                "ScreenshotActionResult",
            ),
            (
                HostEvent::ProfileStateUpdated {
                    profile: UserProfileData::default(),
                    accounts: vec![LinkedAccount {
                        id: "acc-1".to_string(),
                        label: "Personal".to_string(),
                        email: "me@gmail.com".to_string(),
                        provider: "gmail".to_string(),
                        google_slot: Some(0),
                        custom_url: String::new(),
                        is_primary: true,
                        sort_order: 0,
                    }],
                    google: GoogleSyncState::default(),
                    avatar_url: Some("app://profile/avatar?v=123".to_string()),
                },
                "ProfileStateUpdated",
            ),
            (
                HostEvent::GoogleSyncResult {
                    ok: true,
                    message: "Synced".to_string(),
                    is_pro: true,
                },
                "GoogleSyncResult",
            ),
            (
                HostEvent::OpenSettingsSection {
                    section: "passwords".to_string(),
                },
                "OpenSettingsSection",
            ),
            (
                HostEvent::VaultAuthStateChanged {
                    unlocked: true,
                    expires_in_secs: 60,
                },
                "VaultAuthStateChanged",
            ),
            (HostEvent::VaultAuthCancelled, "VaultAuthCancelled"),
            (
                HostEvent::HistoryFtsResults {
                    query: "rust".to_string(),
                    items: vec![HistoryFtsHit {
                        url: "https://rust-lang.org".to_string(),
                        domain: "rust-lang.org".to_string(),
                        title: "Rust".to_string(),
                        snippet: "Build \u{E000}reliable\u{E001} software".to_string(),
                        visited_at: 1_700_000_000,
                    }],
                },
                "HistoryFtsResults",
            ),
            (
                HostEvent::DomainNoteUpdated {
                    domain: "github.com".to_string(),
                    content: "Todo note".to_string(),
                    has_note: true,
                },
                "DomainNoteUpdated",
            ),
            (
                HostEvent::SiteScriptletsUpdated {
                    config: SiteScriptlets {
                        domain: "youtube.com".to_string(),
                        hide_shorts: true,
                        force_dark: true,
                        clean_mode: false,
                        custom_css: String::new(),
                    },
                },
                "SiteScriptletsUpdated",
            ),
            (HostEvent::ToggleStickyNotes, "ToggleStickyNotes"),
            (HostEvent::ToggleSiteControl, "ToggleSiteControl"),
            (
                HostEvent::McpPanelAuthChanged {
                    tab_id: Some(1),
                    authorized: true,
                    count: 1,
                    is_incognito: false,
                    error: None,
                },
                "McpPanelAuthChanged",
            ),
            (HostEvent::ToggleLocalAiDrawer, "ToggleLocalAiDrawer"),
            (
                HostEvent::LocalAiModelsResult {
                    ok: true,
                    models: vec!["llama3.2".to_string()],
                    error: None,
                },
                "LocalAiModelsResult",
            ),
            (
                HostEvent::LocalAiReply {
                    request_id: 1,
                    ok: true,
                    reply: "Hi".to_string(),
                    error: None,
                },
                "LocalAiReply",
            ),
        ];

        for (event, tag) in events {
            assert_event_roundtrip(event, tag);
        }
    }

    #[test]
    fn browser_settings_and_resource_stats_support_legacy_defaults() {
        let legacy_settings = r##"{
            "layout_mode": "top_bar",
            "accent_color": "#6c5ce7",
            "surface_color": "#151821",
            "glass_opacity": 0.8,
            "glass_blur_px": 20,
            "newtab_bg_type": "acrylic",
            "newtab_bg_value": ""
        }"##;
        let parsed: BrowserSettings = serde_json::from_str(legacy_settings).unwrap();
        assert!(!parsed.eco_mode);
        assert_eq!(parsed.auto_hibernate_minutes, 15);
        assert_eq!(parsed.backdrop_mode, BackdropMode::FrostedAcrylic);
        assert!(parsed.require_os_auth_for_passwords);
        assert!(parsed.index_page_content_fts);

        let legacy_event = r#"{
            "type": "ResourceStatsUpdated",
            "tabs": [],
            "active_count": 1,
            "hibernated_count": 0
        }"#;
        let decoded: HostEvent = serde_json::from_str(legacy_event).unwrap();
        match decoded {
            HostEvent::ResourceStatsUpdated {
                processes,
                total_ram_mb,
                process_count,
                eco_mode,
                auto_hibernate_minutes,
                ..
            } => {
                assert!(processes.is_empty());
                assert_eq!(total_ram_mb, 0.0);
                assert_eq!(process_count, 0);
                assert!(!eco_mode);
                assert_eq!(auto_hibernate_minutes, 15);
            }
            other => panic!("unexpected event variant: {other:?}"),
        }
    }
}
