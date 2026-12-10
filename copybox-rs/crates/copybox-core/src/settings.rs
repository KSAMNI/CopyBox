use std::fs;
use std::path::{Path, PathBuf};

use crate::models::AppSettings;
use crate::theme::normalize_window_opacity;

pub fn get_app_root_directory() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.exists() {
                return dir.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn get_local_app_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(get_app_root_directory)
}

pub fn get_default_storage_path_for(app_root: &Path) -> PathBuf {
    let test_file = app_root.join(".write_test.tmp");
    if fs::write(&test_file, b"ok").is_ok() {
        let _ = fs::remove_file(&test_file);
        return app_root.to_path_buf();
    }
    get_local_app_data_dir().join("CopyBox").join("Data")
}

fn normalize_path_str(p: &str) -> String {
    p.trim_end_matches(['\\', '/']).to_ascii_lowercase()
}

pub struct SettingsManager {
    app_root: PathBuf,
    pub settings: AppSettings,
}

impl SettingsManager {
    pub fn load_default() -> Self {
        Self::load_with_root(get_app_root_directory())
    }

    pub fn load_with_root(app_root: PathBuf) -> Self {
        let settings = load_settings_from_root(&app_root);
        let mut mgr = Self { app_root, settings };
        mgr.ensure_storage_directory_ready();
        mgr
    }

    pub fn portable_config_path(&self) -> PathBuf {
        self.app_root.join("settings.json")
    }

    pub fn storage_dir(&self) -> PathBuf {
        PathBuf::from(&self.settings.storage_directory)
    }

    pub fn ensure_storage_directory_ready(&mut self) {
        if self.settings.follow_app_directory || self.settings.storage_directory.trim().is_empty() {
            let def = get_default_storage_path_for(&self.app_root);
            self.settings.storage_directory = def.to_string_lossy().into_owned();
        }
        let dir = PathBuf::from(&self.settings.storage_directory);
        let _ = fs::create_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("images"));
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.settings_sanitize_write(&self.portable_config_path())
    }

    fn settings_sanitize_write(&self, target: &Path) -> std::io::Result<()> {
        let mut copy = self.settings.clone();
        copy.window_opacity = normalize_window_opacity(copy.window_opacity);
        // Never persist retired layouts (sidebar/centered/wide) or theme presets.
        copy.normalize_retired_settings();
        let json = serde_json::to_string_pretty(&copy)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

        let write_atomic = |path: &Path| -> std::io::Result<()> {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let tmp = path.with_extension("json.tmp");
            fs::write(&tmp, &json)?;
            fs::rename(&tmp, path)
        };

        if write_atomic(target).is_ok() {
            return Ok(());
        }
        let fallback = get_local_app_data_dir().join("CopyBox").join("settings.json");
        write_atomic(&fallback)
    }

    pub fn set_follow_app_directory(&mut self, follow: bool, migrate: bool) -> bool {
        self.settings.follow_app_directory = follow;
        if follow {
            let app_storage = get_default_storage_path_for(&self.app_root);
            let app_storage_str = app_storage.to_string_lossy().into_owned();
            if normalize_path_str(&app_storage_str) != normalize_path_str(&self.settings.storage_directory) {
                return self.update_storage_directory(&app_storage_str, migrate);
            }
        }
        let _ = self.save();
        false
    }

    pub fn update_storage_directory(&mut self, new_path: &str, migrate: bool) -> bool {
        let trimmed = new_path.trim().trim_end_matches(['\\', '/']);
        if trimmed.is_empty() {
            return false;
        }
        let old_dir = self.settings.storage_directory.trim().trim_end_matches(['\\', '/']).to_string();
        if normalize_path_str(trimmed) == normalize_path_str(&old_dir) {
            return false;
        }

        let new_pb = PathBuf::from(trimmed);
        if fs::create_dir_all(&new_pb).is_err() {
            return false;
        }
        let _ = fs::create_dir_all(new_pb.join("images"));

        if migrate && !old_dir.is_empty() {
            try_migrate_directory_contents(Path::new(&old_dir), &new_pb);
        }

        self.settings.storage_directory = trimmed.to_string();
        let _ = self.save();
        true
    }
}

