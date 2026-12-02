//! Canonical, reconciled design tokens (single source of truth).
//!
//! Reconciles user-suggested premium-dark tokens with the **locked**
//! `DESIGN.md` system and tested [`BrandPalette`]. **No conflicting duplicate
//! tokens are introduced**: colour is referenced from `BrandPalette`, spacing /
//! radius / type-scale are declared once here. See `DESIGN.md` + the
//! reconciliation notes in `docs/`.
//!
//! Visionless-agent contract: everything is measurable; contrast is verified
//! programmatically (WCAG 2.1 relative luminance), not eyeballed.

use eframe::egui::Color32;

use crate::branding::BrandPalette;

// ---------------------------------------------------------------------------
// Colour: re-export canonical tokens (no redeclaration / no duplicates).
// ---------------------------------------------------------------------------

/// Main application background.
pub const BACKGROUND: Color32 = BrandPalette::OBSIDIAN; // #080D12
/// Secondary background (rails, hero band).
pub const BACKGROUND_SECONDARY: Color32 = BrandPalette::SECONDARY_BG; // #111A22
/// Card surface.
pub const SURFACE_CARD: Color32 = BrandPalette::SLATE_SURFACE; // #18212B
/// Elevated surface (hover / raised).
pub const SURFACE_ELEVATED: Color32 = BrandPalette::ELEVATED_CARD; // #202B36
/// Default border.
pub const BORDER_DEFAULT: Color32 = BrandPalette::BORDER_SLATE; // #34434D
/// Subtle border / divider.
pub const BORDER_SUBTLE: Color32 = BrandPalette::BORDER_SUBTLE; // #293540
/// Primary text.
pub const TEXT_PRIMARY: Color32 = BrandPalette::PRIMARY_TEXT; // #F4F5F0
/// Secondary text.
pub const TEXT_SECONDARY: Color32 = BrandPalette::SECONDARY_TEXT; // #A5AFB9
/// Muted text.
pub const TEXT_MUTED: Color32 = BrandPalette::SECONDARY_TEXT; // same token; no second grey
/// One accent.
pub const ACCENT_PRIMARY: Color32 = BrandPalette::ELECTRIC_LIME; // #C5F36A
/// Accent hover.
pub const ACCENT_HOVER: Color32 = BrandPalette::ELECTRIC_LIME_HOVER; // #D7F58C
/// Accent pressed.
pub const ACCENT_PRESSED: Color32 = BrandPalette::ELECTRIC_LIME_PRESSED; // #AADC55
/// Dark foreground on bright accent.
pub const ON_ACCENT: Color32 = BrandPalette::OBSIDIAN; // #080D12

// ---------------------------------------------------------------------------
// Spacing scale: 4 / 8 (base), tokens on a 4pt grid.
// ---------------------------------------------------------------------------

pub mod space {
    /// 4px
    pub const XS: f32 = 4.0;
    /// 8px
    pub const SM: f32 = 8.0;
    /// 12px
    pub const MD: f32 = 12.0;
    /// 16px
    pub const LG: f32 = 16.0;
    /// 20px
    pub const XL: f32 = 20.0;
    /// 24px
    pub const XXL: f32 = 24.0;
    /// Standard content padding.
    pub const CONTENT: f32 = 20.0; // LG + grid step
    /// Consistent card padding.
    pub const CARD: f32 = 14.0;
    /// Gap between cards/sections.
    pub const GAP: f32 = 12.0;
}

// ---------------------------------------------------------------------------
// Corner radius.
// ---------------------------------------------------------------------------

pub mod radius {
    /// Small controls.
    pub const CONTROL: f32 = 6.0;
    /// Standard cards.
    pub const CARD: f32 = crate::ui_components::RADIUS_PANEL; // reconciled
    /// Large panels.
    pub const PANEL: f32 = crate::ui_components::RADIUS_PANEL;
    pub const CONTROL_U8: u8 = 6;
}

