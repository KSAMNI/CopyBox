use chrono::Local;
use copybox_core::card_meta::{
    analyze_card_meta, format_file_size, inspect_file_paths, shorten_dir_path,
    tokenize_code_preview, CodeTokenKind,
};
use copybox_core::i18n::{tr, tr_fmt1};
use copybox_core::models::ClipboardItem;
use copybox_core::sensitive::inspect_and_mask;
use copybox_core::theme::{compute_alphas, get_spec, normalize_window_opacity, system_theme_mode, PaletteSpec, Rgb, Rgba};

use crate::gfx::{Canvas, FontRole, RectF, TextAlign};
use crate::icons::{draw_icon, IconKind};
use crate::multiline_input::char_to_utf16;
use crate::state::{AppState, FocusedField, UiAction};
use crate::text_input::TextFieldState;
use windows::Win32::Graphics::DirectWrite::{DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_METRICS};

/// Returns `Some(title)` when a Text/Code card carries a user-customized summary/note
/// distinct from the auto-generated snippet prefix.
pub fn custom_card_title(item: &ClipboardItem) -> Option<&str> {
    if item.is_image() || item.is_file() {
        return None;
    }
    let sum = item.summary.trim();
    if sum.is_empty() {
        return None;
    }
    let stripped = sum
        .strip_prefix("[代码] ")
        .or_else(|| sum.strip_prefix("[Code] "))
        .unwrap_or(sum)
        .trim();
    let core = stripped.trim_end_matches("...").trim();
    if core.is_empty() {
        return None;
    }
    let norm_content: String = item.content.split_whitespace().collect::<Vec<_>>().join(" ");
    if norm_content.starts_with(core) {
        return None;
    }
    Some(sum)
}

pub struct ThemeRuntime {
    pub spec: PaletteSpec,
    pub canvas_bg: Rgba,
    pub header_bg: Rgba,
    pub card_bg: Rgba,
    pub card_hover: Rgba,
    pub border: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub danger: Rgba,
    pub code_bg: Rgba,
    pub input_bg: Rgba,
}

fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let k = t.clamp(0.0, 1.0);
    let mix = |u: u8, v: u8| -> u8 {
        (u as f32 + (v as f32 - u as f32) * k)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgb::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

impl ThemeRuntime {
    pub fn from_state(st: &AppState) -> Self {
        let s = &st.settings_mgr.settings;
        let spec = get_spec(system_theme_mode(!copybox_win::sys_ctrl::system_uses_light_theme()));
        let op = normalize_window_opacity(s.window_opacity);
        let alphas = compute_alphas(&s.backdrop_material, op);
        let border_a = if spec.is_light {
            (150.0 + op * 85.0).round().clamp(145.0, 235.0) as u8
        } else {
            (135.0 + op * 85.0).round().clamp(130.0, 220.0) as u8
        };
        let input_a = alphas.card_alpha.saturating_add(16).max(68);
        let code_a = alphas.card_alpha.saturating_add(24).max(78);
        let hover_a = alphas.card_alpha.saturating_add(28);
        // Boost foreground contrast as background becomes translucent so secondary text, icons,
        // and accent links stay crisp even when CopyBox floats over a bright white desktop,
        // while keeping ALL foreground text & icons strictly 100% opaque (alpha = 255).
        let transp_t = ((0.90 - op) / 0.75).clamp(0.0, 1.0) as f32;
        let sec_boost = if spec.is_light {
            transp_t * 0.55
        } else {
            transp_t * 0.78
        };
        let sec_rgb = lerp_rgb(spec.text_secondary, spec.text_primary, sec_boost);
        let accent_rgb = if spec.is_light {
            lerp_rgb(spec.accent, Rgb::new(0x00, 0x4A, 0xB8), transp_t * 0.25)
        } else {
            lerp_rgb(spec.accent, Rgb::new(0xFF, 0xFF, 0xFF), transp_t * 0.28)
        };
        let accent_soft_a = if spec.is_light {
            (32.0 + transp_t * 28.0).round() as u8
        } else {
            (42.0 + transp_t * 36.0).round() as u8
        };
        let accent_soft = spec.accent.with_alpha(accent_soft_a);
        Self {
            spec,
            canvas_bg: spec.canvas.with_alpha(alphas.canvas_alpha),
            header_bg: spec.header.with_alpha(alphas.header_alpha),
            card_bg: spec.surface.with_alpha(alphas.card_alpha),
            card_hover: spec.surface_hover.with_alpha(hover_a),
            border: spec.border.with_alpha(border_a),
            text_primary: spec.text_primary.with_alpha(255),
            text_secondary: sec_rgb.with_alpha(255),
            accent: accent_rgb.with_alpha(255),
            accent_soft,
            danger: Rgba::new(0xEF, 0x44, 0x44, 255),
            code_bg: spec.code_bg.with_alpha(code_a),
            input_bg: spec.input_bg.with_alpha(input_a),
        }
    }
}

pub fn format_relative_time(lang: &str, item: &ClipboardItem) -> String {
    let dt = item.parsed_created_at();
    let secs = (Local::now() - dt).num_seconds().max(0);
    if secs < 60 {
        tr(lang, "TimeJustNow").to_string()
    } else if secs < 3600 {
        tr_fmt1(lang, "TimeMinsAgo", secs / 60)
    } else if secs < 86_400 {
        tr_fmt1(lang, "TimeHoursAgo", secs / 3600)
    } else {
        tr_fmt1(lang, "TimeDaysAgo", secs / 86_400)
    }
}

pub fn draw_window_chrome(
    c: &mut Canvas<'_>,
    _st: &AppState,
    th: &ThemeRuntime,
    bounds: RectF,
    radius: f32,
) {
    // A single Windows 11-style surface; retired themes and wallpaper never affect it.
    c.clear(Rgba::new(0, 0, 0, 0));
    if radius > 0.5 {
        c.fill_rounded(bounds, radius, th.canvas_bg);
    } else {
        c.fill_rect(bounds, th.canvas_bg);
    }

    if radius <= 0.5 {
        c.stroke_rounded(bounds.inset(0.5), 0.0, 1.0, th.border);
    }
}

pub fn draw_icon_btn(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    icon: IconKind,
    active: bool,
    danger: bool,
    hovered: bool,
    action: UiAction,
) {
    if active {
        c.fill_rounded(rect, 6.0, th.accent_soft);
    } else if hovered {
        let bg = if danger {
            Rgba::new(0xEF, 0x44, 0x44, 34)
        } else {
            th.card_hover
        };
        c.fill_rounded(rect, 6.0, bg);
    }
    let col = if danger && hovered {
        th.danger
    } else if active {
        th.accent
    } else if hovered {
        th.text_primary
    } else {
        th.text_secondary
    };
    let ir = RectF::new(
        rect.x + (rect.w - 14.0) * 0.5,
        rect.y + (rect.h - 14.0) * 0.5,
        14.0,
        14.0,
    );
    draw_icon(c, icon, ir, col);
    st.push_hit(rect, action, true);
}

/// Toolbar icon button that adds a subtle frosted glass chip when the window canvas is translucent,
/// ensuring icons floating over bare canvas stay crisp even above a pure-white desktop.
pub fn draw_toolbar_icon_btn(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    icon: IconKind,
    active: bool,
    hovered: bool,
    action: UiAction,
) {
    if !active && !hovered && th.canvas_bg.a < 225 {
        c.fill_rounded(rect, 6.0, th.card_bg);
        c.stroke_rounded(rect.inset(0.5), 6.0, 1.0, th.border);
    }
    draw_icon_btn(c, st, th, rect, icon, active, false, hovered, action);
}

pub fn draw_pill_btn(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    label: &str,
    active: bool,
    primary_accent: bool,
    danger: bool,
    hovered: bool,
    action: UiAction,
) {
    let (bg, border, fg) = if primary_accent {
        (
            if hovered {
                Rgba::new(
                    th.accent.r.saturating_add(14),
                    th.accent.g.saturating_add(14),
                    th.accent.b.saturating_add(14),
                    255,
                )
            } else {
                th.accent
            },
            th.accent,
            Rgba::new(255, 255, 255, 255),
        )
    } else if danger {
        (
            if hovered {
                Rgba::new(0xEF, 0x44, 0x44, 42)
            } else {
                Rgba::new(0xEF, 0x44, 0x44, 22)
            },
            Rgba::new(0xEF, 0x44, 0x44, 110),
            th.danger,
        )
    } else if active {
        (th.accent_soft, th.accent.with_alpha_override(115), th.accent)
    } else if hovered {
        (th.card_hover, th.border, th.text_primary)
    } else {
        (th.card_bg, th.border, th.text_secondary)
    };
    c.fill_rounded(rect, 6.0, bg);
    c.stroke_rounded(rect.inset(0.5), 6.0, 1.0, border);
    c.draw_text(
        label,
        RectF::new(rect.x + 6.0, rect.y, (rect.w - 12.0).max(4.0), rect.h),
        if active || primary_accent {
            FontRole::Ui115Med
        } else {
            FontRole::Ui115
        },
        fg,
        TextAlign::Center,
        true,
    );
    st.push_hit(rect, action, true);
}

pub fn draw_segmented(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    items: &[(&str, bool, UiAction)],
    hover_pt: Option<(f32, f32)>,
) {
    if items.is_empty() {
        return;
    }
    c.fill_rounded(rect, 7.0, th.input_bg);
    c.stroke_rounded(rect.inset(0.5), 7.0, 1.0, th.border);
    let pad = 2.0;
    let cell_w = (rect.w - pad * 2.0) / items.len() as f32;
    for (i, (label, active, action)) in items.iter().enumerate() {
        let cr = RectF::new(
            rect.x + pad + i as f32 * cell_w,
            rect.y + pad,
            cell_w,
            rect.h - pad * 2.0,
        );
        let hov = hover_pt.map(|(x, y)| cr.contains(x, y)).unwrap_or(false);
        if *active {
            c.fill_rounded(cr, 5.0, th.card_bg);
            c.stroke_rounded(cr.inset(0.5), 5.0, 1.0, th.border);
        } else if hov {
            c.fill_rounded(cr, 5.0, th.card_hover);
        }
        c.draw_text(
            label,
            cr,
            if *active {
                FontRole::Ui115Med
            } else {
                FontRole::Ui115
            },
            if *active || hov {
                th.text_primary
            } else {
                th.text_secondary
            },
            TextAlign::Center,
            true,
        );
        st.push_hit(cr, action.clone(), true);
    }
}

pub fn draw_toggle_row(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    label: &str,
    checked: bool,
    hover_pt: Option<(f32, f32)>,
    action: UiAction,
) {
    let hov = hover_pt.map(|(x, y)| rect.contains(x, y)).unwrap_or(false);
    if hov {
        c.fill_rounded(rect, 6.0, th.card_hover);
    }
    c.draw_text(
        label,
        RectF::new(rect.x + 6.0, rect.y, (rect.w - 48.0).max(20.0), rect.h),
        FontRole::Ui115,
        th.text_primary,
        TextAlign::Left,
        true,
    );
    let sw_w = 32.0;
    let sw_h = 18.0;
    let sw = RectF::new(
        rect.x + rect.w - sw_w - 6.0,
        rect.y + (rect.h - sw_h) * 0.5,
        sw_w,
        sw_h,
    );
    let track_col = if checked {
        th.accent
    } else if th.spec.is_light {
        Rgba::new(0xCB, 0xCB, 0xD2, 255)
    } else {
        Rgba::new(0x34, 0x34, 0x3E, 255)
    };
    c.fill_rounded(sw, 9.0, track_col);
    let kx = if checked {
        sw.x + sw.w - 9.0
    } else {
        sw.x + 9.0
    };
    c.fill_circle(kx, sw.y + sw.h * 0.5, 6.5, Rgba::new(255, 255, 255, 255));
    st.push_hit(rect, action, true);
}

pub fn draw_slider_row(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    icon: Option<IconKind>,
    label: &str,
    value_text: &str,
    ratio: f32,
    action: UiAction,
) -> RectF {
    let r = ratio.clamp(0.0, 1.0);
    let mut lx = rect.x + 4.0;
    if let Some(ic) = icon {
        draw_icon(
            c,
            ic,
            RectF::new(lx, rect.y + 3.0, 14.0, 14.0),
            th.text_secondary,
        );
        lx += 20.0;
    }
    c.draw_text(
        label,
        RectF::new(lx, rect.y, rect.w * 0.55, 20.0),
        FontRole::Ui115,
        th.text_primary,
        TextAlign::Left,
        true,
    );
    c.draw_text(
        value_text,
        RectF::new(rect.x + rect.w - 56.0, rect.y, 52.0, 20.0),
        FontRole::Mono10,
        th.text_secondary,
        TextAlign::Right,
        true,
    );

    let track_hit = RectF::new(rect.x + 4.0, rect.y + 20.0, rect.w - 8.0, 18.0);
    let ty = track_hit.y + track_hit.h * 0.5;
    let bar = RectF::new(track_hit.x, ty - 2.0, track_hit.w, 4.0);
    c.fill_rounded(bar, 2.0, th.border);
    let fill_w = (bar.w * r).max(4.0);
    c.fill_rounded(RectF::new(bar.x, bar.y, fill_w, bar.h), 2.0, th.accent);

    let tx = bar.x + bar.w * r;
    c.fill_circle(tx, ty, 6.0, Rgba::new(255, 255, 255, 255));
    c.stroke_circle(tx, ty, 6.0, 1.5, th.accent);
    st.push_hit(track_hit, action, true);
    track_hit
}

pub fn draw_text_input(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    field: FocusedField,
    state: &TextFieldState,
    placeholder: &str,
    leading_icon: Option<IconKind>,
    multiline: bool,
) {
    let focused = st.focused == field;
    c.fill_rounded(rect, 7.0, th.input_bg);
    c.stroke_rounded(
        rect.inset(0.5),
        7.0,
        1.0,
        if focused { th.accent } else { th.border },
    );

    let mut tx = rect.x + 10.0;
    if let Some(ic) = leading_icon {
        draw_icon(
            c,
            ic,
            RectF::new(rect.x + 9.0, rect.y + (rect.h - 14.0) * 0.5, 14.0, 14.0),
            if focused {
                th.accent
            } else {
                th.text_secondary
            },
        );
        tx += 20.0;
    }

    let text_rect = RectF::new(
        tx,
        if multiline { rect.y + 6.0 } else { rect.y },
        (rect.x + rect.w - tx - 10.0).max(16.0),
        if multiline {
            (rect.h - 12.0).max(16.0)
        } else {
            rect.h
        },
    );

    let role = if multiline {
        FontRole::Ui12
    } else {
        FontRole::Ui115
    };
    if state.text.is_empty() {
        c.draw_text(
            placeholder,
            text_rect,
            role,
            th.text_secondary,
            TextAlign::Left,
            !multiline,
        );
    } else {
        c.draw_text(
            &state.text,
            text_rect,
            role,
            th.text_primary,
            TextAlign::Left,
            !multiline,
        );
    }

    if focused {
        let prefix = state.prefix_up_to_cursor();
        let last_line = prefix.rsplit('\n').next().unwrap_or("");
        let line_idx = if multiline {
            prefix.matches('\n').count() as f32
        } else {
            0.0
        };
        let cx_off = c.gfx.measure_text_width(last_line, role);
        let cx = (text_rect.x + cx_off).min(text_rect.x + text_rect.w - 1.0);
        let line_pitch = (12.0 * c.gfx.font_scale * 1.42).max(15.0);
        let caret_h = (15.0 * c.gfx.ui_font_scale).clamp(13.0, 20.0);
        let cy1 = if multiline {
            (text_rect.y + line_idx * line_pitch).min(text_rect.y + text_rect.h - caret_h)
        } else {
            rect.y + (rect.h - caret_h) * 0.5
        };
        c.draw_line(cx, cy1, cx, cy1 + caret_h, 1.3, th.accent);
        st.caret_anchor_dip = (cx, cy1 + caret_h + 3.0);
    }

    st.push_hit(rect, UiAction::FocusField(field), false);
}

/// Fixed geometry of the card top row: left metadata chips, the source-app label in the
/// middle, and the right-side action bar / quiet timestamp cluster.
const CARD_TOP_BTN_SIZE: f32 = 21.0;
const CARD_TOP_BTN_GAP: f32 = 2.0;
const CARD_TOP_BTN_RIGHT_PAD: f32 = 8.0;
const CARD_TOP_QUIET_RIGHT_PAD: f32 = 10.0;
const CARD_TOP_SHORTCUT_W: f32 = 16.0;
const CARD_TOP_SHORTCUT_GAP: f32 = 6.0;
const CARD_TOP_TIME_W: f32 = 68.0;
const CARD_TOP_CHIP_GAP: f32 = 5.0;
/// Smallest slot that still renders a meaningful (ellipsized) source-app label.
pub(crate) const CARD_SOURCE_MIN_W: f32 = 12.0;

/// Horizontal split of the card top row. `source_w` is the reserved (possibly ellipsized)
/// label slot and always ends at `right_x`, so the label can never overlap the buttons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CardTopRowLayout {
    pub left_x: f32,
    pub right_x: f32,
    pub content_w: f32,
    pub badge_budget: f32,
    pub source_x: f32,
    pub source_w: f32,
    pub source_visible: bool,
}