fn load_settings_from_root(app_root: &Path) -> AppSettings {
    let local_config = app_root.join("settings.json");
    let legacy_copybox_cfg = get_local_app_data_dir().join("CopyBox").join("settings.json");
    let legacy_clipvault_cfg = get_local_app_data_dir().join("ClipVault").join("settings.json");
    let legacy_data_1 = get_local_app_data_dir().join("CopyBox").join("Data");
    let legacy_data_2 = get_local_app_data_dir().join("ClipVault").join("Data");

    let (target_file, loaded_from_legacy) = if local_config.exists() {
        (local_config.clone(), false)
    } else if legacy_copybox_cfg.exists() {
        (legacy_copybox_cfg, true)
    } else if legacy_clipvault_cfg.exists() {
        (legacy_clipvault_cfg, true)
    } else {
        (local_config.clone(), false)
    };

    if target_file.exists() {
        if let Ok(raw_json) = fs::read_to_string(&target_file) {
            // Strip optional UTF-8 BOM from C# files
            let json = raw_json.trim_start_matches('\u{feff}');
            if let Ok(mut settings) = serde_json::from_str::<AppSettings>(json) {
                settings.window_opacity = normalize_window_opacity(settings.window_opacity);
                settings.portable_mode = true;
                // Retired layouts/theme presets/custom wallpapers must never come back on load.
                let retired_settings_changed = settings.normalize_retired_settings();

                let default_root = get_default_storage_path_for(app_root);
                let default_root_str = default_root.to_string_lossy().into_owned();
                let original_dir = settings.storage_directory.clone();

                let has_follow_prop = serde_json::from_str::<serde_json::Value>(json)
                    .ok()
                    .and_then(|v| v.as_object().map(|o| o.contains_key("FollowAppDirectory")))
                    .unwrap_or(false);

                let norm_orig = normalize_path_str(&original_dir);
                let is_legacy_default = !original_dir.trim().is_empty()
                    && (norm_orig == normalize_path_str(&legacy_data_1.to_string_lossy())
                        || norm_orig == normalize_path_str(&legacy_data_2.to_string_lossy()));

                if !has_follow_prop {
                    let is_same_root = original_dir.trim().is_empty()
                        || norm_orig == normalize_path_str(&default_root_str);
                    let orig_has_db = Path::new(&original_dir).join("clipboard.db").exists()
                        || Path::new(&original_dir).join("clipvault.db").exists();
                    let root_has_db = app_root.join("clipboard.db").exists()
                        || app_root.join("clipvault.db").exists();
                    let moved_portable = !original_dir.trim().is_empty()
                        && !is_legacy_default
                        && !orig_has_db
                        && root_has_db;
                    settings.follow_app_directory = is_same_root || is_legacy_default || moved_portable;
                }

                if settings.follow_app_directory {
                    if loaded_from_legacy && is_legacy_default {
                        try_migrate_directory_contents(Path::new(&original_dir), &default_root);
                    }
                    settings.storage_directory = default_root_str.clone();
                } else if settings.storage_directory.trim().is_empty() {
                    settings.follow_app_directory = true;
                    settings.storage_directory = default_root_str;
                }

                let path_updated = normalize_path_str(&original_dir)
                    != normalize_path_str(&settings.storage_directory);
                if loaded_from_legacy
                    || !has_follow_prop
                    || path_updated
                    || retired_settings_changed
                {
                    if let Ok(out) = serde_json::to_string_pretty(&settings) {
                        let _ = fs::write(&local_config, out);
                    }
                }
                return settings;
            }
        }
    }

    let mut default_settings = AppSettings::default();
    let default_root = get_default_storage_path_for(app_root);
    default_settings.storage_directory = default_root.to_string_lossy().into_owned();
    if legacy_data_1.exists() {
        try_migrate_directory_contents(&legacy_data_1, &default_root);
    }
    if let Ok(out) = serde_json::to_string_pretty(&default_settings) {
        let _ = fs::write(&local_config, out);
    }
    default_settings
}