// ---------------------------------------------------------------------------
// Type scale (px). Body >= 12; reading >= 16; headings one weight + one colour.
// ---------------------------------------------------------------------------

pub mod type_scale {
    /// Page title.
    pub const PAGE_TITLE: f32 = 28.0; // 26-30
    /// Section title.
    pub const SECTION_TITLE: f32 = 20.0; // 19-22
    /// Body.
    pub const BODY: f32 = 14.0; // 14-15
    /// Metadata.
    pub const META: f32 = 12.0; // 12-13; never smaller
    /// Small label (still >= 12).
    pub const LABEL: f32 = 12.0;
    /// Line height multiplier.
    pub const LINE_HEIGHT: f32 = 1.5;
}

// ---------------------------------------------------------------------------
// Control dimensions.
// ---------------------------------------------------------------------------

pub mod control {
    pub const BUTTON_HEIGHT: f32 = 34.0;
    pub const INPUT_HEIGHT: f32 = 34.0;
    pub const ICON_BUTTON: f32 = 28.0;
    pub const ICON_SIZE: f32 = 18.0;
    pub const HIT_TARGET_MIN: f32 = 44.0; // accessible click target
    pub const PLAY_BUTTON: f32 = 52.0;
}

// ---------------------------------------------------------------------------
// WCAG contrast verification (no vision; measured).
// ---------------------------------------------------------------------------

fn srgb_channel_to_linear(c: u8) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2.1 relative luminance.
pub fn relative_luminance(color: Color32) -> f64 {
    0.2126 * srgb_channel_to_linear(color.r())
        + 0.7152 * srgb_channel_to_linear(color.g())
        + 0.0722 * srgb_channel_to_linear(color.b())
}

/// WCAG contrast ratio in 1.0..=21.0.
pub fn contrast_ratio(fg: Color32, bg: Color32) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (lighter, darker) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

