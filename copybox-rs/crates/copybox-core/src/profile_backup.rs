use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::database::DatabaseService;
use crate::models::{now_iso_string, AppSettings, ClipboardItem, CustomTagItem};
use crate::settings::SettingsManager;
use crate::APP_VERSION;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ProfileBackupPackage {
    pub version: String,
    pub exported_at: String,
    pub custom_tags: Vec<CustomTagItem>,
    pub pinned_and_tagged_snippets: Vec<ClipboardItem>,
    pub deduplicate_on_copy: bool,
    pub max_history_count: i32,
    pub custom_privacy_blacklist: String,
    /// Legacy field kept so packages written by older builds still deserialize.
    /// Always exported as "System" and ignored on import (themes follow Windows light/dark).
    pub theme_mode: String,
    pub backdrop_material: String,
    pub enable_sound_effects: bool,
    pub auto_mask_sensitive_data: bool,
}

impl Default for ProfileBackupPackage {
    fn default() -> Self {
        Self {
            version: APP_VERSION.to_string(),
            exported_at: now_iso_string(),
            custom_tags: Vec::new(),
            pinned_and_tagged_snippets: Vec::new(),
            deduplicate_on_copy: true,
            max_history_count: 1000,
            custom_privacy_blacklist: String::new(),
            theme_mode: AppSettings::SYSTEM_THEME_MODE.to_string(),
            backdrop_material: "Default".to_string(),
            enable_sound_effects: false,
            auto_mask_sensitive_data: true,
        }
    }
}

pub fn export_package(
    file_path: &Path,
    settings_mgr: &SettingsManager,
    db: &DatabaseService,
) -> Result<(usize, usize, usize), Box<dyn std::error::Error>> {
    let s = &settings_mgr.settings;
    let tags = db.get_custom_tags()?;
    let snippets = db.get_pinned_and_tagged_text_items()?;

    let pkg = ProfileBackupPackage {
        version: APP_VERSION.to_string(),
        exported_at: now_iso_string(),
        custom_tags: tags,
        pinned_and_tagged_snippets: snippets,
        deduplicate_on_copy: s.deduplicate_on_copy,
        max_history_count: s.max_history_count,
        custom_privacy_blacklist: s.custom_privacy_blacklist.clone(),
        theme_mode: AppSettings::SYSTEM_THEME_MODE.to_string(),
        backdrop_material: s.backdrop_material.clone(),
        enable_sound_effects: s.enable_sound_effects,
        auto_mask_sensitive_data: s.auto_mask_sensitive_data,
    };

    let counts = (
        pkg.custom_tags.len(),
        pkg.pinned_and_tagged_snippets.len(),
        0,
    );
    let json = serde_json::to_string_pretty(&pkg)?;
    fs::write(file_path, json)?;
    Ok(counts)
}

pub fn import_package(
    file_path: &Path,
    settings_mgr: &mut SettingsManager,
    db: &DatabaseService,
) -> Result<(usize, usize, usize), Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(file_path)?;
    let pkg: ProfileBackupPackage = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;

    let added_snippets =
        db.merge_backup_tags_and_items(&pkg.custom_tags, &pkg.pinned_and_tagged_snippets)?;

    settings_mgr.settings.deduplicate_on_copy = pkg.deduplicate_on_copy;
    settings_mgr.settings.max_history_count = pkg.max_history_count;
    if !pkg.custom_privacy_blacklist.trim().is_empty() {
        settings_mgr.settings.custom_privacy_blacklist = pkg.custom_privacy_blacklist;
    }
    // `ThemeMode` from older packages is retired: palettes follow the Windows light/dark
    // setting now, so an imported preset must never resurrect the removed themes.
    if !pkg.backdrop_material.trim().is_empty() {
        settings_mgr.settings.backdrop_material = pkg.backdrop_material;
    }
    settings_mgr.settings.enable_sound_effects = pkg.enable_sound_effects;
    settings_mgr.settings.auto_mask_sensitive_data = pkg.auto_mask_sensitive_data;
    settings_mgr.settings.normalize_retired_settings();
    let _ = settings_mgr.save();

    Ok((pkg.custom_tags.len(), added_snippets, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "copybox_backup_test_{tag}_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_import_legacy_package_leaves_layout_and_theme_retired() {
        let dir = temp_dir("legacy_pkg");
        let db = DatabaseService::open(&dir).expect("open db");
        let mut mgr = SettingsManager::load_with_root(dir.clone());

        // Package written by a build that still had theme presets and layout modes.
        let legacy_pkg = r#"{
  "Version": "4.9.0",
  "ThemeMode": "Aurora",
  "WindowMode": "Sidebar",
  "CustomBackgroundImagePath": "C:\\old\\wallpaper.png",
  "BackdropMaterial": "Mica",
  "DeduplicateOnCopy": false,
  "MaxHistoryCount": 321,
  "AutoMaskSensitiveData": false,
  "EnableSoundEffects": true,
  "CustomTags": [],
  "PinnedAndTaggedSnippets": []
}"#;
        let pkg_path = dir.join("legacy.copybox.json");
        fs::write(&pkg_path, legacy_pkg).unwrap();

        let (tag_count, snippet_count, _) =
            import_package(&pkg_path, &mut mgr, &db).expect("import");
        assert_eq!(tag_count, 0);
        assert_eq!(snippet_count, 0);

        assert_eq!(mgr.settings.theme_mode, "System");
        assert_eq!(mgr.settings.window_mode, "Cursor");
        assert_eq!(mgr.settings.cursor_panel_style, "Compact");
        assert!(mgr.settings.custom_background_image_path.is_empty());
        // Imported non-theme preferences still apply.
        assert_eq!(mgr.settings.max_history_count, 321);
        assert!(!mgr.settings.deduplicate_on_copy);
        assert!(!mgr.settings.auto_mask_sensitive_data);
        assert!(mgr.settings.enable_sound_effects);
        assert_eq!(mgr.settings.backdrop_material, "Mica");
        // Tray icon is untouched by imports.
        assert!(mgr.settings.show_tray_icon);

        // And it stays retired after a reload of the persisted settings.
        let reloaded = SettingsManager::load_with_root(dir.clone());
        assert_eq!(reloaded.settings.theme_mode, "System");
        assert_eq!(reloaded.settings.window_mode, "Cursor");
        assert!(reloaded.settings.show_tray_icon);
        assert_eq!(reloaded.settings.max_history_count, 321);

        // A fresh export never carries a retired palette or wallpaper path.
        let export_path = dir.join("fresh.copybox.json");
        export_package(&export_path, &mgr, &db).expect("export");
        let exported = fs::read_to_string(&export_path).unwrap();
        assert!(exported.contains("\"ThemeMode\": \"System\""), "{exported}");
        assert!(!exported.contains("Aurora"), "{exported}");

        let _ = fs::remove_dir_all(&dir);
    }
}
