use std::collections::BTreeMap;

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    pub follow_app_directory: bool,
    pub storage_directory: String,

    pub hotkey_modifiers: String,
    pub hotkey_key: String,
    pub hotkey_bindings: BTreeMap<String, String>,

    pub window_mode: String,
    pub cursor_panel_style: String,
    pub cursor_anchor: String,
    pub prefer_text_caret: bool,
    pub auto_focus_search_on_open: bool,
    pub enable_window_animations: bool,
    pub sidebar_width_dip: i32,
    pub centered_width_dip: i32,
    pub centered_height_dip: i32,
    pub cursor_compact_width_dip: i32,
    pub cursor_compact_height_dip: i32,
    pub cursor_wide_width_dip: i32,
    pub cursor_wide_height_dip: i32,
    pub close_action: String,
    pub show_tray_icon: bool,
    pub double_click_action: String,
    pub hide_on_deactivate: bool,

    pub theme_mode: String,
    pub custom_background_image_path: String,
    pub background_overlay_opacity: f64,
    pub window_opacity: f64,
    pub font_size_percent: i32,

    pub language: String,

    pub ignore_password_managers: bool,
    pub custom_privacy_blacklist: String,
    pub deduplicate_on_copy: bool,
    pub auto_convert_image_to_web_p: bool,
    pub max_history_count: i32,
    pub start_with_windows: bool,
    pub portable_mode: bool,

    pub enable_fullscreen_dnd: bool,
    pub is_manual_dnd_mode: bool,
    pub dock_edge: String,
    pub sidebar_height_percent: i32,
    pub sidebar_vertical_align: String,
    pub monitor_strategy: String,
    pub auto_mask_sensitive_data: bool,
    pub enable_hover_preview: bool,
    pub multi_copy_separator: String,

    pub backdrop_material: String,
    pub enable_sound_effects: bool,
    pub scratchpad_content: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            follow_app_directory: true,
            storage_directory: String::new(),
            hotkey_modifiers: "Ctrl+Alt".to_string(),
            hotkey_key: "V".to_string(),
            hotkey_bindings: BTreeMap::new(),
            window_mode: Self::FIXED_WINDOW_MODE.to_string(),
            cursor_panel_style: Self::FIXED_CURSOR_PANEL_STYLE.to_string(),
            cursor_anchor: "NearCursor".to_string(),
            prefer_text_caret: true,
            auto_focus_search_on_open: false,
            enable_window_animations: true,
            sidebar_width_dip: 360,
            centered_width_dip: 860,
            centered_height_dip: 580,
            cursor_compact_width_dip: 360,
            cursor_compact_height_dip: 560,
            cursor_wide_width_dip: 780,
            cursor_wide_height_dip: 500,
            close_action: "MinimizeToTray".to_string(),
            show_tray_icon: true,
            double_click_action: "CopyOnly".to_string(),
            hide_on_deactivate: false,
            theme_mode: Self::SYSTEM_THEME_MODE.to_string(),
            custom_background_image_path: String::new(),
            background_overlay_opacity: 0.75,
            window_opacity: 0.92,
            font_size_percent: 100,
            language: "zh-CN".to_string(),
            ignore_password_managers: true,
            custom_privacy_blacklist: String::new(),
            deduplicate_on_copy: true,
            auto_convert_image_to_web_p: false,
            max_history_count: 1000,
            start_with_windows: false,
            portable_mode: true,
            enable_fullscreen_dnd: true,
            is_manual_dnd_mode: false,
            dock_edge: "Right".to_string(),
            sidebar_height_percent: 100,
            sidebar_vertical_align: "Center".to_string(),
            monitor_strategy: "FollowCursor".to_string(),
            auto_mask_sensitive_data: true,
            enable_hover_preview: true,
            multi_copy_separator: "\n".to_string(),
            backdrop_material: "Default".to_string(),
            enable_sound_effects: false,
            scratchpad_content: String::new(),
        }
    }
}

impl AppSettings {
    /// Retired layout knobs — the panel always follows the cursor.
    pub const FIXED_WINDOW_MODE: &'static str = "Cursor";
    /// Retired layout knobs — the panel is always the compact card list.
    pub const FIXED_CURSOR_PANEL_STYLE: &'static str = "Compact";
    /// Theme presets are retired; palettes follow the Windows light/dark setting.
    pub const SYSTEM_THEME_MODE: &'static str = "System";