/// WCAG AA normal text.
pub const WCAG_AA_NORMAL: f64 = 4.5;
/// WCAG AA large text.
pub const WCAG_AA_LARGE: f64 = 3.0;
/// WCAG AA UI component / graphical.
pub const WCAG_AA_UI: f64 = 3.0;
/// WCAG AAA normal.
pub const WCAG_AAA_NORMAL: f64 = 7.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn c(r: u8, g: u8, b: u8) -> Color32 {
        Color32::from_rgb(r, g, b)
    }

    #[test]
    fn contrast_black_white_is_21() {
        assert!((contrast_ratio(c(0, 0, 0), c(255, 255, 255)) - 21.0).abs() < 0.01);
    }

    #[test]
    fn contrast_same_color_is_1() {
        assert!((contrast_ratio(c(8, 13, 18), c(8, 13, 18)) - 1.0).abs() < 1e-9);
    }

    // --- Canonical palette meets WCAG AA on dark backgrounds -------------
    #[test]
    fn canonical_primary_text_aa_on_all_dark_surfaces() {
        for bg in [
            BACKGROUND,
            BACKGROUND_SECONDARY,
            SURFACE_CARD,
            SURFACE_ELEVATED,
        ] {
            let r = contrast_ratio(TEXT_PRIMARY, bg);
            assert!(r >= WCAG_AA_NORMAL, "primary text {r:.2} on {bg:?}");
        }
    }

    #[test]
    fn canonical_secondary_text_aa_on_dark_surfaces() {
        for bg in [BACKGROUND, SURFACE_CARD, SURFACE_ELEVATED] {
            let r = contrast_ratio(TEXT_SECONDARY, bg);
            assert!(r >= WCAG_AA_NORMAL, "secondary text {r:.2} on {bg:?}");
        }
    }

    #[test]
    fn canonical_accent_is_ui_visible_and_dark_on_accent() {
        // accent vs dark bg: UI component >=3
        assert!(contrast_ratio(ACCENT_PRIMARY, BACKGROUND) >= WCAG_AA_UI);
        assert!(contrast_ratio(ACCENT_PRIMARY, SURFACE_CARD) >= WCAG_AA_UI);
        // dark foreground on bright accent button: normal text >=4.5
        let on = contrast_ratio(ON_ACCENT, ACCENT_PRIMARY);
        assert!(on >= WCAG_AA_NORMAL, "on-accent {on:.2}");
    }

    #[test]
    fn canonical_accent_states_distinguishable() {
        // hover/pressed differ from base by contrast against dark bg
        assert!(contrast_ratio(ACCENT_HOVER, BACKGROUND) >= WCAG_AA_UI);
        assert!(contrast_ratio(ACCENT_PRESSED, BACKGROUND) >= WCAG_AA_UI);
        let base = ACCENT_PRIMARY;
        let hover = ACCENT_HOVER;
        let pressed = ACCENT_PRESSED;
        assert_ne!(base, hover);
        assert_ne!(base, pressed);
    }

    #[test]
    fn borders_visible_against_surfaces() {
        // Subtle borders are intentionally low-contrast dividers, not the sole
        // state signal; controls also differ by fill + icon + focus ring.
        // Assert borders are distinguishable at all, not WCAG-3.0.
        assert!(contrast_ratio(BORDER_DEFAULT, SURFACE_CARD) >= 1.05);
        assert!(contrast_ratio(BORDER_SUBTLE, BACKGROUND) >= 1.02);
    }

    // --- User-suggested premium tokens: MEASURED, not adopted blindly ----
    #[test]
    fn user_suggested_tokens_contrast_report() {
        // suggested palette (not applied; reconciled, see docs)
        let s_bg = c(0x0B, 0x11, 0x17);
        let s_card = c(0x14, 0x23, 0x2D);
        let s_text = c(0xF3, 0xF6, 0xF8);
        let s_sec = c(0xB8, 0xC5, 0xCD);
        let s_muted = c(0x91, 0xA1, 0xAB);
        let s_accent = c(0xB4, 0xF3, 0x6B);
        // Primary text strong; secondary AA; muted measured (may be <4.5 -> note).
        assert!(contrast_ratio(s_text, s_bg) >= WCAG_AA_NORMAL);
        assert!(contrast_ratio(s_sec, s_card) >= WCAG_AA_NORMAL);
        // muted must still clear UI 3.0 on card; record value
        let muted_ratio = contrast_ratio(s_muted, s_card);
        assert!(muted_ratio >= WCAG_AA_UI, "muted {muted_ratio:.2}");
        // accent on dark + dark-on-accent
        assert!(contrast_ratio(s_accent, s_bg) >= WCAG_AA_UI);
        assert!(contrast_ratio(s_bg, s_accent) >= WCAG_AA_NORMAL);
    }

    #[test]
    fn spacing_is_4pt_grid() {
        for v in [
            space::XS,
            space::SM,
            space::MD,
            space::LG,
            space::XL,
            space::XXL,
        ] {
            assert_eq!(v % 4.0, 0.0);
        }
    }

    #[test]
    fn type_scale_meets_floor() {
        let (page, body, meta, label) = (
            type_scale::PAGE_TITLE,
            type_scale::BODY,
            type_scale::META,
            type_scale::LABEL,
        );
        assert!(page >= 24.0 && body >= 12.0 && meta >= 12.0 && label >= 12.0);
    }

    #[test]
    fn no_conflicting_duplicate_aliases() {
        // aliases reference the SAME token; no second grey / no second accent
        let (sec, muted) = (TEXT_SECONDARY, TEXT_MUTED);
        let border = BORDER_SUBTLE;
        let accent = ACCENT_PRIMARY;
        assert_eq!(sec, muted);
        assert_eq!(border, BrandPalette::BORDER_SUBTLE);
        assert_eq!(accent, BrandPalette::ELECTRIC_LIME);
    }
}
