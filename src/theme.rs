//! Unified Tayf design system (`theme`): single source of truth for spacing, typography,
//! corner radii, opaque theme colors (Dark, OLED Dark, Light), vector icon IDs, and shared
//! critically damped spring motion parameters across both Settings Studio and Picker.

use crate::config::{AccentPreset, SettingsTheme};
pub use crate::motion::{ease_out_cubic, expand_bezier, Spring1D};

/// 4 px spatial rhythm tokens shared across Settings Studio and Picker HUD.
pub struct Spacing;
impl Spacing {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 20.0;
    pub const SIDEBAR_W: f32 = 236.0;
    pub const CARD_PAD: f32 = 18.0;
    pub const ROW_MIN_H: f32 = 44.0;
    pub const SEARCH_H: f32 = 34.0;
    pub const BADGE_H: f32 = 24.0;
}

/// Consistent typographic hierarchy (Segoe UI / Arabic fallback, scaled cleanly with DPI).
pub struct TypeScale;
impl TypeScale {
    pub const PAGE_TITLE: f32 = 24.0;
    pub const CARD_TITLE: f32 = 15.5;
    pub const BODY: f32 = 13.5;
    pub const SUB_LABEL: f32 = 12.0;
    pub const CAPTION: f32 = 12.0;
    pub const MICRO: f32 = 11.0;
}

/// Corner radii shared across cards, tiles, controls, and picker elements.
pub struct Radius;
impl Radius {
    pub const CARD: f32 = 14.0;
    pub const TILE: f32 = 12.0;
    pub const CONTROL: f32 = 10.0;
    pub const PILL: f32 = 8.0;
    pub const BADGE: f32 = 7.0;
    pub const PICKER_CARD: f32 = 16.0;
    pub const PICKER_CONTROL: f32 = 10.0;
}

/// Shared motion timings & spring stiffness constants (all respect `reduce_motion`).
pub struct Motion;
impl Motion {
    pub const PAGE_SPRING_OMEGA: f32 = 24.0;
    pub const TOGGLE_SPRING_OMEGA: f32 = 26.0;
}

/// Shared semantic icon identifiers rendered as crisp vector strokes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeIcon {
    Appearance,
    Clock,
    Library,
    Transitions,
    General,
}

/// Portable RGB color token (0..=255) independent of egui or Direct2D.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn to_f32_tuple(self) -> (f32, f32, f32) {
        (self.r as f32 / 255.0, self.g as f32 / 255.0, self.b as f32 / 255.0)
    }

    pub const fn to_f32_array(self) -> [f32; 3] {
        [self.r as f32 / 255.0, self.g as f32 / 255.0, self.b as f32 / 255.0]
    }

    /// Windows COLORREF (`0x00BBGGRR`) for DWM titlebar / border attributes.
    pub const fn to_win32_bgr(self) -> u32 {
        ((self.b as u32) << 16) | ((self.g as u32) << 8) | (self.r as u32)
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self {
            r: (self.r as f32 * inv + other.r as f32 * t).round() as u8,
            g: (self.g as f32 * inv + other.g as f32 * t).round() as u8,
            b: (self.b as f32 * inv + other.b as f32 * t).round() as u8,
        }
    }
}

/// Complete opaque surface & ink palette for `Dark`, `OLED Dark`, and `Light` themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeTokens {
    pub is_light: bool,
    pub bg: Rgb,
    pub sidebar: Rgb,
    pub surface: Rgb,
    pub surface_hover: Rgb,
    pub well: Rgb,
    pub border: Rgb,
    pub border_subtle: Rgb,
    pub top_sheen_alpha: u8,
    pub text: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    pub accent_alt: Rgb,
    pub accent_soft: Rgb,
    pub cta_text: Rgb,
    pub keycap_bg: Rgb,
    pub keycap_border: Rgb,
    pub ok: Rgb,
    pub err: Rgb,
    pub dwm_caption: Rgb,
    pub dwm_border: Rgb,
}