    /// Rewrites retired settings loaded from older `settings.json` / backup files
    /// (sidebar & centered docking, wide panel, Aurora/Sunset/Ocean presets, custom wallpapers)
    /// so they can never reactivate a removed feature.
    ///
    /// Returns `true` when anything was rewritten, letting callers persist the normalized file.
    /// Unrelated preferences (`ShowTrayIcon`, clipboard history, hotkeys, ...) are left untouched.
    pub fn normalize_retired_settings(&mut self) -> bool {
        let mut changed = false;
        if !self.window_mode.eq_ignore_ascii_case(Self::FIXED_WINDOW_MODE) {
            self.window_mode = Self::FIXED_WINDOW_MODE.to_string();
            changed = true;
        }
        if !self.cursor_panel_style.eq_ignore_ascii_case(Self::FIXED_CURSOR_PANEL_STYLE) {
            self.cursor_panel_style = Self::FIXED_CURSOR_PANEL_STYLE.to_string();
            changed = true;
        }
        if !self.theme_mode.eq_ignore_ascii_case(Self::SYSTEM_THEME_MODE) {
            self.theme_mode = Self::SYSTEM_THEME_MODE.to_string();
            changed = true;
        }
        if !self.custom_background_image_path.trim().is_empty() {
            // Custom wallpapers belonged to the retired theme presets.
            self.custom_background_image_path = String::new();
            changed = true;
        }
        changed
    }

    // --- Layout compatibility shims -------------------------------------------
    // Kept so the host keeps compiling while the UI finishes dropping the retired
    // sidebar / centered / wide layouts; the values are intentionally constant.

    pub fn is_sidebar_mode(&self) -> bool {
        false
    }

    pub fn is_centered_mode(&self) -> bool {
        false
    }

    pub fn is_cursor_mode(&self) -> bool {
        true
    }

    pub fn cursor_uses_wide(&self) -> bool {
        false
    }

    pub fn uses_compact_layout(&self) -> bool {
        true
    }

    pub fn uses_wide_layout(&self) -> bool {
        false
    }