impl CardTopRowLayout {
    /// Rect for `Canvas::draw_text` of the source-app label (ellipsized in place).
    pub(crate) fn source_rect(&self, y: f32, h: f32) -> RectF {
        RectF::new(self.source_x, y, self.source_w, h)
    }
}

/// Width consumed by the right-aligned hover action bar (buttons + right padding).
pub(crate) fn card_top_row_action_width(btn_count: usize) -> f32 {
    btn_count as f32 * (CARD_TOP_BTN_SIZE + CARD_TOP_BTN_GAP) + CARD_TOP_BTN_RIGHT_PAD
}

/// Width consumed by the quiet (non-hovered) `[n]` shortcut badge + relative timestamp.
pub(crate) fn card_top_row_quiet_width(show_shortcut: bool) -> f32 {
    if show_shortcut {
        CARD_TOP_SHORTCUT_W + CARD_TOP_SHORTCUT_GAP + CARD_TOP_TIME_W + CARD_TOP_QUIET_RIGHT_PAD
    } else {
        CARD_TOP_TIME_W + CARD_TOP_QUIET_RIGHT_PAD
    }
}

/// Number of hover action buttons a card renders: 5 shared + type-specific (6 or 7 for
/// Text/URL/Sensitive, 7 for Image/File).
pub(crate) fn card_action_button_count(
    is_image: bool,
    is_file: bool,
    has_url: bool,
    has_sensitive: bool,
) -> usize {
    if is_image || is_file {
        7
    } else if has_url || has_sensitive {
        7
    } else {
        6
    }
}

/// Splits the top row into essential chips | optional badges | source label | right cluster.
/// The essential (multi-select) chip is carved out first, the source label always gets a
/// positive slot (when `source_w` is supplied and the remaining row is at least
/// `CARD_SOURCE_MIN_W` wide) and is clipped against `right_x`; optional badges only get what
/// is left over, so the title is never sacrificed for a badge or a button.
pub(crate) fn card_top_row_layout(
    card_x: f32,
    card_w: f32,
    pad_x: f32,
    right_cluster_w: f32,
    source_w: Option<f32>,
    essential_w: f32,
) -> CardTopRowLayout {
    let left_x = card_x + pad_x;
    let right_x = (card_x + card_w - right_cluster_w.max(0.0)).max(left_x);
    let content_w = (right_x - left_x).max(0.0);
    let essential_w = essential_w.max(0.0).min(content_w);
    let available = (content_w - essential_w).max(0.0);
    let (source_visible, source_w) = match source_w {
        Some(measured) if available >= CARD_SOURCE_MIN_W => (true, measured.max(0.0).min(available)),
        _ => (false, 0.0),
    };
    let badge_budget = (available - source_w - CARD_TOP_CHIP_GAP).max(0.0);
    CardTopRowLayout {
        left_x,
        right_x,
        content_w,
        badge_budget,
        source_x: right_x - source_w,
        source_w,
        source_visible,
    }
}

