// --- Configuración persistente y cálculo de layout dinámico ---

use wry::Rect;
use wry::dpi::{PhysicalPosition, PhysicalSize};

use crate::ipc::{BackdropMode, BackgroundMode, BrowserSettings, UiLayoutMode};
use crate::storage::Storage;

pub const SETTING_BROWSER_CONFIG: &str = "browser_settings";
pub const TOP_BAR_HEIGHT: f64 = 78.0;
pub const COMPACT_TOP_HEIGHT: f64 = 44.0;
pub const BOOKMARKS_BAR_HEIGHT: f64 = 30.0;
pub const SIDEBAR_EXPANDED_WIDTH: f64 = 240.0;
pub const SIDEBAR_COLLAPSED_WIDTH: f64 = 56.0;

pub struct SettingsManager {
    current: BrowserSettings,
}

impl SettingsManager {
    // --- Carga y persistencia ---

    pub fn load(storage: &Storage) -> Self {
        storage.migrate_settings_schema();
        let current = storage
            .get_setting(SETTING_BROWSER_CONFIG)
            .ok()
            .flatten()
            .map(|json| parse_settings_json_tolerant(&json))
            .map(sanitize_settings)
            .unwrap_or_default();

        storage.sync_settings_columns(
            SETTING_BROWSER_CONFIG,
            &current.language,
            current.onboarding_completed,
            current.transparent_mode,
            &current.theme_accent,
            &current.startup_mode,
        );
        storage.sync_browser_8a_columns(
            SETTING_BROWSER_CONFIG,
            current.hardware_acceleration,
            current.webrtc_ip_protection,
            &current.search_engine,
            &current.custom_search_url,
            &current.startup_behavior,
        );
        storage.sync_browser_8b_columns(
            SETTING_BROWSER_CONFIG,
            current.ai_enabled,
            &current.ai_provider,
            &current.ai_endpoint,
            &current.ai_model,
        );
        storage.sync_browser_8c_columns(
            SETTING_BROWSER_CONFIG,
            current.vertical_tabs,
            current.vertical_tabs_collapsed,
        );
        storage.sync_browser_9a_columns(SETTING_BROWSER_CONFIG, current.smartscreen_enabled);
        storage.sync_browser_9c_columns(
            SETTING_BROWSER_CONFIG,
            current.notes_dir.as_deref().unwrap_or(""),
        );

        Self { current }
    }

    pub fn get(&self) -> &BrowserSettings {
        &self.current
    }

    pub fn update(&mut self, storage: &Storage, next: BrowserSettings) -> BrowserSettings {
        let sanitized = sanitize_settings(next);
        if let Ok(json) = serde_json::to_string(&sanitized) {
            let _ = storage.set_setting(SETTING_BROWSER_CONFIG, &json);
        }
        storage.sync_settings_columns(
            SETTING_BROWSER_CONFIG,
            &sanitized.language,
            sanitized.onboarding_completed,
            sanitized.transparent_mode,
            &sanitized.theme_accent,
            &sanitized.startup_mode,
        );
        storage.sync_browser_8a_columns(
            SETTING_BROWSER_CONFIG,
            sanitized.hardware_acceleration,
            sanitized.webrtc_ip_protection,
            &sanitized.search_engine,
            &sanitized.custom_search_url,
            &sanitized.startup_behavior,
        );
        storage.sync_browser_8b_columns(
            SETTING_BROWSER_CONFIG,
            sanitized.ai_enabled,
            &sanitized.ai_provider,
            &sanitized.ai_endpoint,
            &sanitized.ai_model,
        );
        storage.sync_browser_8c_columns(
            SETTING_BROWSER_CONFIG,
            sanitized.vertical_tabs,
            sanitized.vertical_tabs_collapsed,
        );
        storage.sync_browser_9a_columns(SETTING_BROWSER_CONFIG, sanitized.smartscreen_enabled);
        storage.sync_browser_9c_columns(
            SETTING_BROWSER_CONFIG,
            sanitized.notes_dir.as_deref().unwrap_or(""),
        );
        self.current = sanitized.clone();
        sanitized
    }