impl ThemeTokens {
    pub fn from_config(theme: SettingsTheme, preset: AccentPreset) -> Self {
        let is_light = theme == SettingsTheme::Light;
        let ([ar, ag, ab], [br, bg_c, bb]) = if is_light {
            preset.rgb_pair_light()
        } else {
            preset.rgb_pair()
        };
        let accent = Rgb::new(ar, ag, ab);
        let accent_alt = Rgb::new(br, bg_c, bb);

        match theme {
            SettingsTheme::Dark => {
                let surface = Rgb::new(23, 25, 30);
                Self {
                    is_light: false,
                    bg: Rgb::new(11, 12, 15),
                    sidebar: Rgb::new(15, 17, 22),
                    surface,
                    surface_hover: Rgb::new(30, 34, 44),
                    well: Rgb::new(14, 16, 21),
                    border: Rgb::new(38, 42, 50),
                    border_subtle: Rgb::new(29, 33, 42),
                    top_sheen_alpha: 18,
                    text: Rgb::new(236, 238, 242),
                    muted: Rgb::new(154, 161, 173),
                    accent,
                    accent_alt,
                    accent_soft: surface.mix(accent, 0.18),
                    cta_text: Rgb::new(11, 12, 15),
                    keycap_bg: Rgb::new(24, 27, 35),
                    keycap_border: Rgb::new(46, 52, 66),
                    ok: Rgb::new(118, 214, 154),
                    err: Rgb::new(242, 124, 142),
                    dwm_caption: Rgb::new(11, 12, 15),
                    dwm_border: Rgb::new(38, 42, 50),
                }
            }
            SettingsTheme::OledDark => {
                let surface = Rgb::new(10, 11, 15);
                Self {
                    is_light: false,
                    bg: Rgb::new(0, 0, 0),
                    sidebar: Rgb::new(5, 6, 8),
                    surface,
                    surface_hover: Rgb::new(19, 22, 30),
                    well: Rgb::new(0, 0, 0),
                    border: Rgb::new(28, 32, 43),
                    border_subtle: Rgb::new(20, 23, 31),
                    top_sheen_alpha: 20,
                    text: Rgb::new(248, 249, 252),
                    muted: Rgb::new(146, 154, 168),
                    accent,
                    accent_alt,
                    accent_soft: surface.mix(accent, 0.22),
                    cta_text: Rgb::new(0, 0, 0),
                    keycap_bg: Rgb::new(14, 16, 22),
                    keycap_border: Rgb::new(34, 39, 52),
                    ok: Rgb::new(112, 224, 156),
                    err: Rgb::new(248, 118, 138),
                    dwm_caption: Rgb::new(0, 0, 0),
                    dwm_border: Rgb::new(28, 32, 43),
                }
            }
            SettingsTheme::Light => {
                let surface = Rgb::new(255, 255, 255);
                Self {
                    is_light: true,
                    bg: Rgb::new(242, 244, 249),
                    sidebar: Rgb::new(234, 238, 246),
                    surface,
                    surface_hover: Rgb::new(244, 247, 252),
                    well: Rgb::new(246, 248, 252),
                    border: Rgb::new(214, 222, 236),
                    border_subtle: Rgb::new(224, 230, 242),
                    top_sheen_alpha: 190,
                    text: Rgb::new(20, 24, 36),
                    muted: Rgb::new(92, 102, 122),
                    accent,
                    accent_alt,
                    accent_soft: surface.mix(accent, 0.13),
                    cta_text: Rgb::new(255, 255, 255),
                    keycap_bg: Rgb::new(246, 248, 252),
                    keycap_border: Rgb::new(204, 213, 228),
                    ok: Rgb::new(20, 138, 86),
                    err: Rgb::new(206, 54, 78),
                    dwm_caption: Rgb::new(242, 244, 249),
                    dwm_border: Rgb::new(214, 222, 236),
                }
            }
        }
    }
}