/// Picks which optional badges fit, in draw order. `widths[i] <= 0.0` marks an absent badge.
/// Once a badge does not fit, every following badge is suppressed; the returned `Some(w)` is
/// the on-screen advance (width + gap) so callers never overrun the reserved label slot.
pub(crate) fn card_fit_badges(widths: &[f32], budget: f32) -> Vec<Option<f32>> {
    let mut out = Vec::with_capacity(widths.len());
    let mut used = 0.0f32;
    let mut closed = false;
    for &w in widths {
        if w <= 0.0 {
            out.push(None);
            continue;
        }
        if closed || used + w > budget + 0.01 {
            closed = true;
            out.push(None);
        } else {
            used += w;
            out.push(Some(w));
        }
    }
    out
}

pub fn draw_card(
    c: &mut Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    idx: usize,
    hover_pt: Option<(f32, f32)>,
    compact_grid: bool,
) {
    let item = match st.cards.get(idx) {
        Some(it) => it.clone(),
        None => return,
    };
    st.card_rects.push((idx, rect));
    let lang = st.lang().to_string();
    let is_reordering = st.card_reorder.is_some();
    let is_drag_slot = st
        .card_reorder
        .as_ref()
        .map(|d| d.item_id == item.id)
        .unwrap_or(false);
    if is_drag_slot {
        let slot_bg = th.accent.with_alpha_override(if th.spec.is_light { 28 } else { 38 });
        c.fill_rounded(rect, 8.0, slot_bg);
        c.stroke_rounded(rect.inset(1.0), 7.5, 1.6, th.accent);

        let pos_lbl = format!("#{}", idx + 1);
        let pos_w = (c.gfx.measure_text_width(&pos_lbl, FontRole::Mono10) + 12.0).max(24.0);
        let pos_r = RectF::new(rect.x + 10.0, rect.y + 8.0, pos_w, 16.0);
        c.fill_rounded(pos_r, 4.0, th.accent);
        c.draw_text(
            &pos_lbl,
            pos_r,
            FontRole::Mono10,
            Rgba::new(255, 255, 255, 255),
            TextAlign::Center,
            true,
        );

        let drop_hint = tr_fmt1(&lang, "CardDragDropHere", idx + 1);
        c.draw_text(
            &drop_hint,
            RectF::new(rect.x + 12.0, rect.y + 6.0, (rect.w - 24.0).max(20.0), rect.h - 12.0),
            FontRole::Ui115Med,
            th.accent,
            TextAlign::Center,
            true,
        );
        return;
    }

    let is_selected = !is_reordering && st.selected_index == idx;
    let multi_pos = st.multi_select_position(item.id);
    let is_hovered = !is_reordering && hover_pt.map(|(x, y)| rect.contains(x, y)).unwrap_or(false);
    if is_hovered {
        st.hovered_card_idx = Some(idx);
        st.hovered_card_rect = Some(rect);
    }

    let bg = if is_hovered { th.card_hover } else { th.card_bg };
    let border = if multi_pos.is_some() || is_selected {
        th.accent
    } else if item.is_pinned {
        th.accent.with_alpha_override(110)
    } else {
        th.border
    };
    c.fill_rounded(rect, 8.0, bg);
    if multi_pos.is_some() {
        c.fill_rounded(rect, 8.0, th.accent_soft);
    }
    c.stroke_rounded(
        rect.inset(0.5),
        8.0,
        if multi_pos.is_some() {
            1.6
        } else if is_selected {
            1.3
        } else {
            1.0
        },
        border,
    );

    // Base card hit zone (added BEFORE top-right action buttons so buttons win hit-test)
    st.push_card_hit(rect, idx);

    // Smart metadata & sensitive detection
    let meta = analyze_card_meta(&item.content, item.is_image(), item.is_file());
    let file_meta = if item.is_file() {
        st.file_meta_cache
            .get(&item.id)
            .cloned()
            .or_else(|| inspect_file_paths(&item.content, 6))
    } else {
        None
    };
    let sens = if !item.is_image() && !item.is_file() && st.settings_mgr.settings.auto_mask_sensitive_data {
        let ins = inspect_and_mask(&item.content);
        if ins.is_sensitive { Some(ins) } else { None }
    } else {
        None
    };
    let is_masked = sens.is_some() && !st.revealed_masks.contains(&item.id);
    let in_queue = st.paste_queue.iter().any(|q| q.id == item.id);

    // Top metadata row (scales gently with ui_font_scale)
    let pad_x = 10.0;
    let ui_sc = c.gfx.ui_font_scale;
    let extra_top = ((ui_sc - 1.0).max(0.0) * 14.0).round();
    let chip_h = 16.0 + ((ui_sc - 1.0).max(0.0) * 8.0).round();
    let top_y = rect.y + 7.0;

    // Split the row as chips | source-app label | right cluster. The cluster width comes from
    // the actual action set, so the label always owns a positive slot and never runs under the
    // buttons: badges are the only thing that may be suppressed.
    let action_btn_count = card_action_button_count(
        item.is_image(),
        item.is_file(),
        meta.extracted_url.is_some(),
        sens.is_some(),
    );
    let right_cluster_w = if is_hovered {
        card_top_row_action_width(action_btn_count)
    } else {
        card_top_row_quiet_width(idx < 9)
    };
    let measured_source_w = if item.source_app.is_empty() {
        None
    } else {
        Some(c.gfx.measure_text_width(&item.source_app, FontRole::Ui10))
    };
    // The essential multi-select chip is reserved before the label so the checkbox/number can
    // never be pushed off the row and never collides with the source-app label.
    let essential_chip_w = if let Some(order) = multi_pos {
        let bw = if order >= 10 { 22.0 } else { 17.0 };
        bw + CARD_TOP_CHIP_GAP
    } else if st.multi_select_mode {
        20.0
    } else {
        0.0
    };
    let top_layout = card_top_row_layout(
        rect.x,
        rect.w,
        pad_x,
        right_cluster_w,
        measured_source_w,
        essential_chip_w,
    );
    let mut chip_x = top_layout.left_x;

    // Multi-select numbered badge or checkbox (essential: never budgeted away)
    if let Some(order) = multi_pos {
        let bw = if order >= 10 { 22.0 } else { 17.0 };
        let br = RectF::new(chip_x, top_y + 0.5, bw, chip_h + 1.0);
        c.fill_rounded(br, 4.5, th.accent);
        c.draw_text(
            &order.to_string(),
            br,
            FontRole::Mono10,
            Rgba::new(255, 255, 255, 255),
            TextAlign::Center,
            true,
        );
        st.push_hit(br, UiAction::ToggleCardMultiSelect(idx), true);
        chip_x += bw + CARD_TOP_CHIP_GAP;
    } else if st.multi_select_mode {
        let cb_r = RectF::new(chip_x, top_y + 1.0, 15.0, 15.0);
        c.fill_rounded(cb_r, 4.0, th.input_bg);
        c.stroke_rounded(cb_r.inset(0.5), 4.0, 1.1, th.border);
        st.push_hit(cb_r, UiAction::ToggleCardMultiSelect(idx), true);
        chip_x += 20.0;
    }

    // Optional badges in draw order; 0.0 means "absent". Each width includes its trailing gap.
    let pinned_w = if item.is_pinned { 11.0 } else { 0.0 };
    let tag_w = if item.has_custom_tag() {
        (c.gfx.measure_text_width(&item.custom_tag, FontRole::Ui10) + 12.0).min(96.0)
            + CARD_TOP_CHIP_GAP
    } else {
        0.0
    };
    let ocr_w = if item.is_ocr_keyword_matched {
        (c.gfx.measure_text_width(tr(&lang, "OcrMatchedBadge"), FontRole::Ui10) + 10.0).max(32.0)
            + CARD_TOP_CHIP_GAP
    } else {
        0.0
    };
    let sens_w = if let Some(ref sk) = sens {
        (c.gfx.measure_text_width(tr(&lang, sk.badge_key), FontRole::Ui10) + 12.0).min(78.0)
            + CARD_TOP_CHIP_GAP
    } else {
        0.0
    };
    let file_w = match file_meta {
        Some(ref fm) if fm.existing_count == 0 => {
            (c.gfx.measure_text_width(tr(&lang, "FileBadgeMissing"), FontRole::Ui10) + 12.0)
                .max(40.0)
                + CARD_TOP_CHIP_GAP
        }
        Some(ref fm) if fm.total_count > 1 => {
            let lbl = if lang == "en-US" {
                format!("{} items", fm.total_count)
            } else {
                format!("{} 项", fm.total_count)
            };
            (c.gfx.measure_text_width(&lbl, FontRole::Ui10) + 10.0).max(34.0) + CARD_TOP_CHIP_GAP
        }
        _ => 0.0,
    };
    let queue_w = if in_queue { 20.0 + CARD_TOP_CHIP_GAP } else { 0.0 };
    // `badge_budget` already excludes the essential chip and the reserved label slot.
    let optional_budget = top_layout.badge_budget;
    let fits = card_fit_badges(
        &[pinned_w, tag_w, ocr_w, sens_w, file_w, queue_w],
        optional_budget,
    );

    // Pinned accent dot
    if fits[0].is_some() {
        c.fill_circle(chip_x + 3.5, top_y + chip_h * 0.5 + 1.0, 3.0, th.accent);
        chip_x += pinned_w;
    }

    // Tag pill
    if fits[1].is_some() {
        let tw = tag_w - CARD_TOP_CHIP_GAP;
        let tr_rect = RectF::new(chip_x, top_y + 1.0, tw, chip_h);
        c.fill_rounded(tr_rect, 4.0, th.accent_soft);
        c.draw_text(
            &item.custom_tag,
            RectF::new(tr_rect.x + 5.0, tr_rect.y, tr_rect.w - 10.0, tr_rect.h),
            FontRole::Ui10,
            th.accent,
            TextAlign::Center,
            true,
        );
        chip_x += tag_w;
    }

    // OCR matched badge
    if fits[2].is_some() {
        let badge = tr(&lang, "OcrMatchedBadge");
        let bw = ocr_w - CARD_TOP_CHIP_GAP;
        let br = RectF::new(chip_x, top_y + 1.0, bw, chip_h);
        c.fill_rounded(br, 4.0, Rgba::new(0x10, 0xB9, 0x81, 36));
        c.draw_text(
            badge,
            br,
            FontRole::Ui10,
            Rgba::new(0x10, 0xB9, 0x81, 255),
            TextAlign::Center,
            true,
        );
        chip_x += ocr_w;
    }

    // Sensitive badge
    if fits[3].is_some() {
        if let Some(ref sk) = sens {
            let label = tr(&lang, sk.badge_key);
            let bw = sens_w - CARD_TOP_CHIP_GAP;
            let br = RectF::new(chip_x, top_y + 1.0, bw, chip_h);
            c.fill_rounded(br, 4.0, Rgba::new(0xF5, 0x9E, 0x0B, 34));
            c.draw_text(
                label,
                br,
                FontRole::Ui10,
                Rgba::new(0xF5, 0x9E, 0x0B, 255),
                TextAlign::Center,
                true,
            );
            chip_x += sens_w;
        }
    }

    // File missing / multi-file badge
    if fits[4].is_some() {
        if let Some(ref fm) = file_meta {
            let bw = file_w - CARD_TOP_CHIP_GAP;
            if fm.existing_count == 0 {
                let lbl = tr(&lang, "FileBadgeMissing");
                let br = RectF::new(chip_x, top_y + 1.0, bw, chip_h);
                c.fill_rounded(br, 4.0, Rgba::new(0xEF, 0x44, 0x44, 38));
                c.draw_text(
                    lbl,
                    br,
                    FontRole::Ui10,
                    th.danger,
                    TextAlign::Center,
                    true,
                );
                chip_x += file_w;
            } else if fm.total_count > 1 {
                let lbl = if lang == "en-US" {
                    format!("{} items", fm.total_count)
                } else {
                    format!("{} 项", fm.total_count)
                };
                let br = RectF::new(chip_x, top_y + 1.0, bw, chip_h);
                c.fill_rounded(br, 4.0, th.accent_soft);
                c.draw_text(
                    &lbl,
                    br,
                    FontRole::Ui10,
                    th.accent,
                    TextAlign::Center,
                    true,
                );
                chip_x += file_w;
            }
        }
    }

    // Queue badge
    if fits[5].is_some() {
        let br = RectF::new(chip_x, top_y + 1.0, queue_w - CARD_TOP_CHIP_GAP, chip_h);
        c.fill_rounded(br, 4.0, th.accent_soft);
        c.draw_text("Q", br, FontRole::Ui10, th.accent, TextAlign::Center, true);
        chip_x += queue_w;
    }

    // Source app quiet label: always drawn when non-empty (hovered or not, selected or not),
    // ellipsized into its reserved slot so it coexists with the shortcut action buttons.
    if top_layout.source_visible {
        c.draw_text(
            &item.source_app,
            top_layout.source_rect(top_y, 18.0),
            FontRole::Ui10,
            th.text_secondary,
            TextAlign::Left,
            true,
        );
    }

    // Right side of top row: either hover action bar or quiet timestamp + [1..9] shortcut badge
    if is_hovered {
        let mut bx = rect.x + rect.w - CARD_TOP_BTN_RIGHT_PAD;
        let btn_s = CARD_TOP_BTN_SIZE;
        let by = top_y - 2.0;

        let mut push_btn = |c: &Canvas<'_>, st: &mut AppState, icon: IconKind, active: bool, danger: bool, act: UiAction| {
            bx -= btn_s;
            let r = RectF::new(bx, by, btn_s, btn_s);
            let h = hover_pt.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
            draw_icon_btn(c, st, th, r, icon, active, danger, h, act);
            bx -= CARD_TOP_BTN_GAP;
        };

        push_btn(c, st, IconKind::Trash, false, true, UiAction::CardDelete(item.id));
        push_btn(c, st, IconKind::More, false, false, UiAction::CardContextMenu(item.id));
        push_btn(c, st, IconKind::Tag, item.has_custom_tag(), false, UiAction::CardAssignTagMenu(item.id));
        push_btn(c, st, IconKind::Pin, item.is_pinned, false, UiAction::CardTogglePin(item.id));
        push_btn(c, st, IconKind::Copy, false, false, UiAction::CardCopy(item.id));

        if item.is_image() {
            push_btn(c, st, IconKind::PinScreen, false, false, UiAction::CardPinScreen(item.id));
            push_btn(c, st, IconKind::Ocr, item.has_ocr_text(), false, UiAction::CardExtractOcr(item.id));
        } else if item.is_file() {
            push_btn(c, st, IconKind::FolderOpen, false, false, UiAction::CardRevealFile(item.id));
            push_btn(c, st, IconKind::FileDoc, false, false, UiAction::CardOpenFile(item.id));
        } else {
            push_btn(c, st, IconKind::Edit, false, false, UiAction::CardEdit(item.id));
            if meta.extracted_url.is_some() {
                push_btn(c, st, IconKind::Link, false, false, UiAction::CardOpenUrl(item.id));
            } else if sens.is_some() {
                push_btn(c, st, IconKind::Eye, !is_masked, false, UiAction::CardToggleMask(item.id));
            }
        }
    } else {
        let mut rx = rect.x + rect.w - CARD_TOP_QUIET_RIGHT_PAD;
        if idx < 9 {
            let bw = CARD_TOP_SHORTCUT_W;
            let br = RectF::new(rx - bw, top_y + 1.0, bw, 16.0);
            c.fill_rounded(br, 4.0, th.input_bg);
            c.stroke_rounded(br.inset(0.5), 4.0, 1.0, th.border);
            c.draw_text(
                &(idx + 1).to_string(),
                br,
                FontRole::Mono10,
                th.text_secondary,
                TextAlign::Center,
                true,
            );
            rx -= bw + CARD_TOP_SHORTCUT_GAP;
        }
        let rel = format_relative_time(&lang, &item);
        c.draw_text(
            &rel,
            RectF::new(rx - CARD_TOP_TIME_W, top_y, CARD_TOP_TIME_W, 18.0),
            FontRole::Ui10,
            th.text_secondary,
            TextAlign::Right,
            true,
        );
    }

    // Body region (adapts top offset to font scale so chips never collide with body text)
    let search_q = st.search_input.text.trim().to_string();
    let hl_bg = th.accent.with_alpha_override(if th.spec.is_light { 58 } else { 84 });

    let body_top = 30.0 + extra_top;
    let mut body = RectF::new(
        rect.x + pad_x,
        rect.y + body_top,
        rect.w - pad_x * 2.0,
        (rect.h - body_top - 8.0).max(20.0),
    );

    // Optional user-customized card note / title rendered prominently above text/code body
    if let Some(title) = custom_card_title(&item) {
        let title_h = (17.0 * c.gfx.ui_font_scale).clamp(16.0, 22.0);
        let title_r = RectF::new(body.x, body.y, body.w, title_h);
        c.draw_text_highlighted(
            title,
            &search_q,
            title_r,
            FontRole::Ui115Med,
            th.accent,
            hl_bg,
            TextAlign::Left,
            true,
        );
        body.y += title_h + 2.0;
        body.h = (body.h - title_h - 2.0).max(16.0);
    }

    if item.is_image() {
        let has_ocr = item.has_ocr_text();
        let img_rect = if has_ocr {
            RectF::new(body.x, body.y, body.w, (body.h - 18.0).max(32.0))
        } else {
            body
        };
        c.fill_rounded(img_rect, 6.0, th.input_bg);
        let ok = c.draw_image_fit(&item.full_image_path, img_rect.inset(2.0), 420);
        if !ok {
            c.draw_text(
                &item.summary,
                img_rect,
                FontRole::Ui115,
                th.text_secondary,
                TextAlign::Center,
                true,
            );
        }
        if has_ocr {
            let ocr_line = item.ocr_text.replace(['\r', '\n'], " ");
            c.draw_text_highlighted(
                &ocr_line,
                &search_q,
                RectF::new(body.x, img_rect.y + img_rect.h + 3.0, body.w, 15.0),
                FontRole::Ui10,
                th.text_secondary,
                hl_bg,
                TextAlign::Left,
                true,
            );
        }
    } else if let Some(ref fm) = file_meta {
        let icon_s = (36.0 + ((c.gfx.font_scale - 1.0).max(0.0) * 14.0).round()).clamp(34.0, 44.0);
        let box_r = RectF::new(body.x, body.y + 4.0, icon_s, icon_s);
        let ext = fm.first.ext_upper.as_str();
        let (tint_bg, tint_fg, icon_kind) = if fm.existing_count == 0 {
            (Rgba::new(0xEF, 0x44, 0x44, 34), th.danger, if fm.first.is_dir { IconKind::Folder } else { IconKind::FileDoc })
        } else if fm.first.is_dir {
            (Rgba::new(0xF5, 0x9E, 0x0B, 38), Rgba::new(0xF5, 0x9E, 0x0B, 255), IconKind::Folder)
        } else if matches!(ext, "ZIP" | "7Z" | "RAR" | "TAR" | "GZ" | "XZ") {
            (Rgba::new(0x8B, 0x5C, 0xF6, 38), Rgba::new(0xA7, 0x8B, 0xFA, 255), IconKind::FileDoc)
        } else if matches!(
            ext,
            "RS" | "TS" | "JS" | "PY" | "GO" | "CS" | "CPP" | "C" | "H" | "JSON" | "TOML" | "YAML"
                | "YML" | "XML" | "HTML" | "CSS" | "MD" | "SQL" | "SH" | "PS1"
        ) {
            (Rgba::new(0x10, 0xB9, 0x81, 36), Rgba::new(0x10, 0xB9, 0x81, 255), IconKind::FileDoc)
        } else if matches!(ext, "PNG" | "JPG" | "JPEG" | "WEBP" | "GIF" | "BMP" | "SVG" | "MP4" | "MP3" | "WAV") {
            (Rgba::new(0x0E, 0xA5, 0xE9, 38), Rgba::new(0x0E, 0xA5, 0xE9, 255), IconKind::FileDoc)
        } else {
            (th.accent_soft, th.accent, IconKind::FileDoc)
        };
        c.fill_rounded(box_r, 8.0, tint_bg);
        c.stroke_rounded(box_r.inset(0.5), 8.0, 1.0, tint_fg.with_alpha_override(95));
        let glyph_pad = (icon_s * 0.25).round();
        draw_icon(
            c,
            icon_kind,
            RectF::new(
                box_r.x + glyph_pad,
                box_r.y + glyph_pad,
                icon_s - glyph_pad * 2.0,
                icon_s - glyph_pad * 2.0,
            ),
            tint_fg,
        );

        let tx = body.x + icon_s + 10.0;
        let tw = (body.w - icon_s - 10.0).max(40.0);
        let line1_h = (20.0 * c.gfx.font_scale).clamp(18.0, 26.0);
        let line2_h = (16.0 * c.gfx.ui_font_scale).clamp(15.0, 22.0);
        let title_str = if fm.total_count > 1 {
            format!(
                "{}  {}",
                fm.first.name,
                tr_fmt1(&lang, "FileCountMore", fm.total_count)
            )
        } else {
            fm.first.name.clone()
        };
        c.draw_text_highlighted(
            &title_str,
            &search_q,
            RectF::new(tx, body.y + 3.0, tw, line1_h),
            FontRole::Ui115Med,
            if fm.existing_count == 0 {
                th.text_secondary
            } else {
                th.text_primary
            },
            hl_bg,
            TextAlign::Left,
            true,
        );

        let mut parts: Vec<String> = Vec::new();
        if fm.total_count == 1 {
            if fm.first.is_dir {
                parts.push(tr(&lang, "FileBadgeFolder").to_string());
            } else if !fm.first.ext_upper.is_empty() {
                parts.push(fm.first.ext_upper.clone());
            }
        }
        if let Some(sz) = fm.total_size_bytes {
            parts.push(format_file_size(sz));
        }
        if !fm.first.parent_dir.is_empty() {
            parts.push(shorten_dir_path(&fm.first.parent_dir, 30));
        }
        let sub_str = parts.join(" · ");
        c.draw_text(
            &sub_str,
            RectF::new(tx, body.y + 3.0 + line1_h + 1.0, tw, line2_h),
            FontRole::Ui10,
            th.text_secondary,
            TextAlign::Left,
            true,
        );
    } else if let Some(swatch) = meta.color_swatch {
        let sw_s = (36.0 + ((c.gfx.font_scale - 1.0).max(0.0) * 14.0).round()).clamp(34.0, 44.0);
        let sw = RectF::new(body.x, body.y + 4.0, sw_s, sw_s);
        c.fill_rounded(sw, 8.0, swatch);
        c.stroke_rounded(sw.inset(0.5), 8.0, 1.0, th.border);
        let line1_h = (20.0 * c.gfx.font_scale).clamp(18.0, 26.0);
        let line2_h = (16.0 * c.gfx.ui_font_scale).clamp(15.0, 22.0);
        c.draw_text_highlighted(
            item.content.trim(),
            &search_q,
            RectF::new(body.x + sw_s + 10.0, body.y + 3.0, body.w - sw_s - 10.0, line1_h),
            FontRole::Mono11,
            th.text_primary,
            hl_bg,
            TextAlign::Left,
            true,
        );
        c.draw_text(
            &format!("RGB({}, {}, {})", swatch.r, swatch.g, swatch.b),
            RectF::new(
                body.x + sw_s + 10.0,
                body.y + 3.0 + line1_h + 1.0,
                body.w - sw_s - 10.0,
                line2_h,
            ),
            FontRole::Ui105,
            th.text_secondary,
            TextAlign::Left,
            true,
        );
    } else if is_masked {
        let masked = &sens.as_ref().unwrap().masked_text;
        c.draw_text(
            masked,
            body,
            FontRole::Mono11,
            th.text_secondary,
            TextAlign::Left,
            false,
        );
    } else if item.is_code() || meta.is_json {
        c.fill_rounded(body, 6.0, th.code_bg);
        c.stroke_rounded(body.inset(0.5), 6.0, 1.0, th.border.with_alpha_override(120));
        let tokens = tokenize_code_preview(&item.content);
        let mut runs: Vec<(&str, Rgba)> = Vec::with_capacity(tokens.len());
        for tk in &tokens {
            let col = match tk.kind {
                CodeTokenKind::Key => th.spec.code_key.with_alpha(255),
                CodeTokenKind::Colon | CodeTokenKind::Brace => th.spec.code_brace.with_alpha(255),
                CodeTokenKind::StringLit => th.spec.code_str.with_alpha(255),
                CodeTokenKind::NumberOrKeyword => th.spec.code_num.with_alpha(255),
                CodeTokenKind::Plain => th.spec.code_text.with_alpha(255),
            };
            runs.push((tk.text.as_str(), col));
        }
        c.draw_colored_runs_highlighted(&runs, &search_q, body.inset(6.0), FontRole::Mono11, hl_bg);
    } else {
        let preview = if item.is_file() {
            if !item.summary.is_empty() {
                item.summary.as_str()
            } else {
                item.content.as_str()
            }
        } else {
            item.content.as_str()
        };
        let snippet: String = if preview.chars().count() > 260 {
            let mut s: String = preview.chars().take(260).collect();
            s.push_str("...");
            s
        } else {
            preview.to_string()
        };
        c.draw_text_highlighted(
            &snippet,
            &search_q,
            body,
            if compact_grid {
                FontRole::Ui12
            } else {
                FontRole::Ui12
            },
            if meta.extracted_url.is_some() {
                th.accent
            } else {
                th.text_primary
            },
            hl_bg,
            TextAlign::Left,
            false,
        );
    }
}