    pub fn set_background_file(&mut self, storage: &Storage, path: String) -> BrowserSettings {
        let lower = path.to_ascii_lowercase();
        let mut next = self.current.clone();
        next.newtab_bg_type = if lower.ends_with(".mp4") || lower.ends_with(".webm") {
            BackgroundMode::Video
        } else {
            BackgroundMode::Image
        };
        next.newtab_bg_value = path;
        self.update(storage, next)
    }

    pub fn set_backdrop_mode(&mut self, storage: &Storage, mode: BackdropMode) -> BrowserSettings {
        let mut next = self.current.clone();
        next.backdrop_mode = mode;
        sync_backdrop_fields(&mut next);
        self.update(storage, next)
    }

    pub fn set_file_manager_path(
        &mut self,
        storage: &Storage,
        path: Option<String>,
    ) -> BrowserSettings {
        let mut next = self.current.clone();
        next.file_manager_path = path;
        self.update(storage, next)
    }

    pub fn set_notes_dir(&mut self, storage: &Storage, path: Option<String>) -> BrowserSettings {
        let mut next = self.current.clone();
        next.notes_dir = path;
        self.update(storage, next)
    }

    // --- Geometría de layout ---

    pub fn window_rects_physical(
        &self,
        size: tao::dpi::PhysicalSize<u32>,
        scale: f64,
    ) -> (PhysRect, PhysRect) {
        compute_window_rects_physical(
            self.current.layout_mode,
            self.current.sidebar_collapsed,
            self.current.show_bookmarks_bar,
            size.width,
            size.height,
            scale,
        )
    }

    #[cfg(test)]
    pub fn content_area(&self, width: f64, height: f64) -> (f64, f64, f64, f64) {
        let extra = self.bookmarks_bar_extra();
        match self.current.layout_mode {
            UiLayoutMode::TopBar => {
                let top = TOP_BAR_HEIGHT + extra;
                (0.0, top, width.max(1.0), (height - top).max(0.0))
            }
            UiLayoutMode::CompactTop => {
                let top = COMPACT_TOP_HEIGHT + extra;
                (0.0, top, width.max(1.0), (height - top).max(0.0))
            }
            UiLayoutMode::SidebarLeft => {
                let sw = if self.current.sidebar_collapsed {
                    SIDEBAR_COLLAPSED_WIDTH
                } else {
                    SIDEBAR_EXPANDED_WIDTH
                };
                (sw, 0.0, (width - sw).max(0.0), height.max(1.0))
            }
        }
    }

    pub fn content_area_physical(
        &self,
        size: tao::dpi::PhysicalSize<u32>,
        scale: f64,
    ) -> (f64, f64, f64, f64) {
        let content = self.window_rects_physical(size, scale).1;
        (
            content.x as f64,
            content.y as f64,
            content.width as f64,
            content.height as f64,
        )
    }