    pub fn reset_window_sizes(&mut self) {
        self.sidebar_width_dip = 360;
        self.centered_width_dip = 860;
        self.centered_height_dip = 580;
        self.cursor_compact_width_dip = 360;
        self.cursor_compact_height_dip = 560;
        self.cursor_wide_width_dip = 780;
        self.cursor_wide_height_dip = 500;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ClipboardItem {
    pub id: i64,
    pub item_type: String,
    pub content: String,
    pub summary: String,
    pub source_app: String,
    pub source_process: String,
    pub created_at: String,
    pub is_pinned: bool,
    pub char_count: i64,
    pub sha256: String,
    pub custom_tag: String,
    pub ocr_text: String,
    #[serde(skip)]
    pub full_image_path: String,
    #[serde(skip)]
    pub is_ocr_keyword_matched: bool,
}

impl Default for ClipboardItem {
    fn default() -> Self {
        Self {
            id: 0,
            item_type: "Text".to_string(),
            content: String::new(),
            summary: String::new(),
            source_app: String::new(),
            source_process: String::new(),
            created_at: now_iso_string(),
            is_pinned: false,
            char_count: 0,
            sha256: String::new(),
            custom_tag: String::new(),
            ocr_text: String::new(),
            full_image_path: String::new(),
            is_ocr_keyword_matched: false,
        }
    }
}

impl ClipboardItem {
    pub fn is_image(&self) -> bool {
        self.item_type.eq_ignore_ascii_case("Image")
    }

    pub fn is_code(&self) -> bool {
        self.item_type.eq_ignore_ascii_case("Code")
    }

    pub fn is_file(&self) -> bool {
        self.item_type.eq_ignore_ascii_case("File")
    }

    pub fn has_custom_tag(&self) -> bool {
        !self.custom_tag.trim().is_empty()
    }

    pub fn has_ocr_text(&self) -> bool {
        self.is_image() && !self.ocr_text.trim().is_empty()
    }

    pub fn parsed_created_at(&self) -> DateTime<Local> {
        parse_iso_datetime(&self.created_at).unwrap_or_else(Local::now)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct CustomTagItem {
    pub id: i64,
    pub tag_name: String,
    pub tag_icon: String,
    pub sort_order: i32,
    pub created_at: String,
}

impl Default for CustomTagItem {
    fn default() -> Self {
        Self {
            id: 0,
            tag_name: String::new(),
            tag_icon: "🏷️".to_string(),
            sort_order: 0,
            created_at: now_iso_string(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DbStats {
    pub db_size_bytes: u64,
    pub total_count: i64,
    pub pinned_count: i64,
    pub image_count: i64,
    pub images_size_bytes: u64,
}

pub fn now_iso_string() -> String {
    Local::now().to_rfc3339_opts(chrono::SecondsFormat::AutoSi, false)
}

pub fn parse_iso_datetime(raw: &str) -> Option<DateTime<Local>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Local));
    }
    for fmt in &[
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            if let Some(dt) = Local.from_local_datetime(&naive).single() {
                return Some(dt);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_show_tray_icon_defaults_true() {
        // Fresh installs show the tray icon so the app stays reachable after "hide to tray"
        assert!(AppSettings::default().show_tray_icon);
    }

    #[test]
    fn test_show_tray_icon_legacy_json_missing_property() {
        // Pre-existing settings.json without the new key must stay backward compatible
        let legacy_json = r#"{"WindowMode":"Sidebar","Language":"zh-CN","CloseAction":"MinimizeToTray"}"#;
        let s: AppSettings = serde_json::from_str(legacy_json).expect("legacy json");
        assert!(s.show_tray_icon);
        assert_eq!(s.close_action, "MinimizeToTray");
    }

    #[test]
    fn test_show_tray_icon_pascal_case_roundtrip_false() {
        let mut s = AppSettings::default();
        s.show_tray_icon = false;
        let json = serde_json::to_string(&s).expect("serialize");
        assert!(json.contains("\"ShowTrayIcon\":false"));
        let back: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert!(!back.show_tray_icon);
    }

    #[test]
    fn test_retired_layout_and_theme_defaults_are_fixed() {
        let s = AppSettings::default();
        assert_eq!(s.window_mode, AppSettings::FIXED_WINDOW_MODE);
        assert_eq!(s.cursor_panel_style, AppSettings::FIXED_CURSOR_PANEL_STYLE);
        assert_eq!(s.theme_mode, AppSettings::SYSTEM_THEME_MODE);
        assert!(s.custom_background_image_path.is_empty());
        // Compatibility helpers are constant regardless of the raw fields.
        assert!(s.is_cursor_mode());
        assert!(!s.is_sidebar_mode());
        assert!(!s.is_centered_mode());
        assert!(!s.cursor_uses_wide());
        assert!(s.uses_compact_layout());
        assert!(!s.uses_wide_layout());
    }

    #[test]
    fn test_legacy_layout_theme_and_wallpaper_are_normalized() {
        // A settings.json written by an older build that still had sidebar docking,
        // wide panels, Aurora theme presets and custom wallpapers.
        let legacy_json = r#"{
            "WindowMode": "Sidebar",
            "CursorPanelStyle": "Wide",
            "ThemeMode": "Aurora",
            "CustomBackgroundImagePath": "C:\\old\\wallpaper.png",
            "ShowTrayIcon": false,
            "SidebarWidthDip": 480,
            "CursorWideWidthDip": 1040,
            "MaxHistoryCount": 500,
            "Language": "zh-CN"
        }"#;
        let mut s: AppSettings = serde_json::from_str(legacy_json).expect("legacy json");
        assert!(s.normalize_retired_settings());

        assert_eq!(s.window_mode, "Cursor");
        assert_eq!(s.cursor_panel_style, "Compact");
        assert_eq!(s.theme_mode, "System");
        assert!(s.custom_background_image_path.is_empty());
        // Unrelated preferences survive untouched.
        assert!(!s.show_tray_icon);
        assert_eq!(s.max_history_count, 500);
        assert_eq!(s.language, "zh-CN");
        assert!(s.is_cursor_mode());
        assert!(s.uses_compact_layout());
        assert!(!s.uses_wide_layout());

        // Normalization is idempotent and reports no further changes.
        assert!(!s.normalize_retired_settings());
    }

    #[test]
    fn test_normalization_keeps_tray_icon_and_clipboard_prefs_roundtrip() {
        let legacy_json = r#"{
            "WindowMode": "Centered",
            "ThemeMode": "Ocean",
            "ShowTrayIcon": true,
            "CloseAction": "MinimizeToTray",
            "DeduplicateOnCopy": false,
            "AutoMaskSensitiveData": false
        }"#;
        let mut s: AppSettings = serde_json::from_str(legacy_json).expect("legacy json");
        s.normalize_retired_settings();
        let json = serde_json::to_string(&s).expect("serialize");
        assert!(json.contains("\"ShowTrayIcon\":true"));
        let back: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert!(back.show_tray_icon);
        assert_eq!(back.close_action, "MinimizeToTray");
        assert!(!back.deduplicate_on_copy);
        assert!(!back.auto_mask_sensitive_data);
        assert_eq!(back.window_mode, "Cursor");
        assert_eq!(back.cursor_panel_style, "Compact");
        assert_eq!(back.theme_mode, "System");
    }
}