pub fn multi_select_bar_height(width: f32) -> f32 {
    if width >= 480.0 {
        34.0
    } else {
        62.0
    }
}

fn multi_sep_label<'a>(lang: &str, sep: &str) -> &'a str {
    match sep {
        " " => tr(lang, "MultiSepSpace"),
        ", " => tr(lang, "MultiSepComma"),
        _ => tr(lang, "MultiSepNewline"),
    }
}

pub fn draw_external_batch_bar(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    hover_pt: Option<(f32, f32)>,
) {
    let lang = st.lang().to_string();
    let count = st.external_batch_items.len();
    let emerald = Rgba::new(0x10, 0xB9, 0x81, 255);
    c.fill_rounded(rect, 8.0, Rgba::new(0x10, 0xB9, 0x81, 28));
    c.stroke_rounded(rect.inset(0.5), 8.0, 1.0, Rgba::new(0x10, 0xB9, 0x81, 125));

    // Active green pulse dot + count title
    c.fill_circle(rect.x + 12.0, rect.y + rect.h * 0.5, 4.0, emerald);
    let title = tr_fmt1(&lang, "ExtBatchTitle", count);
    let btns_w = if rect.w >= 480.0 { 200.0 } else { 148.0 };
    c.draw_text(
        &title,
        RectF::new(rect.x + 22.0, rect.y, (rect.w - btns_w - 28.0).max(40.0), rect.h),
        FontRole::Ui115Med,
        emerald,
        TextAlign::Left,
        true,
    );

    let bh = 22.0;
    let by = rect.y + (rect.h - bh) * 0.5;
    let gap = 4.0;
    let stop_w = if rect.w >= 480.0 { 54.0 } else { 44.0 };
    let queue_w = if rect.w >= 480.0 { 56.0 } else { 44.0 };
    let copy_w = if rect.w >= 480.0 { 74.0 } else { 48.0 };

    let stop_r = RectF::new(rect.x + rect.w - 6.0 - stop_w, by, stop_w, bh);
    let queue_r = RectF::new(stop_r.x - gap - queue_w, by, queue_w, bh);
    let copy_r = RectF::new(queue_r.x - gap - copy_w, by, copy_w, bh);

    draw_pill_btn(
        c,
        st,
        th,
        copy_r,
        if rect.w >= 480.0 {
            tr(&lang, "MultiCopyMerged")
        } else {
            tr(&lang, "MenuCopy")
        },
        false,
        count > 0,
        false,
        hover_pt.map(|(x, y)| copy_r.contains(x, y)).unwrap_or(false),
        UiAction::ExternalBatchCopyMerged,
    );
    draw_pill_btn(
        c,
        st,
        th,
        queue_r,
        tr(&lang, "MultiQueueBtn"),
        false,
        false,
        false,
        hover_pt.map(|(x, y)| queue_r.contains(x, y)).unwrap_or(false),
        UiAction::ExternalBatchQueue,
    );
    draw_pill_btn(
        c,
        st,
        th,
        stop_r,
        tr(&lang, "ExtBatchStopBtn"),
        false,
        false,
        false,
        hover_pt.map(|(x, y)| stop_r.contains(x, y)).unwrap_or(false),
        UiAction::ExternalBatchStop,
    );
}

