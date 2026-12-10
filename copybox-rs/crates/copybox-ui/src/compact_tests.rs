use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use copybox_core::database::DatabaseService;
use copybox_core::models::ClipboardItem;
use copybox_core::settings::SettingsManager;
use copybox_win::clipboard::ClipboardGuard;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

use crate::gfx::{GfxContext, LayeredSurface, ThumbCache};
use crate::sidebar_view::render_sidebar;
use crate::state::{ActiveOverlay, AppState, FocusedField, SidebarView, UiAction};

static TEST_MEM_LOCK: Mutex<()> = Mutex::new(());

struct ComApartment;
impl ComApartment {
    fn new() -> Self {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap(); }
        Self
    }
}
impl Drop for ComApartment {
    fn drop(&mut self) { unsafe { CoUninitialize(); } }
}

fn sample_state(root: &std::path::Path) -> AppState {
    std::fs::create_dir_all(root).unwrap();
    let settings = SettingsManager::load_with_root(root.to_path_buf());
    let db = Arc::new(DatabaseService::open(root).unwrap());
    for i in 0..20 {
        let mut item = ClipboardItem::default();
        item.item_type = if i % 3 == 0 { "Code" } else { "Text" }.to_string();
        item.content = format!("CopyBox card {i} — 中文测试 {{\"k\": {i}}}");
        item.summary = format!("Card {i}");
        item.sha256 = format!("compact_test_{i}");
        db.insert_item(&mut item).unwrap();
    }
    AppState::new(settings, db, Arc::new(ClipboardGuard::new()))
}