    pub fn bookmarks_bar_extra(&self) -> f64 {
        if self.current.show_bookmarks_bar
            && !matches!(self.current.layout_mode, UiLayoutMode::SidebarLeft)
        {
            BOOKMARKS_BAR_HEIGHT
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl PhysRect {
    pub fn to_wry_rect(self) -> Rect {
        Rect {
            position: PhysicalPosition::new(self.x, self.y).into(),
            size: PhysicalSize::new(self.width, self.height).into(),
        }
    }
}

pub fn compute_window_rects_physical(
    layout_mode: UiLayoutMode,
    sidebar_collapsed: bool,
    show_bookmarks_bar: bool,
    client_w: u32,
    client_h: u32,
    scale: f64,
) -> (PhysRect, PhysRect) {
    let w = client_w.max(1);
    let h = client_h.max(1);
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let extra = if show_bookmarks_bar && !matches!(layout_mode, UiLayoutMode::SidebarLeft) {
        BOOKMARKS_BAR_HEIGHT
    } else {
        0.0
    };

    match layout_mode {
        UiLayoutMode::TopBar => {
            let bar_h = (((TOP_BAR_HEIGHT + extra) * s).round().max(1.0) as u32).min(h);
            (
                PhysRect {
                    x: 0,
                    y: 0,
                    width: w,
                    height: bar_h,
                },
                PhysRect {
                    x: 0,
                    y: bar_h as i32,
                    width: w,
                    height: h.saturating_sub(bar_h),
                },
            )
        }
        UiLayoutMode::CompactTop => {
            let bar_h = (((COMPACT_TOP_HEIGHT + extra) * s).round().max(1.0) as u32).min(h);
            (
                PhysRect {
                    x: 0,
                    y: 0,
                    width: w,
                    height: bar_h,
                },
                PhysRect {
                    x: 0,
                    y: bar_h as i32,
                    width: w,
                    height: h.saturating_sub(bar_h),
                },
            )
        }
        UiLayoutMode::SidebarLeft => {
            let side = if sidebar_collapsed {
                SIDEBAR_COLLAPSED_WIDTH
            } else {
                SIDEBAR_EXPANDED_WIDTH
            };
            let bar_w = ((side * s).round().max(1.0) as u32).min(w);
            (
                PhysRect {
                    x: 0,
                    y: 0,
                    width: bar_w,
                    height: h,
                },
                PhysRect {
                    x: bar_w as i32,
                    y: 0,
                    width: w.saturating_sub(bar_w),
                    height: h,
                },
            )
        }
    }
}

pub fn infer_backdrop_mode(transparent_mode: bool, bg_type: BackgroundMode) -> BackdropMode {
    if !transparent_mode || matches!(bg_type, BackgroundMode::Solid | BackgroundMode::Gradient) {
        BackdropMode::Solid
    } else if bg_type == BackgroundMode::Transparent {
        BackdropMode::PureTransparent
    } else {
        BackdropMode::FrostedAcrylic
    }
}

pub fn sync_backdrop_fields(settings: &mut BrowserSettings) {
    settings.transparent_mode = settings.backdrop_mode != BackdropMode::Solid;
    if !matches!(
        settings.newtab_bg_type,
        BackgroundMode::Image | BackgroundMode::Video
    ) {
        settings.newtab_bg_type = match settings.backdrop_mode {
            BackdropMode::Solid => {
                if settings.newtab_bg_type == BackgroundMode::Gradient {
                    BackgroundMode::Gradient
                } else {
                    BackgroundMode::Solid
                }
            }
            BackdropMode::FrostedAcrylic => BackgroundMode::Acrylic,
            BackdropMode::PureTransparent => BackgroundMode::Transparent,
        };
    }
}

pub fn parse_settings_json_tolerant(raw: &str) -> BrowserSettings {
    let raw_value = serde_json::from_str::<serde_json::Value>(raw).ok();
    let has_explicit_backdrop = raw_value
        .as_ref()
        .and_then(|v| v.as_object())
        .and_then(|obj| obj.get("backdrop_mode"))
        .map(|v| !v.is_null())
        .unwrap_or(false);

    let mut parsed = if let Ok(ok) = serde_json::from_str::<BrowserSettings>(raw) {
        ok
    } else {
        let mut base = serde_json::to_value(BrowserSettings::default())
            .unwrap_or_else(|_| serde_json::json!({}));
        if let (Some(base_obj), Some(serde_json::Value::Object(incoming))) =
            (base.as_object_mut(), raw_value)
        {
            for (key, value) in incoming {
                if !value.is_null() {
                    base_obj.insert(key, value);
                }
            }
        }
        serde_json::from_value::<BrowserSettings>(base).unwrap_or_default()
    };

    if !has_explicit_backdrop {
        parsed.backdrop_mode = infer_backdrop_mode(parsed.transparent_mode, parsed.newtab_bg_type);
    }
    parsed
}

pub fn sanitize_settings(mut settings: BrowserSettings) -> BrowserSettings {
    if !settings.glass_opacity.is_finite() {
        settings.glass_opacity = 0.80;
    }
    settings.glass_opacity = settings.glass_opacity.clamp(0.0, 1.0);
    settings.glass_blur_px = settings.glass_blur_px.min(32);
    settings.tiling_gap_px = settings.tiling_gap_px.min(16);
    if settings.accent_color.trim().is_empty() {
        settings.accent_color = "#6c5ce7".to_string();
    }
    if settings.surface_color.trim().is_empty() {
        settings.surface_color = "#151821".to_string();
    }
    settings.file_manager_path = settings
        .file_manager_path
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    settings.notes_dir = settings
        .notes_dir
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    if settings.mcp_port == 0 {
        settings.mcp_port = crate::mcp::DEFAULT_MCP_PORT;
    }
    let provider = crate::local_ai::AiProvider::parse(&settings.ai_provider);
    settings.ai_provider = provider.as_str().to_string();
    settings.ai_endpoint =
        crate::local_ai::normalize_endpoint(provider, &settings.ai_endpoint)
            .unwrap_or_else(|_| provider.default_endpoint().to_string());
    settings.ai_model = settings
        .ai_model
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect();
    let lang = settings.language.trim().to_ascii_lowercase();
    settings.language = if lang == "es" {
        "es".to_string()
    } else {
        "en".to_string()
    };
    let startup = settings.startup_mode.trim().to_ascii_lowercase();
    let behavior = settings.startup_behavior.trim().to_ascii_lowercase();
    if behavior == "restore_session" || (behavior != "new_tab" && startup == "restore") {
        settings.startup_behavior = "restore_session".to_string();
        settings.startup_mode = "restore".to_string();
    } else if startup == "restore" && behavior == "new_tab" {
        settings.startup_behavior = "restore_session".to_string();
    } else {
        settings.startup_behavior = "new_tab".to_string();
        settings.startup_mode = "newtab".to_string();
    }
    let engine = settings.search_engine.trim().to_ascii_lowercase();
    settings.search_engine = match engine.as_str() {
        "google" | "duckduckgo" | "brave" | "startpage" | "qwant" | "bing" | "ecosia"
        | "custom" => engine,
        _ => "google".to_string(),
    };
    let custom_url = settings.custom_search_url.trim().to_string();
    if crate::security::is_valid_custom_search_url(&custom_url) {
        settings.custom_search_url = custom_url;
    } else {
        settings.custom_search_url = String::new();
        if settings.search_engine == "custom" {
            settings.search_engine = "google".to_string();
        }
    }
    if settings.theme_accent.trim().is_empty() {
        settings.theme_accent = "#6c5ce7".to_string();
    }
    sync_backdrop_fields(&mut settings);
    settings.auto_hibernate_minutes = settings.auto_hibernate_minutes.clamp(1, 240);
    settings
}

// --- Pruebas unitarias de configuración y layout ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_glass_parameters() {
        let settings = BrowserSettings {
            glass_opacity: 2.5,
            glass_blur_px: 99,
            ..Default::default()
        };
        let clean = sanitize_settings(settings);
        assert_eq!(clean.glass_opacity, 1.0);
        assert_eq!(clean.glass_blur_px, 32);
    }

    #[test]
    fn migrates_legacy_settings_json_with_i18n_and_onboarding_defaults() {
        let legacy = r##"{
            "layout_mode": "top_bar",
            "accent_color": "#8ab4f8",
            "surface_color": "#14161c",
            "glass_opacity": 0.3,
            "glass_blur_px": 14,
            "newtab_bg_type": "acrylic",
            "newtab_bg_value": ""
        }"##;
        let parsed: BrowserSettings = serde_json::from_str(legacy).unwrap();
        let clean = sanitize_settings(parsed);
        assert_eq!(clean.language, "en");
        assert!(!clean.onboarding_completed);
        assert!(clean.transparent_mode);
        assert_eq!(clean.theme_accent, "#6c5ce7");
        assert_eq!(clean.startup_mode, "newtab");
        assert!(!clean.eco_mode);
        assert_eq!(clean.auto_hibernate_minutes, 15);
    }