pub fn draw_multi_select_bar(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    hover_pt: Option<(f32, f32)>,
) {
    let lang = st.lang().to_string();
    let count = st.selected_card_ids.len();
    let sep_lbl = multi_sep_label(&lang, &st.settings_mgr.settings.multi_copy_separator);
    let count_lbl = tr_fmt1(&lang, "MultiSelectedCount", count);

    c.fill_rounded(rect, 8.0, th.accent_soft);
    c.stroke_rounded(rect.inset(0.5), 8.0, 1.0, th.accent.with_alpha_override(105));

    if rect.w >= 480.0 {
        // Wide single-row layout (Centered mode)
        let bh = 22.0;
        let by = rect.y + (rect.h - bh) * 0.5;
        c.draw_text(
            &count_lbl,
            RectF::new(rect.x + 10.0, rect.y, 108.0, rect.h),
            FontRole::Ui115Med,
            th.accent,
            TextAlign::Left,
            true,
        );
        let sep_r = RectF::new(rect.x + 114.0, by, 54.0, bh);
        draw_pill_btn(
            c,
            st,
            th,
            sep_r,
            sep_lbl,
            false,
            false,
            false,
            hover_pt.map(|(x, y)| sep_r.contains(x, y)).unwrap_or(false),
            UiAction::CycleMultiCopySeparator,
        );

        let gap = 5.0;
        let cls_r = RectF::new(rect.x + rect.w - 6.0 - 22.0, by, 22.0, bh);
        let del_r = RectF::new(cls_r.x - gap - 50.0, by, 50.0, bh);
        let q_r = RectF::new(del_r.x - gap - 54.0, by, 54.0, bh);
        let paste_r = RectF::new(q_r.x - gap - 78.0, by, 78.0, bh);
        let copy_r = RectF::new(paste_r.x - gap - 78.0, by, 78.0, bh);

        draw_pill_btn(
            c,
            st,
            th,
            copy_r,
            tr(&lang, "MultiCopyMerged"),
            false,
            count > 0,
            false,
            hover_pt.map(|(x, y)| copy_r.contains(x, y)).unwrap_or(false),
            UiAction::MultiCopyMerged,
        );
        draw_pill_btn(
            c,
            st,
            th,
            paste_r,
            tr(&lang, "MultiPasteMerged"),
            false,
            false,
            false,
            hover_pt.map(|(x, y)| paste_r.contains(x, y)).unwrap_or(false),
            UiAction::MultiPasteMerged,
        );
        draw_pill_btn(
            c,
            st,
            th,
            q_r,
            tr(&lang, "MultiQueueBtn"),
            false,
            false,
            false,
            hover_pt.map(|(x, y)| q_r.contains(x, y)).unwrap_or(false),
            UiAction::MultiAddToQueue,
        );
        draw_pill_btn(
            c,
            st,
            th,
            del_r,
            tr(&lang, "MultiDeleteBtn"),
            false,
            false,
            true,
            hover_pt.map(|(x, y)| del_r.contains(x, y)).unwrap_or(false),
            UiAction::MultiDeleteSelected,
        );
        draw_icon_btn(
            c,
            st,
            th,
            cls_r,
            IconKind::Close,
            false,
            false,
            hover_pt.map(|(x, y)| cls_r.contains(x, y)).unwrap_or(false),
            UiAction::ClearMultiSelect,
        );
    } else {
        // Compact 2-row layout (Sidebar mode, ~316px wide, zero clipping)
        let row1_y = rect.y + 5.0;
        let row1_h = 22.0;
        c.draw_text(
            &count_lbl,
            RectF::new(rect.x + 10.0, row1_y, rect.w - 102.0, row1_h),
            FontRole::Ui115Med,
            th.accent,
            TextAlign::Left,
            true,
        );
        let cls_r = RectF::new(rect.x + rect.w - 6.0 - 22.0, row1_y, 22.0, row1_h);
        let sep_r = RectF::new(cls_r.x - 5.0 - 52.0, row1_y, 52.0, row1_h);
        draw_pill_btn(
            c,
            st,
            th,
            sep_r,
            sep_lbl,
            false,
            false,
            false,
            hover_pt.map(|(x, y)| sep_r.contains(x, y)).unwrap_or(false),
            UiAction::CycleMultiCopySeparator,
        );
        draw_icon_btn(
            c,
            st,
            th,
            cls_r,
            IconKind::Close,
            false,
            false,
            hover_pt.map(|(x, y)| cls_r.contains(x, y)).unwrap_or(false),
            UiAction::ClearMultiSelect,
        );

        // Row 2: 4 proportional action buttons
        let row2_y = rect.y + 32.0;
        let row2_h = 24.0;
        let pad = 6.0;
        let gap = 5.0;
        let iw = (rect.w - pad * 2.0 - gap * 3.0).max(120.0);
        let w_copy = (iw * 0.30).round();
        let w_paste = (iw * 0.30).round();
        let w_queue = (iw * 0.20).round();
        let w_del = (iw - w_copy - w_paste - w_queue).max(36.0);

        let r_copy = RectF::new(rect.x + pad, row2_y, w_copy, row2_h);
        let r_paste = RectF::new(r_copy.x + w_copy + gap, row2_y, w_paste, row2_h);
        let r_queue = RectF::new(r_paste.x + w_paste + gap, row2_y, w_queue, row2_h);
        let r_del = RectF::new(r_queue.x + w_queue + gap, row2_y, w_del, row2_h);

        draw_pill_btn(
            c,
            st,
            th,
            r_copy,
            tr(&lang, "MultiCopyMerged"),
            false,
            count > 0,
            false,
            hover_pt.map(|(x, y)| r_copy.contains(x, y)).unwrap_or(false),
            UiAction::MultiCopyMerged,
        );
        draw_pill_btn(
            c,
            st,
            th,
            r_paste,
            tr(&lang, "MultiPasteMerged"),
            false,
            false,
            false,
            hover_pt.map(|(x, y)| r_paste.contains(x, y)).unwrap_or(false),
            UiAction::MultiPasteMerged,
        );
        draw_pill_btn(
            c,
            st,
            th,
            r_queue,
            tr(&lang, "MultiQueueBtn"),
            false,
            false,
            false,
            hover_pt.map(|(x, y)| r_queue.contains(x, y)).unwrap_or(false),
            UiAction::MultiAddToQueue,
        );
        draw_pill_btn(
            c,
            st,
            th,
            r_del,
            tr(&lang, "MultiDeleteBtn"),
            false,
            false,
            true,
            hover_pt.map(|(x, y)| r_del.contains(x, y)).unwrap_or(false),
            UiAction::MultiDeleteSelected,
        );
    }
}