#[test]
fn compact_views_render_and_settings_search_preserves_tray_toggle() {
    let _lock = TEST_MEM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _com = ComApartment::new();
    let root = std::env::temp_dir().join("copybox_compact_views_test");
    let _ = std::fs::remove_dir_all(&root);
    let out = std::env::var_os("COPYBOX_TEST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("copybox_compact_previews"));
    std::fs::create_dir_all(&out).unwrap();
    {
        let mut st = sample_state(&root);
        let gfx = GfxContext::new().unwrap();
        assert!(st.settings_mgr.settings.is_cursor_mode());
        assert!(st.settings_mgr.settings.uses_compact_layout());
        let alpha = gfx.sample_offscreen_corner_alphas(360, 620, |c| {
            render_sidebar(c, &mut st, 360.0, 620.0, None);
        }).unwrap();
        assert_eq!(&alpha[..4], &[0, 0, 0, 0], "Rounded popup corners must be transparent");
        assert!(alpha[4] >= 200, "Popup interior must remain visible");
        gfx.render_offscreen_png(360, 620, 1.5, &out.join("compact.png"), |c| {
            render_sidebar(c, &mut st, 360.0, 620.0, None);
        }).unwrap();
        assert!(!st.card_rects.is_empty());
        let x = st.card_rects[0].1.x;
        assert!(st.card_rects.iter().all(|(_, r)| (r.x - x).abs() < 0.01), "All cards must share one column");
        let search_rect = st.hit_zones.iter()
            .find(|z| z.action == UiAction::FocusField(FocusedField::Search)).unwrap().rect;
        assert!(search_rect.y < 20.0, "Clipboard must start at Search, without a masthead");
        for action in [UiAction::ToggleMultiSelectMode, UiAction::ToggleExternalBatch,
            UiAction::ToggleScratchpad, UiAction::TogglePinWindow, UiAction::OpenSettings] {
            let tool = st.hit_zones.iter().find(|z| z.action == action).unwrap();
            assert!((tool.rect.y - search_rect.y).abs() < 0.01, "Tools must share the search row");
            assert!(tool.rect.x >= search_rect.x + search_rect.w, "Tools must not overlap Search");
            assert!(tool.rect.x + tool.rect.w <= 348.01, "Tools must stay inside the panel");
            assert_eq!(st.hit_test(tool.rect.x + tool.rect.w * 0.5, tool.rect.y + tool.rect.h * 0.5)
                .map(|(_, zone)| zone.action.clone()), Some(action));
        }
        assert!(!st.hit_zones.iter().any(|z| matches!(&z.action, UiAction::SwitchTab(_) | UiAction::TrimMemoryNow)),
            "Removed masthead/footer must not leave clickable zones");
        assert!(st.list_viewport.y < 100.0, "List must move up after the masthead is removed");
        assert!((st.list_viewport.y + st.list_viewport.h - 620.0).abs() < 0.01,
            "List must use the space previously reserved for the footer");
        gfx.render_offscreen_png(320, 620, 1.5, &out.join("compact-narrow.png"), |c| {
            render_sidebar(c, &mut st, 320.0, 620.0, None);
        }).unwrap();
        let narrow_settings = st.hit_zones.iter().find(|z| z.action == UiAction::OpenSettings).unwrap();
        assert!(narrow_settings.rect.x + narrow_settings.rect.w <= 308.01);
        let first_category = st.hit_zones.iter().find(|z| matches!(&z.action, UiAction::SelectCategory(_))).unwrap();
        assert!(first_category.rect.y < 80.0, "Category wheel target must follow the new row position");

        st.sidebar_view = SidebarView::Settings;
        st.settings_scroll_y = 180.0;
        gfx.render_offscreen_png(360, 620, 1.5, &out.join("settings.png"), |c| {
            render_sidebar(c, &mut st, 360.0, 620.0, None);
        }).unwrap();
        assert_eq!(st.hit_test(36.0, 22.0).map(|(_, z)| z.action.clone()), Some(UiAction::CloseSettings));
        st.settings_scroll_y = 0.0;
        st.settings_search_input.set_text("tray icon");
        gfx.render_offscreen_png(360, 620, 1.5, &out.join("tray-setting.png"), |c| {
            render_sidebar(c, &mut st, 360.0, 620.0, None);
        }).unwrap();
        assert!(st.hit_zones.iter().any(|z| z.action == UiAction::ToggleTrayIcon));
        st.settings_search_input.clear();
        st.sidebar_view = SidebarView::Hotkeys;
        gfx.render_offscreen_png(360, 620, 1.5, &out.join("hotkeys.png"), |c| {
            render_sidebar(c, &mut st, 360.0, 620.0, None);
        }).unwrap();

        st.sidebar_view = SidebarView::Clipboard;
        st.overlay = ActiveOverlay::EditCard;
        st.edit_card_id = st.cards.first().map(|item| item.id);
        st.edit_summary_input.set_text("Configuration");
        st.edit_body_input.set_text("{\n  \"app\": \"CopyBox\"\n}");
        st.focused = FocusedField::EditCardBody;
        gfx.render_offscreen_png(360, 620, 1.5, &out.join("editor.png"), |c| {
            render_sidebar(c, &mut st, 360.0, 620.0, None);
        }).unwrap();
        assert!(st.hit_zones.iter().any(|z| z.action == UiAction::EditCardSave));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn compact_resize_memory_stays_flat_across_80_frames() {
    use copybox_win::memory::get_private_working_set_bytes;
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, ShowWindow,
        WNDCLASSW, SW_SHOWNOACTIVATE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_POPUP,
    };
    let _lock = TEST_MEM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _com = ComApartment::new();
    let root = std::env::temp_dir().join("copybox_compact_resize_test");
    let _ = std::fs::remove_dir_all(&root);
    {
        let mut st = sample_state(&root);
        let gfx = GfxContext::new().unwrap();
        let mut thumbs = ThumbCache::new();
        let mut surf = LayeredSurface::new(&gfx, 450, 775).unwrap();
        unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            DefWindowProcW(h, m, w, l)
        }
        let instance = unsafe { GetModuleHandleW(None).unwrap() };
        let class = w!("CopyBoxCompactResizeTest");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class,
            ..Default::default()
        };
        unsafe { let _ = RegisterClassW(&wc); }
        let hwnd = unsafe {
            CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class, w!("CompactResizeTest"), WS_POPUP, -2400, 0, 450, 775,
                None, None, instance, None).unwrap()
        };
        unsafe { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
        let mb = || get_private_working_set_bytes() as f64 / (1024.0 * 1024.0);
        for _ in 0..2 {
            surf.render_only(&gfx, &mut thumbs, 1.25, |c| {
                render_sidebar(c, &mut st, 360.0, 620.0, None);
            }).unwrap();
            surf.present_at(hwnd, Some(POINT { x: -2400, y: 0 }), 255).unwrap();
        }
        copybox_win::memory::trim_working_set();
        surf.render_only(&gfx, &mut thumbs, 1.25, |c| {
            render_sidebar(c, &mut st, 360.0, 620.0, None);
        }).unwrap();
        let baseline = mb();
        let mut peak = baseline;
        for step in 1..=80u32 {
            let t = if step <= 40 { step } else { 80 - step + 1 };
            let width = 450 + t * 5;
            let height = 775 + t * 5;
            surf.ensure_size_for_resize(width, height).unwrap();
            surf.render_only(&gfx, &mut thumbs, 1.25, |c| {
                render_sidebar(c, &mut st, width as f32 / 1.25, height as f32 / 1.25, None);
            }).unwrap();
            surf.present_at(hwnd, Some(POINT { x: -2400, y: 0 }), 255).unwrap();
            peak = peak.max(mb());
        }
        unsafe { let _ = DestroyWindow(hwnd); }
        assert!(peak - baseline < 10.0,
            "80-frame compact resize delta too high: baseline={baseline:.2} MB, peak={peak:.2} MB");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn hovered_source_title_is_drawn_beside_actions_at_narrow_widths() {
    use crate::widgets::{card_action_button_count, card_top_row_action_width,
        card_top_row_layout, draw_card, ThemeRuntime};
    use crate::gfx::{FontRole, RectF};
    let _lock = TEST_MEM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _com = ComApartment::new();
    let root = std::env::temp_dir().join("copybox_hover_title_test");
    let _ = std::fs::remove_dir_all(&root);
    let out = std::env::var_os("COPYBOX_TEST_OUTPUT").map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("copybox_compact_previews"));
    std::fs::create_dir_all(&out).unwrap();
    {
        let mut st = sample_state(&root);
        st.settings_mgr.settings.window_opacity = 0.25;
        st.settings_mgr.settings.backdrop_material = "Default".to_string();
        st.settings_mgr.settings.auto_mask_sensitive_data = false;
        st.multi_select_mode = true;
        let mut item = st.cards[0].clone();
        item.item_type = "Text".to_string();
        item.source_app = "Very long application title that must remain visible when hovered".to_string();
        item.custom_tag = "A long optional metadata tag".to_string();
        item.is_pinned = true;
        st.cards = vec![item];
        let mut gfx = GfxContext::new().unwrap();
        for width in [320u32, 360] {
            for font in [85, 140] {
                gfx.set_font_size_percent(font);
                for has_url in [false, true] {
                    st.cards[0].content = if has_url { "https://example.com/clipboard" } else { "Clipboard content" }.to_string();
                    let card = RectF::new(12.0, 12.0, width as f32 - 24.0, 104.0);
                    let hover = Some((card.x + 20.0, card.y + 60.0));
                    let count = card_action_button_count(false, false, has_url, false);
                    let title = card_top_row_layout(card.x, card.w, 10.0,
                        card_top_row_action_width(count),
                        Some(gfx.measure_text_width(&st.cards[0].source_app, FontRole::Ui10)), 20.0);
                    assert!(title.source_visible && title.source_w > 12.0);
                    let title_rect = title.source_rect(card.y + 7.0, 18.0);
                    let th = ThemeRuntime::from_state(&st);
                    let (_, _, opaque) = gfx.sample_offscreen_region_alpha_stats(width, 140, title_rect, |c| {
                        st.hit_zones.clear();
                        st.card_rects.clear();
                        c.clear(copybox_core::theme::Rgba::new(0, 0, 0, 0));
                        draw_card(c, &mut st, &th, card, 0, hover, false);
                    }).unwrap();
                    assert!(opaque > 4, "Hovered source title was not drawn: {width}px, {font}%, URL={has_url}");
                    let actions: Vec<_> = st.hit_zones.iter().filter(|z| matches!(&z.action,
                        UiAction::CardDelete(_) | UiAction::CardContextMenu(_) |
                        UiAction::CardAssignTagMenu(_) | UiAction::CardTogglePin(_) |
                        UiAction::CardCopy(_) | UiAction::CardEdit(_) | UiAction::CardOpenUrl(_))).collect();
                    assert_eq!(actions.len(), count);
                    assert!(actions.iter().all(|z| title_rect.x + title_rect.w <= z.rect.x + 0.01));
                    assert!(st.hit_zones.iter().any(|z| z.action == UiAction::ToggleCardMultiSelect(0)));
                    if width == 320 && font == 140 && has_url {
                        gfx.render_offscreen_png(width, 140, 1.5, &out.join("hover-title-narrow.png"), |c| {
                            c.clear(copybox_core::theme::Rgba::new(0, 0, 0, 0));
                            draw_card(c, &mut st, &th, card, 0, hover, false);
                        }).unwrap();
                    }
                }
            }
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}