/// Picker HUD & solid/dimmed theme-aware backdrop tokens derived directly from `ThemeTokens`.
#[derive(Clone, Copy, Debug)]
pub struct PickerThemeTokens {
    pub backdrop_rgb: [f32; 3],
    pub backdrop_alpha: f32,
    pub surface: (f32, f32, f32),
    pub border: (f32, f32, f32),
    pub text: (f32, f32, f32),
    pub muted: (f32, f32, f32),
    pub hover_rgb: (f32, f32, f32),
    pub surface_alpha: f32,
    pub border_alpha: f32,
    pub hover_alpha: f32,
    pub shadow_alpha: f32,
}

pub fn picker_theme_tokens(theme: SettingsTheme) -> PickerThemeTokens {
    let t = ThemeTokens::from_config(theme, AccentPreset::SpectralIndigo);
    match theme {
        SettingsTheme::Dark => PickerThemeTokens {
            backdrop_rgb: t.bg.to_f32_array(),
            backdrop_alpha: 0.88,
            surface: t.surface.to_f32_tuple(),
            border: t.border.to_f32_tuple(),
            text: t.text.to_f32_tuple(),
            muted: t.muted.to_f32_tuple(),
            hover_rgb: (1.0, 1.0, 1.0),
            surface_alpha: 0.95,
            border_alpha: 0.96,
            hover_alpha: 0.08,
            shadow_alpha: 0.42,
        },
        SettingsTheme::OledDark => PickerThemeTokens {
            backdrop_rgb: t.bg.to_f32_array(),
            backdrop_alpha: 0.93,
            surface: t.surface.to_f32_tuple(),
            border: t.border.to_f32_tuple(),
            text: t.text.to_f32_tuple(),
            muted: t.muted.to_f32_tuple(),
            hover_rgb: (1.0, 1.0, 1.0),
            surface_alpha: 0.97,
            border_alpha: 0.96,
            hover_alpha: 0.10,
            shadow_alpha: 0.48,
        },
        SettingsTheme::Light => PickerThemeTokens {
            backdrop_rgb: t.bg.to_f32_array(),
            backdrop_alpha: 0.91,
            surface: t.surface.to_f32_tuple(),
            border: t.border.to_f32_tuple(),
            text: t.text.to_f32_tuple(),
            muted: t.muted.to_f32_tuple(),
            hover_rgb: t.text.to_f32_tuple(),
            surface_alpha: 0.97,
            border_alpha: 0.96,
            hover_alpha: 0.07,
            shadow_alpha: 0.16,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_theme_tokens_cover_dark_oled_and_light_cleanly() {
        let dark = ThemeTokens::from_config(SettingsTheme::Dark, AccentPreset::SpectralIndigo);
        let oled = ThemeTokens::from_config(SettingsTheme::OledDark, AccentPreset::SpectralIndigo);
        let light = ThemeTokens::from_config(SettingsTheme::Light, AccentPreset::SpectralIndigo);

        assert!(!dark.is_light && !oled.is_light && light.is_light);
        assert_eq!(oled.bg, Rgb::new(0, 0, 0));
        assert_ne!(dark.bg, oled.bg);
        assert_ne!(dark.bg, light.bg);
        const {
            assert!(Spacing::ROW_MIN_H >= 44.0);
            assert!(Spacing::XS < Spacing::SM);
            assert!(Spacing::SM < Spacing::MD);
            assert!(Spacing::MD < Spacing::LG);
            assert!(Spacing::LG < Spacing::XL);
            assert!(Radius::PILL < Radius::CONTROL);
        }
        assert_eq!(Radius::PICKER_CARD, 16.0);
        assert_eq!(Radius::CONTROL, 10.0);

        let p_light = picker_theme_tokens(SettingsTheme::Light);
        let p_dark = picker_theme_tokens(SettingsTheme::Dark);
        assert!(p_light.backdrop_rgb[0] > 0.85);
        assert!(p_dark.backdrop_rgb[0] < 0.10);
        assert!(p_light.text.0 < 0.20, "Light picker text must stay high-contrast dark ink");
    }
}