pub fn draw_scrollbar(
    c: &Canvas<'_>,
    th: &ThemeRuntime,
    track: RectF,
    scroll_y: f32,
    max_scroll: f32,
) {
    if max_scroll <= 1.0 || track.h < 24.0 {
        return;
    }
    let total_h = track.h + max_scroll;
    let thumb_h = ((track.h / total_h) * track.h).clamp(24.0, track.h * 0.75);
    let ratio = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let ty = track.y + (track.h - thumb_h) * ratio;
    c.fill_rounded(
        RectF::new(track.x + track.w - 4.5, ty, 3.0, thumb_h),
        1.5,
        th.text_secondary.with_alpha_override(95),
    );
}

pub fn draw_drop_hover_overlay(
    c: &Canvas<'_>,
    st: &AppState,
    th: &ThemeRuntime,
    bounds: RectF,
    radius: f32,
) {
    if !st.drag_drop_hover {
        return;
    }
    let lang = st.lang();
    let tint = th.accent.with_alpha_override(28);
    if radius > 0.5 {
        c.fill_rounded(bounds, radius, tint);
        c.stroke_rounded(bounds.inset(2.0), (radius - 2.0).max(2.0), 2.0, th.accent);
    } else {
        c.fill_rect(bounds, tint);
        c.stroke_rounded(bounds.inset(2.0), 4.0, 2.0, th.accent);
    }
    let hint = tr(lang, "DropZoneHint");
    let tw = (c.gfx.measure_text_width(hint, FontRole::Ui115Med) + 44.0).clamp(160.0, bounds.w - 32.0);
    let ph = 36.0;
    let pr = RectF::new(
        bounds.x + (bounds.w - tw) * 0.5,
        bounds.y + (bounds.h - ph) * 0.5,
        tw,
        ph,
    );
    let pill_bg = th.spec.surface.with_alpha(246);
    c.fill_rounded(pr, 10.0, pill_bg);
    c.stroke_rounded(pr.inset(0.5), 10.0, 1.4, th.accent);
    draw_icon(
        c,
        IconKind::LayersPlus,
        RectF::new(pr.x + 12.0, pr.y + (ph - 15.0) * 0.5, 15.0, 15.0),
        th.accent,
    );
    c.draw_text(
        hint,
        RectF::new(pr.x + 32.0, pr.y, tw - 42.0, ph),
        FontRole::Ui115Med,
        th.text_primary,
        TextAlign::Left,
        true,
    );
}

pub fn draw_multiline_editor(
    c: &Canvas<'_>,
    st: &mut AppState,
    th: &ThemeRuntime,
    rect: RectF,
    role: FontRole,
) {
    let is_focused = st.focused == FocusedField::EditCardBody;
    c.fill_rounded(rect, 8.0, th.input_bg);
    c.stroke_rounded(
        rect.inset(0.5),
        8.0,
        if is_focused { 1.4 } else { 1.0 },
        if is_focused { th.accent } else { th.border },
    );

    let pad_x = 10.0;
    let pad_y = 8.0;
    let inner = RectF::new(
        rect.x + pad_x,
        rect.y + pad_y,
        (rect.w - pad_x * 2.0 - 6.0).max(24.0),
        (rect.h - pad_y * 2.0).max(24.0),
    );
    st.edit_body_input.last_viewport = rect;
    st.edit_body_input.last_text_rect = inner;

    let text = st.edit_body_input.text.clone();
    let sel_range = st.edit_body_input.selection_range();
    let cursor_ci = st.edit_body_input.cursor;

    if let Some(layout) = c.gfx.create_multiline_layout(&text, role, inner.w) {
        unsafe {
            let mut tm = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut tm).is_ok() {
                st.edit_body_input.max_scroll_y = (tm.height + 10.0 - inner.h).max(0.0);
            }
        }
        st.edit_body_input.scroll_y = st
            .edit_body_input
            .scroll_y
            .clamp(0.0, st.edit_body_input.max_scroll_y);
        let scroll_y = st.edit_body_input.scroll_y;
        let origin_x = inner.x;
        let origin_y = inner.y - scroll_y;

        c.push_clip(inner);
        if let Some((lo, hi)) = sel_range {
            let s16 = char_to_utf16(&text, lo);
            let e16 = char_to_utf16(&text, hi);
            if e16 > s16 {
                c.draw_layout_range_highlights(
                    &layout,
                    origin_x,
                    origin_y,
                    inner,
                    &[(s16, e16 - s16)],
                    th.accent.with_alpha_override(92),
                );
            }
        }

        c.draw_text_layout(&layout, origin_x, origin_y, th.text_primary);

        if is_focused {
            let u16_pos = char_to_utf16(&text, cursor_ci);
            let mut cx = 0.0f32;
            let mut cy = 0.0f32;
            let mut hm = DWRITE_HIT_TEST_METRICS::default();
            let caret_ok = unsafe {
                layout
                    .HitTestTextPosition(u16_pos, false, &mut cx, &mut cy, &mut hm)
                    .is_ok()
            };
            let (draw_x, draw_y, caret_h) = if caret_ok {
                (origin_x + cx, origin_y + cy, hm.height.max(15.0))
            } else {
                (origin_x, origin_y, 17.0)
            };
            if draw_y + caret_h >= inner.y && draw_y <= inner.y + inner.h {
                c.fill_rect(RectF::new(draw_x, draw_y + 1.0, 1.8, (caret_h - 2.0).max(12.0)), th.accent);
            }
            st.caret_anchor_dip = (
                draw_x.clamp(inner.x, inner.x + inner.w),
                (draw_y + caret_h).clamp(inner.y, inner.y + inner.h),
            );
        }
        c.pop_clip();
    }

    draw_scrollbar(
        c,
        th,
        RectF::new(rect.x, rect.y + 4.0, rect.w - 1.0, rect.h - 8.0),
        st.edit_body_input.scroll_y,
        st.edit_body_input.max_scroll_y,
    );
    st.push_hit(rect, UiAction::FocusField(FocusedField::EditCardBody), false);
}

