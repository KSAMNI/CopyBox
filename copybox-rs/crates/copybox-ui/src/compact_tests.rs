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