pub fn try_migrate_directory_contents(old_path: &Path, new_path: &Path) {
    if !old_path.exists() {
        return;
    }
    if normalize_path_str(&old_path.to_string_lossy())
        == normalize_path_str(&new_path.to_string_lossy())
    {
        return;
    }
    let _ = fs::create_dir_all(new_path);

    let old_db = old_path.join("clipboard.db");
    let new_db = new_path.join("clipboard.db");
    let new_alias = new_path.join("clipvault.db");
    if old_db.exists() && !new_db.exists() && !new_alias.exists() {
        let _ = fs::copy(&old_db, &new_db);
    }

    let old_alias = old_path.join("clipvault.db");
    if old_alias.exists() && !new_db.exists() && !new_alias.exists() {
        let _ = fs::copy(&old_alias, &new_alias);
    }

    let old_images = old_path.join("images");
    let new_images = new_path.join("images");
    if old_images.is_dir() {
        let _ = fs::create_dir_all(&new_images);
        if let Ok(entries) = fs::read_dir(&old_images) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Some(name) = p.file_name() {
                        let dest = new_images.join(name);
                        if !dest.exists() {
                            let _ = fs::copy(&p, &dest);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "copybox_settings_test_{tag}_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    const LEGACY_SETTINGS: &str = r#"{
  "WindowMode": "Sidebar",
  "CursorPanelStyle": "Wide",
  "ThemeMode": "Sunset",
  "CustomBackgroundImagePath": "C:\\old\\wallpaper.png",
  "ShowTrayIcon": true,
  "CloseAction": "MinimizeToTray",
  "FollowAppDirectory": true,
  "Language": "zh-CN",
  "MaxHistoryCount": 750,
  "DeduplicateOnCopy": false
}"#;

    #[test]
    fn test_legacy_settings_migrate_to_fixed_layout_and_system_theme() {
        let dir = temp_dir("migrate");
        fs::write(dir.join("settings.json"), LEGACY_SETTINGS).unwrap();

        let mgr = SettingsManager::load_with_root(dir.clone());
        let s = &mgr.settings;
        // Retired sidebar/wide/theme-preset/wallpaper settings are forced to the fixed UX.
        assert_eq!(s.window_mode, "Cursor");
        assert_eq!(s.cursor_panel_style, "Compact");
        assert_eq!(s.theme_mode, "System");
        assert!(s.custom_background_image_path.is_empty());
        assert!(s.is_cursor_mode());
        assert!(s.uses_compact_layout());
        assert!(!s.uses_wide_layout());
        // Unrelated preferences survive the migration untouched.
        assert!(s.show_tray_icon);
        assert_eq!(s.close_action, "MinimizeToTray");
        assert_eq!(s.language, "zh-CN");
        assert_eq!(s.max_history_count, 750);
        assert!(!s.deduplicate_on_copy);

        // Load rewrites the file so the retired values can never reactivate.
        let written = fs::read_to_string(dir.join("settings.json")).unwrap();
        assert!(written.contains("\"WindowMode\": \"Cursor\""), "{written}");
        assert!(written.contains("\"CursorPanelStyle\": \"Compact\""), "{written}");
        assert!(written.contains("\"ThemeMode\": \"System\""), "{written}");
        assert!(!written.contains("Sunset") && !written.contains("wallpaper.png"), "{written}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_save_persists_fixed_settings_across_reload() {
        let dir = temp_dir("persist");
        fs::write(dir.join("settings.json"), LEGACY_SETTINGS).unwrap();
        let mut mgr = SettingsManager::load_with_root(dir.clone());

        // Even if a caller pokes retired values back in memory, save() never persists them.
        mgr.settings.window_mode = "Sidebar".to_string();
        mgr.settings.cursor_panel_style = "Wide".to_string();
        mgr.settings.theme_mode = "Aurora".to_string();
        mgr.settings.custom_background_image_path = "C:\\old\\wallpaper.png".to_string();
        mgr.settings.show_tray_icon = false;
        mgr.save().unwrap();

        let reloaded = SettingsManager::load_with_root(dir.clone());
        let s = &reloaded.settings;
        assert_eq!(s.window_mode, "Cursor");
        assert_eq!(s.cursor_panel_style, "Compact");
        assert_eq!(s.theme_mode, "System");
        assert!(s.custom_background_image_path.is_empty());
        assert!(!s.show_tray_icon);
        assert_eq!(s.max_history_count, 750);
        assert_eq!(s.language, "zh-CN");

        let written = fs::read_to_string(dir.join("settings.json")).unwrap();
        assert!(written.contains("\"ShowTrayIcon\": false"), "{written}");
        assert!(!written.contains("Aurora"), "{written}");

        let _ = fs::remove_dir_all(&dir);
    }
}