pub fn draw_beta_badge(c: &Canvas<'_>, th: &ThemeRuntime, rect: RectF) {
    let (bg, border, fg) = if th.spec.is_light {
        (
            Rgba::new(0xF5, 0x9E, 0x0B, 245),
            Rgba::new(0xD9, 0x77, 0x06, 255),
            Rgba::new(255, 255, 255, 255),
        )
    } else {
        (
            Rgba::new(0x45, 0x2B, 0x08, 245),
            Rgba::new(0xF5, 0x9E, 0x0B, 215),
            Rgba::new(0xFC, 0xD3, 0x4D, 255),
        )
    };
    let rad = (rect.h * 0.5).min(6.0);
    c.fill_rounded(rect, rad, bg);
    c.stroke_rounded(rect.inset(0.5), (rad - 0.5).max(1.5), 1.0, border);
    c.draw_text("Beta", rect, FontRole::Ui10, fg, TextAlign::Center, true);
}

pub fn draw_resize_badge(c: &Canvas<'_>, st: &mut AppState, th: &ThemeRuntime, bounds: RectF) {
    let Some((dip_w, dip_h, cols)) = st.active_resize_badge() else {
        return;
    };
    let lang = st.lang();
    let label = if let Some(n) = cols {
        format!("{dip_w} × {dip_h} · {}", tr_fmt1(lang, "ResizeColsSuffix", n))
    } else {
        format!("{dip_w} × {dip_h}")
    };
    let tw = (c.gfx.measure_text_width(&label, FontRole::Mono10) + 18.0).clamp(74.0, bounds.w - 24.0);
    let bh = 22.0;
    let r = RectF::new(
        bounds.x + bounds.w - tw - 10.0,
        bounds.y + bounds.h - 36.0 - bh,
        tw,
        bh,
    );
    let bg = if th.spec.is_light {
        Rgba::new(0x1D, 0x1D, 0x1F, 224)
    } else {
        Rgba::new(0x14, 0x16, 0x1C, 232)
    };
    let fg = Rgba::new(255, 255, 255, 245);
    c.fill_rounded(r, 11.0, bg);
    c.stroke_rounded(r.inset(0.5), 10.5, 1.0, th.accent.with_alpha_override(165));
    c.draw_text(&label, r, FontRole::Mono10, fg, TextAlign::Center, true);
}

pub fn draw_card_drag_ghost(
    c: &mut Canvas<'_>,
    st: &AppState,
    th: &ThemeRuntime,
    bounds: RectF,
) {
    let Some(ref drag) = st.card_reorder else {
        return;
    };
    let Some(item) = st
        .cards
        .get(drag.current_index)
        .filter(|it| it.id == drag.item_id)
        .or_else(|| drag.orig_cards.get(drag.orig_index))
    else {
        return;
    };
    let lang = st.lang();
    let max_w = (bounds.w - 24.0).max(160.0).min(300.0);
    let gw = drag.card_size_dip.0.clamp(192.0, max_w);
    let gh = 60.0;
    let gx = (drag.cursor_dip.0 - drag.grab_offset_dip.0.min(gw * 0.65))
        .clamp(bounds.x + 8.0, (bounds.x + bounds.w - gw - 8.0).max(bounds.x + 8.0));
    let gy = (drag.cursor_dip.1 - 24.0)
        .clamp(bounds.y + 8.0, (bounds.y + bounds.h - gh - 8.0).max(bounds.y + 8.0));
    let gr = RectF::new(gx, gy, gw, gh);

    // Subtle 2-layer lift shadow
    let sh_outer = Rgba::new(0, 0, 0, if th.spec.is_light { 34 } else { 84 });
    let sh_inner = Rgba::new(0, 0, 0, if th.spec.is_light { 22 } else { 58 });
    c.fill_rounded(RectF::new(gr.x, gr.y + 5.0, gr.w, gr.h), 10.0, sh_outer);
    c.fill_rounded(RectF::new(gr.x, gr.y + 2.0, gr.w, gr.h), 9.5, sh_inner);

    // Elevated frosted card body
    let body_bg = th.spec.surface.with_alpha(244);
    c.fill_rounded(gr, 9.0, body_bg);
    c.fill_rounded(gr, 9.0, th.accent.with_alpha_override(if th.spec.is_light { 14 } else { 22 }));
    c.stroke_rounded(gr.inset(0.6), 8.6, 1.6, th.accent);

    // Top row: live position pill (#orig → #cur) + boundary / drag-out cue
    let pad_x = 10.0;
    let top_y = gr.y + 7.0;
    let badge_lbl = if drag.current_index != drag.orig_index {
        format!("#{} → #{}", drag.orig_index + 1, drag.current_index + 1)
    } else {
        format!("#{}", drag.current_index + 1)
    };
    let bw = (c.gfx.measure_text_width(&badge_lbl, FontRole::Mono10) + 12.0).max(26.0);
    let br = RectF::new(gr.x + pad_x, top_y, bw, 16.0);
    c.fill_rounded(br, 4.5, th.accent);
    c.draw_text(
        &badge_lbl,
        br,
        FontRole::Mono10,
        Rgba::new(255, 255, 255, 255),
        TextAlign::Center,
        true,
    );

    let cue_x = br.x + br.w + 6.0;
    let cue_w = (gr.x + gr.w - pad_x - cue_x).max(20.0);
    if drag.blocked_cross_pin {
        let warn_lbl = tr(lang, "CardDragPinBoundary");
        let ww = (c.gfx.measure_text_width(warn_lbl, FontRole::Ui10) + 12.0).min(cue_w);
        let wr = RectF::new(gr.x + gr.w - pad_x - ww, top_y, ww, 16.0);
        c.fill_rounded(wr, 4.0, Rgba::new(0xF5, 0x9E, 0x0B, 42));
        c.draw_text(
            warn_lbl,
            wr,
            FontRole::Ui10,
            Rgba::new(0xF5, 0x9E, 0x0B, 255),
            TextAlign::Center,
            true,
        );
    } else {
        c.draw_text(
            tr(lang, "CardDragHint"),
            RectF::new(cue_x, top_y, cue_w, 16.0),
            FontRole::Ui10,
            th.text_secondary,
            TextAlign::Right,
            true,
        );
    }

    // Bottom row: concise card content preview
    let bot_y = gr.y + 28.0;
    let bot_h = 24.0;
    if item.is_image() {
        let thumb_r = RectF::new(gr.x + pad_x, bot_y + 1.0, 28.0, 22.0);
        c.fill_rounded(thumb_r, 4.0, th.input_bg);
        let _ = c.draw_image_fit(&item.full_image_path, thumb_r.inset(1.0), 120);
        let tx = thumb_r.x + thumb_r.w + 8.0;
        let label = if item.has_ocr_text() {
            item.ocr_text.replace(['\r', '\n'], " ")
        } else {
            item.summary.clone()
        };
        c.draw_text(
            &label,
            RectF::new(tx, bot_y, (gr.x + gr.w - pad_x - tx).max(20.0), bot_h),
            FontRole::Ui115Med,
            th.text_primary,
            TextAlign::Left,
            true,
        );
    } else if item.is_file() {
        let ic_r = RectF::new(gr.x + pad_x, bot_y + 4.0, 15.0, 15.0);
        draw_icon(c, IconKind::FileDoc, ic_r, th.accent);
        let title = st
            .file_meta_cache
            .get(&item.id)
            .map(|m| m.first.name.clone())
            .unwrap_or_else(|| item.summary.clone());
        c.draw_text(
            &title,
            RectF::new(ic_r.x + 20.0, bot_y, (gr.w - pad_x * 2.0 - 20.0).max(20.0), bot_h),
            FontRole::Ui115Med,
            th.text_primary,
            TextAlign::Left,
            true,
        );
    } else {
        let sens = if st.settings_mgr.settings.auto_mask_sensitive_data {
            let ins = inspect_and_mask(&item.content);
            if ins.is_sensitive && !st.revealed_masks.contains(&item.id) {
                Some(ins.masked_text)
            } else {
                None
            }
        } else {
            None
        };
        let preview = if let Some(masked) = sens {
            masked
        } else if let Some(title) = custom_card_title(item) {
            title.to_string()
        } else {
            item.content
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(72)
                .collect()
        };
        c.draw_text(
            &preview,
            RectF::new(gr.x + pad_x, bot_y, (gr.w - pad_x * 2.0).max(20.0), bot_h),
            FontRole::Ui115Med,
            th.text_primary,
            TextAlign::Left,
            true,
        );
    }
}

pub fn draw_toast(c: &Canvas<'_>, st: &mut AppState, th: &ThemeRuntime, bounds: RectF) {
    let Some(msg) = st.active_toast().map(|s| s.to_string()) else {
        return;
    };
    let tw = (c.gfx.measure_text_width(&msg, FontRole::Ui115Med) + 28.0).clamp(80.0, bounds.w - 40.0);
    let th_h = 28.0;
    let r = RectF::new(
        bounds.x + (bounds.w - tw) * 0.5,
        bounds.y + bounds.h - 42.0 - th_h,
        tw,
        th_h,
    );
    let bg = if th.spec.is_light {
        Rgba::new(0x1D, 0x1D, 0x1F, 236)
    } else {
        Rgba::new(0xF4, 0xF4, 0xF5, 240)
    };
    let fg = if th.spec.is_light {
        Rgba::new(255, 255, 255, 255)
    } else {
        Rgba::new(0x11, 0x11, 0x14, 255)
    };
    c.fill_rounded(r, 14.0, bg);
    c.draw_text(&msg, r, FontRole::Ui115Med, fg, TextAlign::Center, true);
}

