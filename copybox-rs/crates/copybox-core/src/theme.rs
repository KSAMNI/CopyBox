/// Single Source of Truth theme palette & alpha math.
///
/// The palette set is intentionally tiny: CopyBox follows the Windows light/dark setting,
/// so only `LIGHT_SPEC` and `DARK_SPEC` exist (the old Aurora/Sunset/Ocean presets are retired).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn with_alpha(self, a: u8) -> Rgba {
        Rgba {
            r: self.r,
            g: self.g,
            b: self.b,
            a,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn to_f32_tuple(self) -> (f32, f32, f32, f32) {
        (
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteSpec {
    pub is_light: bool,
    pub canvas: Rgb,
    pub header: Rgb,
    pub surface: Rgb,
    pub surface_hover: Rgb,
    pub border: Rgb,
    pub text_primary: Rgb,
    pub text_secondary: Rgb,
    pub accent: Rgb,
    pub code_bg: Rgb,
    pub code_text: Rgb,
    pub input_bg: Rgb,
    pub code_key: Rgb,
    pub code_str: Rgb,
    pub code_brace: Rgb,
    pub code_num: Rgb,
}

/// Dark palette: neutral Windows 11 surfaces with the Fluent accent blue.
pub const DARK_SPEC: PaletteSpec = PaletteSpec {
    is_light: false,
    canvas: Rgb::new(0x20, 0x20, 0x20),
    header: Rgb::new(0x20, 0x20, 0x20),
    surface: Rgb::new(0x2D, 0x2D, 0x2D),
    surface_hover: Rgb::new(0x38, 0x38, 0x38),
    border: Rgb::new(0x3F, 0x3F, 0x3F),
    text_primary: Rgb::new(0xFF, 0xFF, 0xFF),
    text_secondary: Rgb::new(0xC7, 0xC7, 0xC7),
    accent: Rgb::new(0x60, 0xCD, 0xFF),
    code_bg: Rgb::new(0x1B, 0x1B, 0x1B),
    code_text: Rgb::new(0xA1, 0xE3, 0xCB),
    input_bg: Rgb::new(0x2D, 0x2D, 0x2D),
    code_key: Rgb::new(0x7D, 0xD3, 0xFC),
    code_str: Rgb::new(0xFB, 0xBF, 0x24),
    code_brace: Rgb::new(0x94, 0xA3, 0xB8),
    code_num: Rgb::new(0xC0, 0x84, 0xFC),
};

/// Light palette: neutral Windows 11 surfaces with the Fluent dark accent blue.
pub const LIGHT_SPEC: PaletteSpec = PaletteSpec {
    is_light: true,
    canvas: Rgb::new(0xF3, 0xF3, 0xF3),
    header: Rgb::new(0xF3, 0xF3, 0xF3),
    surface: Rgb::new(0xFF, 0xFF, 0xFF),
    surface_hover: Rgb::new(0xF7, 0xF7, 0xF7),
    border: Rgb::new(0xE5, 0xE5, 0xE5),
    text_primary: Rgb::new(0x1A, 0x1A, 0x1A),
    text_secondary: Rgb::new(0x60, 0x60, 0x60),
    accent: Rgb::new(0x00, 0x67, 0xC0),
    code_bg: Rgb::new(0xF7, 0xF7, 0xF7),
    code_text: Rgb::new(0x0F, 0x76, 0x6E),
    input_bg: Rgb::new(0xFF, 0xFF, 0xFF),
    code_key: Rgb::new(0x03, 0x69, 0xA1),
    code_str: Rgb::new(0xB4, 0x53, 0x09),
    code_brace: Rgb::new(0x47, 0x55, 0x69),
    code_num: Rgb::new(0x7E, 0x22, 0xCE),
};

/// Resolves the Windows app theme (`true` = dark) to the palette key accepted by
/// [`get_spec`] / [`is_light_theme`]. The host reads the OS setting and passes the result.
pub fn system_theme_mode(system_is_dark: bool) -> &'static str {
    if system_is_dark {
        "Dark"
    } else {
        "Light"
    }
}

/// Maps a theme key to its palette. Anything that is not `Light` falls back to the
/// dark palette, so retired preset names (`Aurora`/`Sunset`/`Ocean`), `Custom` and the
/// `System` marker all resolve to a valid spec.
pub fn get_spec(theme_mode: &str) -> PaletteSpec {
    if is_light_theme(theme_mode) {
        LIGHT_SPEC
    } else {
        DARK_SPEC
    }
}

pub fn is_light_theme(theme_mode: &str) -> bool {
    theme_mode.eq_ignore_ascii_case("Light")
}

/// 0% transparency = 1.0 fully opaque; prevent bogus <= 0.001 values from clamping to 0.15 (85% transparency)
pub fn normalize_window_opacity(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.001 {
        1.0
    } else {
        raw.clamp(0.15, 1.0)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ComputedAlphas {
    pub canvas_alpha: u8,
    pub header_alpha: u8,
    pub card_alpha: u8,
}

pub fn compute_alphas(backdrop_material: &str, raw_opacity: f64) -> ComputedAlphas {
    let op = normalize_window_opacity(raw_opacity);
    let is_mica = backdrop_material.eq_ignore_ascii_case("Mica");
    let is_acrylic = backdrop_material.eq_ignore_ascii_case("Acrylic");

    if (is_mica || is_acrylic) && op >= 0.99 {
        let base_alpha = (op * 255.0).round() as i32;
        let canvas_a = if is_acrylic {
            (base_alpha - 60).clamp(38, 255) as u8
        } else {
            (base_alpha - 25).clamp(72, 255) as u8
        };
        let header_a = (canvas_a as i32 + 24).clamp(64, 255) as u8;
        let card_a = (canvas_a as i32 + 42).clamp(118, 255) as u8;
        ComputedAlphas {
            canvas_alpha: canvas_a,
            header_alpha: header_a,
            card_alpha: card_a,
        }
    } else if op >= 0.995 {
        ComputedAlphas {
            canvas_alpha: 255,
            header_alpha: 255,
            card_alpha: 255,
        }
    } else {
        // Per-pixel background-only translucency with Porter-Duff SRC_OVER compensation:
        // Header and cards composite on top of canvas_bg, so solving each layer's alpha
        // against a linear target composite opacity prevents heavy double-alpha stacking
        // while keeping clean glass backing behind 100% opaque (alpha=255) text & icons.
        let a_canvas = (0.08 + 0.92 * op.powf(1.6)).clamp(0.12, 0.98);
        let eff_header = (0.22 + 0.78 * op).clamp(0.28, 0.99);
        let eff_card = (0.24 + 0.76 * op).clamp(0.30, 0.99);
        let inv = (1.0 - a_canvas).max(0.01);
        let a_header = ((eff_header - a_canvas) / inv).clamp(0.20, 0.95);
        let a_card = ((eff_card - a_canvas) / inv).clamp(0.24, 0.96);
        ComputedAlphas {
            canvas_alpha: (a_canvas * 255.0).round().clamp(30.0, 255.0) as u8,
            header_alpha: (a_header * 255.0).round().clamp(48.0, 255.0) as u8,
            card_alpha: (a_card * 255.0).round().clamp(60.0, 255.0) as u8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dark_palette_matches_neutral_windows11_spec() {
        let s = DARK_SPEC;
        assert!(!s.is_light);
        assert_eq!(s.canvas, Rgb::new(0x20, 0x20, 0x20));
        assert_eq!(s.header, s.canvas);
        assert_eq!(s.surface, Rgb::new(0x2D, 0x2D, 0x2D));
        assert_eq!(s.surface_hover, Rgb::new(0x38, 0x38, 0x38));
        assert_eq!(s.border, Rgb::new(0x3F, 0x3F, 0x3F));
        assert_eq!(s.text_primary, Rgb::new(0xFF, 0xFF, 0xFF));
        assert_eq!(s.text_secondary, Rgb::new(0xC7, 0xC7, 0xC7));
        assert_eq!(s.accent, Rgb::new(0x60, 0xCD, 0xFF));
    }

    #[test]
    fn test_light_palette_matches_neutral_windows11_spec() {
        let s = LIGHT_SPEC;
        assert!(s.is_light);
        assert_eq!(s.canvas, Rgb::new(0xF3, 0xF3, 0xF3));
        assert_eq!(s.header, s.canvas);
        assert_eq!(s.surface, Rgb::new(0xFF, 0xFF, 0xFF));
        assert_eq!(s.surface_hover, Rgb::new(0xF7, 0xF7, 0xF7));
        assert_eq!(s.border, Rgb::new(0xE5, 0xE5, 0xE5));
        assert_eq!(s.text_primary, Rgb::new(0x1A, 0x1A, 0x1A));
        assert_eq!(s.text_secondary, Rgb::new(0x60, 0x60, 0x60));
        assert_eq!(s.accent, Rgb::new(0x00, 0x67, 0xC0));
    }

    #[test]
    fn test_light_and_dark_specs_are_distinct_and_consistent() {
        assert_ne!(DARK_SPEC, LIGHT_SPEC);
        for spec in [DARK_SPEC, LIGHT_SPEC] {
            // Surfaces must be layered: canvas (header) < surface < hover.
            assert_ne!(spec.surface, spec.canvas);
            assert_ne!(spec.surface_hover, spec.surface);
            assert_ne!(spec.border, spec.surface);
            assert_ne!(spec.accent, spec.text_primary);
        }
    }

    #[test]
    fn test_get_spec_and_is_light_theme_only_know_light_and_dark() {
        assert_eq!(get_spec("Light"), LIGHT_SPEC);
        assert_eq!(get_spec("light"), LIGHT_SPEC);
        assert_eq!(get_spec("Dark"), DARK_SPEC);
        assert_eq!(get_spec("dark"), DARK_SPEC);
        assert!(is_light_theme("Light"));
        assert!(!is_light_theme("Dark"));

        // Retired presets, custom themes and the System marker fall back to dark.
        for stale in ["Aurora", "Sunset", "Ocean", "Custom", "System", ""] {
            assert_eq!(get_spec(stale), DARK_SPEC, "stale mode: {stale}");
            assert!(!is_light_theme(stale), "stale mode: {stale}");
        }

        // The host maps the Windows setting through system_theme_mode().
        assert_eq!(system_theme_mode(true), "Dark");
        assert_eq!(system_theme_mode(false), "Light");
        assert_eq!(get_spec(system_theme_mode(false)), LIGHT_SPEC);
        assert_eq!(get_spec(system_theme_mode(true)), DARK_SPEC);
    }
}