    #[test]
    fn sanitizes_auto_hibernate_minutes() {
        assert_eq!(
            sanitize_settings(BrowserSettings {
                auto_hibernate_minutes: 0,
                ..Default::default()
            })
            .auto_hibernate_minutes,
            1
        );
        assert_eq!(
            sanitize_settings(BrowserSettings {
                auto_hibernate_minutes: 15,
                ..Default::default()
            })
            .auto_hibernate_minutes,
            15
        );
        assert_eq!(
            sanitize_settings(BrowserSettings {
                auto_hibernate_minutes: 500,
                ..Default::default()
            })
            .auto_hibernate_minutes,
            240
        );
    }

    #[test]
    fn migrates_legacy_sqlite_table_and_null_json_fields_safely() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO settings (key, value) VALUES (
               'browser_settings',
               '{\"layout_mode\":\"compact_top\",\"accent_color\":\"#34d399\",\"surface_color\":\"#0d1a16\",\"glass_opacity\":0.4,\"glass_blur_px\":12,\"newtab_bg_type\":\"acrylic\",\"newtab_bg_value\":\"\",\"language\":null,\"onboarding_completed\":null}'
             );",
        )
        .unwrap();
        drop(conn);

        let storage = Storage::open_in_memory().unwrap();
        storage.migrate_settings_schema();
        storage.migrate_settings_schema();
        storage
            .set_setting(
                SETTING_BROWSER_CONFIG,
                r##"{"layout_mode":"compact_top","accent_color":"#34d399","language":null,"onboarding_completed":null}"##,
            )
            .unwrap();
        let manager = SettingsManager::load(&storage);
        assert_eq!(manager.get().layout_mode, UiLayoutMode::CompactTop);
        assert_eq!(manager.get().accent_color, "#34d399");
        assert_eq!(manager.get().language, "en");
        assert!(!manager.get().onboarding_completed);
        assert!(manager.get().transparent_mode);
        assert_eq!(manager.get().theme_accent, "#6c5ce7");
        assert_eq!(manager.get().startup_mode, "newtab");
    }

    #[test]
    fn computes_content_area_for_all_layouts() {
        let mut manager = SettingsManager {
            current: BrowserSettings::default(),
        };
        assert_eq!(
            manager.content_area(1280.0, 800.0),
            (0.0, 78.0, 1280.0, 722.0)
        );

        manager.current.layout_mode = UiLayoutMode::CompactTop;
        assert_eq!(
            manager.content_area(1280.0, 800.0),
            (0.0, 44.0, 1280.0, 756.0)
        );

        manager.current.layout_mode = UiLayoutMode::SidebarLeft;
        manager.current.sidebar_collapsed = false;
        assert_eq!(
            manager.content_area(1280.0, 800.0),
            (240.0, 0.0, 1040.0, 800.0)
        );

        manager.current.sidebar_collapsed = true;
        assert_eq!(
            manager.content_area(1280.0, 800.0),
            (56.0, 0.0, 1224.0, 800.0)
        );

        manager.current.show_bookmarks_bar = true;
        assert_eq!(
            manager.content_area(1280.0, 800.0),
            (56.0, 0.0, 1224.0, 800.0)
        );

        manager.current.layout_mode = UiLayoutMode::TopBar;
        assert_eq!(
            manager.content_area(1280.0, 800.0),
            (0.0, 108.0, 1280.0, 692.0)
        );

        manager.current.layout_mode = UiLayoutMode::CompactTop;
        assert_eq!(
            manager.content_area(1280.0, 800.0),
            (0.0, 74.0, 1280.0, 726.0)
        );
    }

    #[test]
    fn vertical_tabs_and_ai_drawer_coexist_with_min_content_width() {
        let mut manager = SettingsManager {
            current: BrowserSettings::default(),
        };
        manager.current.show_bookmarks_bar = false;
        assert_eq!(
            manager.window_rects_physical(PhysicalSize::new(1280, 800), 1.0).1,
            PhysRect {
                x: 0,
                y: 78,
                width: 1280,
                height: 722,
            }
        );

        manager.current.layout_mode = UiLayoutMode::SidebarLeft;
        manager.current.sidebar_collapsed = false;
        let (chrome, content) =
            manager.window_rects_physical(PhysicalSize::new(1280, 800), 1.0);
        assert_eq!(chrome, PhysRect { x: 0, y: 0, width: 240, height: 800 });
        assert_eq!(content, PhysRect { x: 240, y: 0, width: 1040, height: 800 });

        manager.current.sidebar_collapsed = true;
        let (collapsed_chrome, collapsed_content) =
            manager.window_rects_physical(PhysicalSize::new(1280, 800), 1.0);
        assert_eq!(collapsed_chrome, PhysRect { x: 0, y: 0, width: 56, height: 800 });
        assert_eq!(
            collapsed_content,
            PhysRect { x: 56, y: 0, width: 1224, height: 800 }
        );

        // Simulate right-side AI drawer (360px) on top of expanded sidebar (240px).
        manager.current.sidebar_collapsed = false;
        let (_, base_content) =
            manager.window_rects_physical(PhysicalSize::new(1280, 800), 1.0);
        let drawer_w = (360_i64).min((i64::from(base_content.width) - 320).max(0)) as u32;
        assert_eq!(drawer_w, 360);
        assert_eq!(base_content.width - drawer_w, 680);
        assert!(base_content.width - drawer_w >= 320);

        // Narrow window preserves at least 320px for BSP/content area.
        let (_, narrow_content) =
            manager.window_rects_physical(PhysicalSize::new(800, 600), 1.0);
        let narrow_drawer_w = (360_i64).min((i64::from(narrow_content.width) - 320).max(0)) as u32;
        assert_eq!(narrow_content.width - narrow_drawer_w, 320);
    }

    #[test]
    fn backdrop_mode_roundtrips_and_css_attr_matches() {
        for (mode, expected_json, expected_css) in [
            (BackdropMode::Solid, "\"solid\"", "solid"),
            (
                BackdropMode::FrostedAcrylic,
                "\"frosted_acrylic\"",
                "acrylic",
            ),
            (
                BackdropMode::PureTransparent,
                "\"pure_transparent\"",
                "transparent",
            ),
        ] {
            let encoded = serde_json::to_string(&mode).unwrap();
            assert_eq!(encoded, expected_json);
            let decoded: BackdropMode = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, mode);
            assert_eq!(mode.as_css_attr(), expected_css);
        }
    }

    #[test]
    fn migrates_legacy_backdrop_mode_from_json() {
        let solid_flag = parse_settings_json_tolerant(
            r#"{"transparent_mode":false,"newtab_bg_type":"acrylic"}"#,
        );
        assert_eq!(solid_flag.backdrop_mode, BackdropMode::Solid);
        let solid_clean = sanitize_settings(solid_flag);
        assert!(!solid_clean.transparent_mode);
        assert_eq!(solid_clean.newtab_bg_type, BackgroundMode::Solid);

        let solid_bg =
            parse_settings_json_tolerant(r#"{"transparent_mode":true,"newtab_bg_type":"solid"}"#);
        assert_eq!(solid_bg.backdrop_mode, BackdropMode::Solid);

        let gradient_bg = parse_settings_json_tolerant(
            r#"{"transparent_mode":true,"newtab_bg_type":"gradient"}"#,
        );
        assert_eq!(gradient_bg.backdrop_mode, BackdropMode::Solid);
        assert_eq!(
            sanitize_settings(gradient_bg).newtab_bg_type,
            BackgroundMode::Gradient
        );

        let pure_transparent = parse_settings_json_tolerant(
            r#"{"transparent_mode":true,"newtab_bg_type":"transparent"}"#,
        );
        assert_eq!(
            pure_transparent.backdrop_mode,
            BackdropMode::PureTransparent
        );
        assert!(sanitize_settings(pure_transparent).transparent_mode);

        let default_acrylic = parse_settings_json_tolerant(r#"{"newtab_bg_type":"acrylic"}"#);
        assert_eq!(default_acrylic.backdrop_mode, BackdropMode::FrostedAcrylic);

        let explicit = parse_settings_json_tolerant(
            r#"{"backdrop_mode":"pure_transparent","transparent_mode":false,"newtab_bg_type":"solid"}"#,
        );
        assert_eq!(explicit.backdrop_mode, BackdropMode::PureTransparent);
        let explicit_clean = sanitize_settings(explicit);
        assert!(explicit_clean.transparent_mode);
        assert_eq!(explicit_clean.newtab_bg_type, BackgroundMode::Transparent);
    }

    #[test]
    fn sync_backdrop_fields_preserves_image_and_video_and_persists() {
        let storage = Storage::open_in_memory().unwrap();
        let mut manager = SettingsManager::load(&storage);

        let with_img = manager.set_background_file(&storage, "C:\\wall\\bg.png".to_string());
        assert_eq!(with_img.newtab_bg_type, BackgroundMode::Image);

        let solid = manager.set_backdrop_mode(&storage, BackdropMode::Solid);
        assert_eq!(solid.backdrop_mode, BackdropMode::Solid);
        assert!(!solid.transparent_mode);
        assert_eq!(solid.newtab_bg_type, BackgroundMode::Image);

        let pure = manager.set_backdrop_mode(&storage, BackdropMode::PureTransparent);
        assert_eq!(pure.backdrop_mode, BackdropMode::PureTransparent);
        assert!(pure.transparent_mode);
        assert_eq!(pure.newtab_bg_type, BackgroundMode::Image);

        let with_vid = manager.set_background_file(&storage, "C:\\wall\\loop.mp4".to_string());
        assert_eq!(with_vid.newtab_bg_type, BackgroundMode::Video);
        let acrylic = manager.set_backdrop_mode(&storage, BackdropMode::FrostedAcrylic);
        assert_eq!(acrylic.backdrop_mode, BackdropMode::FrostedAcrylic);
        assert_eq!(acrylic.newtab_bg_type, BackgroundMode::Video);

        let reloaded = SettingsManager::load(&storage);
        assert_eq!(reloaded.get().backdrop_mode, BackdropMode::FrostedAcrylic);
        assert_eq!(reloaded.get().newtab_bg_type, BackgroundMode::Video);
    }

    #[test]
    fn solid_mode_stays_solid_across_color_and_bg_updates() {
        let storage = Storage::open_in_memory().unwrap();
        let mut manager = SettingsManager::load(&storage);

        let base = manager.set_backdrop_mode(&storage, BackdropMode::Solid);
        assert_eq!(base.backdrop_mode, BackdropMode::Solid);
        assert!(!base.transparent_mode);

        for (bg_type, bg_val, surface, accent) in [
            (BackgroundMode::Solid, "#1d2230", "#1d2230", "#38bdf8"),
            (
                BackgroundMode::Gradient,
                "linear-gradient(135deg, #0f172a, #312e81)",
                "#0f172a",
                "#10b981",
            ),
            (
                BackgroundMode::Image,
                "C:\\wall\\dark.png",
                "#14161c",
                "#f43f5e",
            ),
        ] {
            let mut next = manager.get().clone();
            next.newtab_bg_type = bg_type;
            next.newtab_bg_value = bg_val.to_string();
            next.surface_color = surface.to_string();
            next.accent_color = accent.to_string();
            next.theme_accent = accent.to_string();
            let updated = manager.update(&storage, next);
            assert_eq!(updated.backdrop_mode, BackdropMode::Solid);
            assert!(!updated.transparent_mode);
            assert_eq!(updated.newtab_bg_type, bg_type);
            assert_eq!(updated.newtab_bg_value, bg_val);
            assert_eq!(updated.surface_color, surface);
            assert_eq!(updated.accent_color, accent);
        }
    }

    #[test]
    fn preserves_require_os_auth_default_and_explicit_value() {
        let legacy = parse_settings_json_tolerant(r#"{"layout_mode":"top_bar"}"#);
        assert!(legacy.require_os_auth_for_passwords);
        assert!(sanitize_settings(legacy).require_os_auth_for_passwords);

        let null_field = parse_settings_json_tolerant(
            r#"{"layout_mode":"top_bar","require_os_auth_for_passwords":null}"#,
        );
        assert!(null_field.require_os_auth_for_passwords);

        let disabled = parse_settings_json_tolerant(
            r#"{"layout_mode":"top_bar","require_os_auth_for_passwords":false}"#,
        );
        assert!(!disabled.require_os_auth_for_passwords);
        assert!(!sanitize_settings(disabled).require_os_auth_for_passwords);
    }
}
