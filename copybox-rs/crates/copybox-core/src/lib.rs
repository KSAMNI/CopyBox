pub const APP_VERSION: &str = "4.10.2";

pub mod card_meta;
pub mod database;
pub mod hotkeys;
pub mod i18n;
pub mod lan_crypto;
pub mod macros;
pub mod models;
pub mod profile_backup;
pub mod sensitive;
pub mod settings;
pub mod theme;

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::database::DatabaseService;
    use crate::models::ClipboardItem;
    use crate::settings::SettingsManager;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "copybox_core_test_{tag}_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_template_macros_and_inputs() {
        let tpl = "将 {{input:语言}} 重写为 {{input:风格=优雅}} 版本: {{clipboard}} ({{year}})";
        assert!(macros::contains_macro(tpl));
        let prompts = macros::extract_input_prompts(tpl);
        assert_eq!(prompts.len(), 2);
        assert_eq!(prompts[0].key, "语言");
        assert_eq!(prompts[1].key, "风格");
        assert_eq!(prompts[1].default_value, "优雅");

        let mut map = HashMap::new();
        map.insert("语言".to_string(), "Rust".to_string());
        let expanded = macros::expand_macros(tpl, Some("fn main() {}"), Some(&map), "zh-CN");
        assert!(expanded.starts_with("将 Rust 重写为 优雅 版本: fn main() {} (20"));

        // Self-reference guard
        let self_ref = "prefix {{clipboard}}";
        let out = macros::expand_macros(self_ref, Some(self_ref), None, "zh-CN");
        assert_eq!(out, "prefix ");
    }

    #[test]
    fn test_sensitive_data_all_6_categories() {
        let key_res = sensitive::inspect_and_mask("sk-proj1234567890abcdef");
        assert!(key_res.is_sensitive);
        assert_eq!(key_res.badge_key, "MaskTagApiKey");
        assert!(key_res.masked_text.contains("••••••••"));

        let pwd_res = sensitive::inspect_and_mask("password=MySecret1234");
        assert!(pwd_res.is_sensitive);
        assert_eq!(pwd_res.badge_key, "MaskTagPassword");

        let id_res = sensitive::inspect_and_mask("身份证 11010119900101123X");
        assert!(id_res.is_sensitive);
        assert_eq!(id_res.badge_key, "MaskTagIdCard");
        assert!(id_res.masked_text.contains("110101••••••••123X"));

        let bank_res = sensitive::inspect_and_mask("6222 0210 0112 3456 789");
        assert!(bank_res.is_sensitive);
        assert_eq!(bank_res.badge_key, "MaskTagBankCard");

        let phone_res = sensitive::inspect_and_mask("联系 13812345678 即可");
        assert!(phone_res.is_sensitive);
        assert_eq!(phone_res.badge_key, "MaskTagPhone");
        assert!(phone_res.masked_text.contains("138••••5678"));
    }

    #[test]
    fn test_card_meta_and_code_tokens() {
        assert_eq!(
            card_meta::parse_color_swatch("#3B82F6"),
            Some(theme::Rgba::new(0x3B, 0x82, 0xF6, 255))
        );
        assert_eq!(
            card_meta::parse_color_swatch("rgba(16, 185, 129, 0.5)"),
            Some(theme::Rgba::new(16, 185, 129, 128))
        );
        assert_eq!(
            card_meta::extract_single_line_url("https://github.com/1Than499/CopyBox"),
            Some("https://github.com/1Than499/CopyBox".to_string())
        );
        let raw_json = r#"{"app":"CopyBox","ver":"4.0.0"}"#;
        assert!(card_meta::is_valid_json_container(raw_json));
        assert!(card_meta::try_format_json(raw_json).unwrap().contains('\n'));
        assert_eq!(
            card_meta::normalize_plain_text("  hello  \r\n\r\n\r\n  world \t \r\n"),
            "hello\n\n  world"
        );
        let toks = card_meta::tokenize_code_preview(raw_json);
        assert!(toks.iter().any(|t| t.kind == card_meta::CodeTokenKind::Key));

        // File metadata, size formatting & missing detection
        assert_eq!(card_meta::format_file_size(512), "512 B");
        assert_eq!(card_meta::format_file_size(2048), "2.0 KB");
        assert_eq!(card_meta::format_file_size(3 * 1024 * 1024), "3.0 MB");
        let tmp = temp_dir("file_meta");
        let sample_f = tmp.join("report_2026.pdf");
        fs::write(&sample_f, vec![0u8; 4096]).unwrap();
        let missing_f = tmp.join("deleted_old.zip");
        let content = format!(
            "{}\r\n{}\r\n{}",
            sample_f.display(),
            tmp.display(),
            missing_f.display()
        );
        let fm = card_meta::inspect_file_paths(&content, 8).expect("file meta");
        assert_eq!(fm.total_count, 3);
        assert_eq!(fm.existing_count, 2);
        assert_eq!(fm.first.name, "report_2026.pdf");
        assert_eq!(fm.first.ext_upper, "PDF");
        assert!(!fm.first.is_dir);
        assert!(fm.entries[1].is_dir);
        assert!(!fm.entries[2].exists);
        assert_eq!(fm.total_size_bytes, Some(4096));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_theme_opacity_normalization_and_alphas() {
        assert!((theme::normalize_window_opacity(0.0) - 1.0).abs() < 1e-9);
        assert!((theme::normalize_window_opacity(1.0) - 1.0).abs() < 1e-9);
        assert!((theme::normalize_window_opacity(0.05) - 0.15).abs() < 1e-9);
        let a = theme::compute_alphas("Default", 1.0);
        assert_eq!(a.canvas_alpha, 255);
        assert_eq!(a.header_alpha, 255);
        assert_eq!(a.card_alpha, 255);
        let a_mica = theme::compute_alphas("Mica", 1.0);
        assert_eq!(a_mica.canvas_alpha, 230);
        // At 75% transparency (op=0.25), background layers are genuinely translucent (>0 for hit-test, <100)
        let a_tr = theme::compute_alphas("Default", 0.25);
        assert!(a_tr.canvas_alpha >= 30 && a_tr.canvas_alpha <= 60);
        assert!(a_tr.card_alpha > a_tr.canvas_alpha && a_tr.card_alpha <= 95);
    }

    #[test]
    fn test_database_dedup_prune_backup_and_v39_compat() {
        let dir = temp_dir("db");
        let db = DatabaseService::open(&dir).expect("open db");

        // Custom tag + protected item + ordinary items
        assert!(db.add_custom_tag("常用", "#").unwrap());
        let mut pinned = ClipboardItem {
            item_type: "Text".to_string(),
            content: "Pinned secret snippet".to_string(),
            summary: "Pinned".to_string(),
            is_pinned: true,
            sha256: lan_crypto::sha256_hex(b"Pinned secret snippet"),
            ..Default::default()
        };
        db.insert_item(&mut pinned).unwrap();

        let mut tagged = ClipboardItem {
            item_type: "Text".to_string(),
            content: "Hi {{input:Name}}!".to_string(),
            summary: "Template".to_string(),
            custom_tag: "常用".to_string(),
            sha256: lan_crypto::sha256_hex(b"Hi {{input:Name}}!"),
            ..Default::default()
        };
        db.insert_item(&mut tagged).unwrap();

        for i in 0..5 {
            let text = format!("ordinary item {i}");
            let mut it = ClipboardItem {
                item_type: "Text".to_string(),
                content: text.clone(),
                summary: text.clone(),
                sha256: lan_crypto::sha256_hex(text.as_bytes()),
                ..Default::default()
            };
            db.insert_item(&mut it).unwrap();
        }

        // Duplicate promotion keeps CustomTag
        let promoted = db
            .promote_duplicate_by_hash(&tagged.sha256, "VS Code", "Code.exe")
            .unwrap()
            .expect("promoted");
        assert_eq!(promoted.custom_tag, "常用");
        assert_eq!(promoted.source_app, "VS Code");

        // Prune keeping only 2 non-protected items; pinned & tagged MUST survive!
        let pruned = db.prune_old_items_and_orphan_images(2).unwrap();
        assert!(pruned >= 3);
        let remaining = db.get_recent_items("", "all", 100).unwrap();
        assert!(remaining.iter().any(|x| x.is_pinned));
        assert!(remaining.iter().any(|x| x.custom_tag == "常用"));

        // Backup export & merge import into fresh dir
        let mgr = SettingsManager::load_with_root(dir.clone());
        let pkg_path = dir.join("export.copybox.json");
        let (tc, sc, _) = profile_backup::export_package(&pkg_path, &mgr, &db).unwrap();
        assert_eq!(tc, 1);
        assert!(sc >= 2);

        let dir2 = temp_dir("db_import");
        let db2 = DatabaseService::open(&dir2).unwrap();
        let mut mgr2 = SettingsManager::load_with_root(dir2.clone());
        let (itc, isc, _) = profile_backup::import_package(&pkg_path, &mut mgr2, &db2).unwrap();
        assert_eq!(itc, 1);
        assert!(isc >= 2);

        // Real v3.9.0 settings.json & clipboard.db compatibility check (if present on machine)
        let real_settings = Path::new(r"D:\bank\publish\settings.json");
        if real_settings.exists() {
            let compat_dir = temp_dir("v39_compat");
            fs::copy(real_settings, compat_dir.join("settings.json")).unwrap();
            let real_db = Path::new(r"D:\bank\publish\clipboard.db");
            if real_db.exists() {
                fs::copy(real_db, compat_dir.join("clipboard.db")).unwrap();
            }
            let compat_mgr = SettingsManager::load_with_root(compat_dir.clone());
            assert!(compat_mgr.settings.window_opacity >= 0.15);
            let compat_db = DatabaseService::open(&compat_dir).unwrap();
            let items = compat_db.get_recent_items("", "all", 50).unwrap();
            assert!(!items.is_empty());
            let _ = fs::remove_dir_all(&compat_dir);
        }

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_v49_settings_compat_and_in_place_card_update() {
        // Legacy settings.json missing newer fields must deserialize cleanly with sensible defaults.
        let legacy_json = r#"{"WindowMode":"Sidebar","Language":"zh-CN","ThemeMode":"Dark"}"#;
        let mut s: models::AppSettings = serde_json::from_str(legacy_json).expect("legacy json");
        // Retired sidebar/centered docking and theme presets are normalized on load.
        assert!(s.normalize_retired_settings());
        assert_eq!(s.window_mode, "Cursor");
        assert_eq!(s.cursor_panel_style, "Compact");
        assert_eq!(s.theme_mode, "System");
        assert!(!s.is_sidebar_mode());
        assert!(!s.is_centered_mode());
        assert!(s.is_cursor_mode());
        assert!(!s.cursor_uses_wide());
        assert!(s.uses_compact_layout());
        assert!(!s.uses_wide_layout());
        assert_eq!(s.cursor_anchor, "NearCursor");
        assert!(s.prefer_text_caret);
        assert!(!s.auto_focus_search_on_open);
        assert!(s.enable_window_animations);
        // Legacy size fields are still carried for the host but only the compact pair is used.
        assert_eq!(s.sidebar_width_dip, 360);
        assert_eq!(s.centered_width_dip, 860);
        assert_eq!(s.centered_height_dip, 580);
        assert_eq!(s.cursor_compact_width_dip, 360);
        assert_eq!(s.cursor_compact_height_dip, 560);
        assert_eq!(s.cursor_wide_width_dip, 780);
        assert_eq!(s.cursor_wide_height_dip, 500);

        // Stale values can no longer switch layouts even if a caller writes them directly.
        s.window_mode = "Sidebar".to_string();
        s.cursor_panel_style = "Wide".to_string();
        assert!(s.is_cursor_mode());
        assert!(s.uses_compact_layout());
        assert!(!s.uses_wide_layout());
        s.sidebar_width_dip = 480;
        s.cursor_wide_width_dip = 1040;
        s.reset_window_sizes();
        assert_eq!(s.sidebar_width_dip, 360);
        assert_eq!(s.cursor_wide_width_dip, 780);

        // In-place card content & summary edit preserves IsPinned and CustomTag
        let dir = temp_dir("v49_edit");
        let db = DatabaseService::open(&dir).unwrap();
        let _ = db.add_custom_tag("开发", "#");
        let mut it = ClipboardItem {
            item_type: "Text".to_string(),
            content: "old draft".to_string(),
            summary: "old draft".to_string(),
            is_pinned: true,
            custom_tag: "开发".to_string(),
            sha256: lan_crypto::sha256_hex(b"old draft"),
            ..Default::default()
        };
        let id = db.insert_item(&mut it).unwrap();
        let new_content = "{\n  \"env\": \"prod\"\n}";
        let new_sha = lan_crypto::sha256_hex(new_content.as_bytes());
        assert!(db
            .update_item_content_and_summary(id, "Code", new_content, "生产环境配置", &new_sha)
            .unwrap());
        let fetched = db.get_item_by_id(id).unwrap().unwrap();
        assert_eq!(fetched.item_type, "Code");
        assert_eq!(fetched.content, new_content);
        assert_eq!(fetched.summary, "生产环境配置");
        assert_eq!(fetched.sha256, new_sha);
        assert!(fetched.is_pinned);
        assert_eq!(fetched.custom_tag, "开发");
        // Search matches custom summary title too
        let matched = db.get_recent_items("生产环境", "all", 10).unwrap();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].id, id);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_card_reorder_persistence_and_filtered_subset() {
        let dir = temp_dir("v49_reorder");
        let db = DatabaseService::open(&dir).unwrap();
        // Clear seeded items for clean ordering assertions
        let _ = db.clear_all();

        let make_item = |itype: &str, text: &str, pinned: bool| ClipboardItem {
            item_type: itype.to_string(),
            content: text.to_string(),
            summary: text.to_string(),
            is_pinned: pinned,
            sha256: lan_crypto::sha256_hex(text.as_bytes()),
            ..Default::default()
        };

        let mut p1 = make_item("Text", "pin-1", true);
        let mut p2 = make_item("Text", "pin-2", true);
        let mut t1 = make_item("Text", "text-1", false);
        let mut c1 = make_item("Code", "code-1", false);
        let mut t2 = make_item("Text", "text-2", false);
        let mut t3 = make_item("Text", "text-3", false);
        let p1_id = db.insert_item(&mut p1).unwrap();
        let p2_id = db.insert_item(&mut p2).unwrap();
        let t1_id = db.insert_item(&mut t1).unwrap();
        let c1_id = db.insert_item(&mut c1).unwrap();
        let t2_id = db.insert_item(&mut t2).unwrap();
        let t3_id = db.insert_item(&mut t3).unwrap();

        // Initial order: pinned newest-first [p2, p1], then unpinned newest-first [t3, t2, c1, t1]
        let initial: Vec<i64> = db
            .get_recent_items("", "all", 20)
            .unwrap()
            .into_iter()
            .map(|x| x.id)
            .collect();
        assert_eq!(initial, vec![p2_id, p1_id, t3_id, t2_id, c1_id, t1_id]);

        // 1. Reorder pinned cards: [p1, p2]
        assert!(db.reorder_items_order(&[p1_id, p2_id]).unwrap());
        // 2. Reorder only Text unpinned subset [t1, t3, t2] while Code card c1 is hidden!
        assert!(db.reorder_items_order(&[t1_id, t3_id, t2_id]).unwrap());

        // Verify filtered Text view order and full All view (c1 keeps its original slot!)
        let text_only: Vec<i64> = db
            .get_recent_items("", "Text", 20)
            .unwrap()
            .into_iter()
            .map(|x| x.id)
            .collect();
        assert_eq!(text_only, vec![p1_id, p2_id, t1_id, t3_id, t2_id]);

        let all_after: Vec<i64> = db
            .get_recent_items("", "all", 20)
            .unwrap()
            .into_iter()
            .map(|x| x.id)
            .collect();
        assert_eq!(all_after, vec![p1_id, p2_id, t1_id, t3_id, c1_id, t2_id]);

        // 3. Persistence across DB reopen + brand new copy still lands at top of unpinned
        drop(db);
        let db2 = DatabaseService::open(&dir).unwrap();
        let mut newest = make_item("Text", "fresh-new", false);
        let newest_id = db2.insert_item(&mut newest).unwrap();
        let after_reopen: Vec<i64> = db2
            .get_recent_items("", "all", 20)
            .unwrap()
            .into_iter()
            .map(|x| x.id)
            .collect();
        assert_eq!(
            after_reopen,
            vec![p1_id, p2_id, newest_id, t1_id, t3_id, c1_id, t2_id]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