pub trait RgbaAlphaExt {
    fn with_alpha_override(self, a: u8) -> Rgba;
}

impl RgbaAlphaExt for Rgba {
    fn with_alpha_override(self, a: u8) -> Rgba {
        Rgba::new(self.r, self.g, self.b, a)
    }
}

#[cfg(test)]
mod top_row_geometry_tests {
    use super::*;

    /// Window padding assumed around the card (10 px each side in the compact list).
    const CARD_INSET: f32 = 16.0;
    const PAD_X: f32 = 10.0;
    const EPS: f32 = 0.01;
    /// Advance of the essential numbered multi-select chip (two-digit case is wider).
    const NUM_CHIP: f32 = 17.0 + CARD_TOP_CHIP_GAP;

    fn card_w(window_w: f32) -> f32 {
        window_w - CARD_INSET * 2.0
    }

    fn row_layout(
        window_w: f32,
        cluster_w: f32,
        source_w: Option<f32>,
        essential_w: f32,
    ) -> CardTopRowLayout {
        card_top_row_layout(
            CARD_INSET,
            card_w(window_w),
            PAD_X,
            cluster_w,
            source_w,
            essential_w,
        )
    }

    fn hover_row(
        window_w: f32,
        actions: usize,
        source_w: Option<f32>,
        essential_w: f32,
    ) -> CardTopRowLayout {
        row_layout(
            window_w,
            card_top_row_action_width(actions),
            source_w,
            essential_w,
        )
    }

    fn quiet_row(window_w: f32, source_w: Option<f32>, essential_w: f32) -> CardTopRowLayout {
        row_layout(
            window_w,
            card_top_row_quiet_width(true),
            source_w,
            essential_w,
        )
    }

    /// Optional badge advances used by the renderer, in draw order (0.0 == absent).
    fn sample_badges() -> [f32; 6] {
        [11.0, 60.0, 40.0, 70.0, 45.0, 24.0]
    }

    #[test]
    fn action_count_matches_rendered_button_set() {
        assert_eq!(card_action_button_count(true, false, false, false), 7);
        assert_eq!(card_action_button_count(false, true, false, false), 7);
        assert_eq!(card_action_button_count(false, false, true, false), 7);
        assert_eq!(card_action_button_count(false, false, false, true), 7);
        assert_eq!(card_action_button_count(false, false, false, false), 6);
        assert!((card_top_row_action_width(7) - card_top_row_action_width(6) - 23.0).abs() < EPS);
        assert!((card_top_row_action_width(7) - 169.0).abs() < EPS);
        assert!((card_top_row_quiet_width(true) - 100.0).abs() < EPS);
        assert!((card_top_row_quiet_width(false) - 78.0).abs() < EPS);
    }

    #[test]
    fn long_source_label_keeps_positive_slot_at_320_and_360() {
        for window_w in [320.0f32, 360.0] {
            for actions in [6usize, 7] {
                for essential in [0.0f32, NUM_CHIP] {
                    let l = hover_row(window_w, actions, Some(1000.0), essential);
                    assert!(
                        l.source_visible,
                        "source hidden at window {window_w}, {actions} actions, essential {essential}"
                    );
                    assert!(l.source_w >= CARD_SOURCE_MIN_W);
                    assert!(l.source_w <= l.content_w - essential + EPS);
                    assert!(l.badge_budget >= 0.0);
                    // The reserved slot ends exactly at the button cluster, never under it.
                    assert!((l.source_x + l.source_w - l.right_x).abs() < EPS);
                    assert!(l.source_x >= l.left_x + essential - EPS);
                }
            }
        }
    }

    #[test]
    fn chips_never_overlap_the_source_label_or_action_buttons() {
        for window_w in [320.0f32, 360.0, 480.0, 640.0] {
            for actions in [6usize, 7] {
                for source_w in [None, Some(0.0), Some(46.0), Some(220.0), Some(4000.0)] {
                    for essential in [0.0f32, NUM_CHIP, 22.0 + CARD_TOP_CHIP_GAP] {
                        let l = hover_row(window_w, actions, source_w, essential);
                        let fits = card_fit_badges(&sample_badges(), l.badge_budget);
                        let optional: f32 = fits.iter().flatten().sum();
                        let chip_end = l.left_x + essential.min(l.content_w) + optional;
                        assert!(
                            chip_end <= l.right_x + EPS,
                            "chips overrun buttons at {window_w}/w{actions}/s{source_w:?}"
                        );
                        assert!(optional <= l.badge_budget + EPS);
                        if l.source_visible {
                            assert!(
                                chip_end <= l.source_x + EPS,
                                "chips overlap the label at {window_w}/w{actions}/s{source_w:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn narrow_card_still_shows_ellipsized_source() {
        // 280 px window with 7 actions and a selected card: the row after the essential chip is
        // only ~47 px wide (well under the old 36 px cutoff), yet the label keeps a real slot.
        let l = hover_row(280.0, 7, Some(1000.0), NUM_CHIP);
        assert!(l.content_w > CARD_SOURCE_MIN_W);
        assert!(l.source_visible);
        assert!((l.source_w - (l.content_w - NUM_CHIP)).abs() < EPS);
        assert!((l.source_x - (l.left_x + NUM_CHIP)).abs() < EPS);
        // No room left for optional badges, so they are all suppressed instead of overlapping.
        assert_eq!(l.badge_budget, 0.0);
        assert_eq!(
            card_fit_badges(&sample_badges(), l.badge_budget),
            vec![None, None, None, None, None, None]
        );
    }

    #[test]
    fn long_label_is_clamped_not_dropped() {
        let l = hover_row(360.0, 7, Some(5000.0), NUM_CHIP);
        assert!(l.source_visible);
        assert!((l.source_w - (l.content_w - NUM_CHIP)).abs() < EPS);
        assert!(l.source_w > CARD_SOURCE_MIN_W);
        let r = l.source_rect(7.0, 18.0);
        assert!((r.w - l.source_w).abs() < EPS);
        assert!((r.x - l.source_x).abs() < EPS);
        assert!((r.x + r.w - l.right_x).abs() < EPS);
    }

    #[test]
    fn empty_source_returns_budget_to_badges() {
        let l = hover_row(360.0, 7, None, NUM_CHIP);
        assert!(!l.source_visible);
        assert_eq!(l.source_w, 0.0);
        assert!((l.source_x - l.right_x).abs() < EPS);
        assert!(l.badge_budget + CARD_TOP_CHIP_GAP <= l.content_w - NUM_CHIP + EPS);
        let fits = card_fit_badges(&sample_badges(), l.badge_budget);
        assert!(fits[0].is_some());
        assert!(fits.iter().filter(|f| f.is_some()).count() >= 2);
    }

    #[test]
    fn typical_label_leaves_room_for_badges() {
        // ~46 px label ("VS Code"): pinned dot + tag pill still fit at 360 px and 640 px.
        for window_w in [360.0f32, 640.0] {
            let l = hover_row(window_w, 7, Some(46.0), NUM_CHIP);
            assert!(l.source_visible);
            assert!(l.badge_budget > 0.0);
            let fits = card_fit_badges(&sample_badges(), l.badge_budget);
            assert!(fits[0].is_some(), "pinned dot suppressed at {window_w}");
        }
        let wide = hover_row(640.0, 7, Some(46.0), NUM_CHIP);
        let fits = card_fit_badges(&sample_badges(), wide.badge_budget);
        assert!(fits.iter().filter(|f| f.is_some()).count() >= 2);
    }

    #[test]
    fn quiet_row_also_reserves_the_label() {
        for window_w in [320.0f32, 360.0] {
            let l = quiet_row(window_w, Some(120.0), 0.0);
            assert!(l.source_visible);
            assert!((l.source_x + l.source_w - l.right_x).abs() < EPS);
            assert!(l.source_x > l.left_x);
        }
    }

    #[test]
    fn badges_fill_in_order_and_stop_at_budget() {
        assert_eq!(
            card_fit_badges(&[60.0, 60.0, 60.0], 130.0),
            vec![Some(60.0), Some(60.0), None]
        );
        // Once a badge is suppressed, later (smaller) badges stay suppressed: order is stable.
        assert_eq!(card_fit_badges(&[60.0, 20.0], 50.0), vec![None, None]);
        // Absent badges are skipped without closing the chain.
        assert_eq!(
            card_fit_badges(&[0.0, 60.0, 0.0, 20.0], 100.0),
            vec![None, Some(60.0), None, Some(20.0)]
        );
        assert_eq!(card_fit_badges(&[], 10.0), Vec::<Option<f32>>::new());
        // Every badge in the renderer list is optional and budget-gated.
        assert_eq!(
            card_fit_badges(&sample_badges(), 0.0),
            vec![None, None, None, None, None, None]
        );
    }

    #[test]
    fn essential_multiselect_chip_is_never_budgeted_away() {
        // The essential chip is carved out before the label, so a huge label can never push it
        // off the row: the chip always fits and the optional badges yield instead.
        let l = hover_row(320.0, 7, Some(4000.0), NUM_CHIP);
        assert!(l.source_visible);
        assert!(l.source_x >= l.left_x + NUM_CHIP - EPS);
        assert_eq!(l.badge_budget, 0.0);
        // Two-digit order badge (>= 10) is wider but is still reserved, not budget-gated.
        let wide = hover_row(320.0, 7, Some(4000.0), 22.0 + CARD_TOP_CHIP_GAP);
        assert!(wide.source_x >= wide.left_x + 22.0 + CARD_TOP_CHIP_GAP - EPS);
        // Label yields only when the row genuinely cannot hold both.
        let tiny = hover_row(240.0, 7, Some(4000.0), NUM_CHIP);
        assert!(!tiny.source_visible);
        assert!(tiny.content_w >= NUM_CHIP);
    }

    #[test]
    fn zero_content_row_alone_hides_the_label() {
        let l = card_top_row_layout(0.0, 10.0, PAD_X, 200.0, Some(50.0), 0.0);
        assert_eq!(l.content_w, 0.0);
        assert!(!l.source_visible);
        assert_eq!(l.source_x, l.left_x);
    }
}
