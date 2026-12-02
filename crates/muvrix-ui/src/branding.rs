//! Canonical branding, embedded official logo marks, and palette tokens.

use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, TextureHandle, Vec2};
use std::sync::OnceLock;

/// High-resolution PNG logo embedded into the binary.
pub const LOGO_PNG_BYTES: &[u8] = include_bytes!("../../../assets/branding/muvrix-logo.png");

/// Vector SVG mark embedded into the binary.
pub const LOGO_SVG_BYTES: &[u8] = include_bytes!("../../../assets/branding/muvrix-logo.svg");

/// Canonical color palette defining the MUVRIX design system.
#[derive(Debug, Clone, Copy)]
pub struct BrandPalette;

impl BrandPalette {
    /// Obsidian primary background (#080D12).
    pub const OBSIDIAN: Color32 = Color32::from_rgb(8, 13, 18);
    /// Secondary background (#111A22).
    pub const SECONDARY_BG: Color32 = Color32::from_rgb(17, 26, 34);
    /// Slate surfaces (#18212B).
    pub const SLATE_SURFACE: Color32 = Color32::from_rgb(24, 33, 43);
    /// Elevated cards and containers (#202B36).
    pub const ELEVATED_CARD: Color32 = Color32::from_rgb(32, 43, 54);
    /// Subtle borders and dividers (#293540).
    pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(41, 53, 64);
    /// Slate structural bezel and card borders (#34434D).
    pub const BORDER_SLATE: Color32 = Color32::from_rgb(52, 67, 77);
    /// Warm ivory primary text (#F4F5F0).
    pub const PRIMARY_TEXT: Color32 = Color32::from_rgb(244, 245, 240);
    /// Secondary text and metadata (#A5AFB9).
    pub const SECONDARY_TEXT: Color32 = Color32::from_rgb(165, 175, 185);
    /// Electric Lime signature accent (#C5F36A).
    pub const ELECTRIC_LIME: Color32 = Color32::from_rgb(197, 243, 106);
    /// Electric lime hover/highlight state (#D7F58C).
    pub const ELECTRIC_LIME_HOVER: Color32 = Color32::from_rgb(215, 245, 140);
    /// Electric lime pressed state (#AADC55).
    pub const ELECTRIC_LIME_PRESSED: Color32 = Color32::from_rgb(170, 220, 85);
    /// Alternate accent for the non-lime profile (#50B4FF).
    pub const ACCENT_BLUE: Color32 = Color32::from_rgb(80, 180, 255);
    /// Recessed slider rail.
    pub const RAIL_TRACK: Color32 = Color32::from_rgb(60, 69, 78);
    /// Demuxer read-ahead buffer range.
    pub const BUFFER_RANGE: Color32 = Color32::from_rgb(90, 160, 240);
    /// User bookmark pin.
    pub const BOOKMARK: Color32 = Color32::from_rgb(245, 158, 11);
    /// Bookmark pin edge.
    pub const BOOKMARK_EDGE: Color32 = Color32::from_rgb(180, 83, 9);
    /// Informational accent (sky).
    pub const INFO_BLUE: Color32 = Color32::from_rgb(125, 211, 252);
    /// Warning accent (orange).
    pub const WARN_ORANGE: Color32 = Color32::from_rgb(251, 146, 60);
    /// Destructive accent (red).
    pub const DANGER_RED: Color32 = Color32::from_rgb(255, 100, 100);
    /// Rating/star accent (gold).
    pub const GOLD: Color32 = Color32::from_rgb(255, 200, 50);
    /// Amber badge fill.
    pub const BADGE_AMBER: Color32 = Color32::from_rgb(180, 120, 20);
    /// Blue badge fill.
    pub const BADGE_BLUE: Color32 = Color32::from_rgb(30, 110, 190);
    /// Success / available accent (green).
    pub const OK_GREEN: Color32 = Color32::from_rgb(140, 230, 120);
    /// Violet accent (custom themes).
    pub const VIOLET: Color32 = Color32::from_rgb(192, 132, 252);
    /// Pink accent (custom themes).
    pub const PINK: Color32 = Color32::from_rgb(244, 114, 182);
    /// Dark destructive surface fill.
    pub const DANGER_BG: Color32 = Color32::from_rgb(60, 22, 22);
    /// Dark amber surface fill.
    pub const DARK_AMBER_BG: Color32 = Color32::from_rgb(35, 20, 10);
    /// Dark red surface fill.
    pub const DARK_RED_BG: Color32 = Color32::from_rgb(35, 15, 15);
    /// Legibility scrim base painted over video; always combined with an
    /// explicit alpha via `with_alpha`. Not a surface colour.
    pub const SCRIM: Color32 = Color32::BLACK;

    /// Maps the user-selectable accent to its palette token, so views carry no
    /// literal accent colours. One accent is the rule; the alternatives exist
    /// only because the settings screen exposes them.
    pub fn accent_color(accent: muvrix_player::AccentColor) -> Color32 {
        use muvrix_player::AccentColor;
        match accent {
            AccentColor::Lime => Self::ELECTRIC_LIME,
            AccentColor::Blue => Self::ACCENT_BLUE,
            AccentColor::Purple => Color32::from_rgb(168, 85, 247),
            AccentColor::Teal => Color32::from_rgb(20, 184, 166),
            AccentColor::Green => Color32::from_rgb(74, 222, 128),
            AccentColor::Orange => Color32::from_rgb(249, 115, 22),
            AccentColor::Red => Color32::from_rgb(239, 68, 68),
        }
    }

    /// A token colour at an explicit alpha (RGB stays from the token).
    pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    }

    // Compatibility aliases
    pub const ELEVATED_SURFACE: Color32 = Self::SLATE_SURFACE;
    pub const CARD_SURFACE: Color32 = Self::ELEVATED_CARD;
    pub const SLATE_BORDER: Color32 = Self::BORDER_SLATE;
    pub const SLATE_DIVIDER: Color32 = Self::BORDER_SUBTLE;
    pub const IVORY_TEXT: Color32 = Self::PRIMARY_TEXT;
    pub const MUTED_TEXT: Color32 = Self::SECONDARY_TEXT;
}

static DECODED_LOGO: OnceLock<(Vec<u8>, u32, u32)> = OnceLock::new();

/// Decodes the embedded 1024x1024 logo PNG into raw RGBA bytes once.
pub fn logo_rgba() -> &'static (Vec<u8>, u32, u32) {
    DECODED_LOGO.get_or_init(|| {
        let img = image::load_from_memory(LOGO_PNG_BYTES)
            .expect("embedded muvrix-logo.png must be a valid PNG")
            .to_rgba8();
        let (width, height) = img.dimensions();
        (img.into_raw(), width, height)
    })
}

/// Creates a `winit::window::Icon` from the embedded brand mark.
pub fn winit_window_icon() -> Option<winit::window::Icon> {
    let (rgba, width, height) = logo_rgba();
    winit::window::Icon::from_rgba(rgba.clone(), *width, *height).ok()
}

/// Creates an `egui::IconData` descriptor for eframe window options.
pub fn egui_icon_data() -> Option<egui::IconData> {
    let (rgba, width, height) = logo_rgba();
    Some(egui::IconData {
        rgba: rgba.clone(),
        width: *width,
        height: *height,
    })
}

/// Paints the official circular Muvrix mark at the requested square dimension.
pub fn render_logo(ui: &mut egui::Ui, texture: &TextureHandle, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_logo_decodes_cleanly_with_exact_brand_dimensions() {
        let (rgba, width, height) = logo_rgba();
        assert_eq!(*width, 1024);
        assert_eq!(*height, 1024);
        assert_eq!(rgba.len(), (1024 * 1024 * 4) as usize);

        // Alpha transparency check on corner (0,0)
        assert_eq!(
            rgba[3], 0,
            "corner pixel must be transparent outside circle"
        );
    }

    #[test]
    fn exact_palette_hex_matches_svg_tokens() {
        // Obsidian background: #080D12 -> (8, 13, 18)
        assert_eq!(BrandPalette::OBSIDIAN.r(), 8);
        assert_eq!(BrandPalette::OBSIDIAN.g(), 13);
        assert_eq!(BrandPalette::OBSIDIAN.b(), 18);

        // Secondary background: #111A22 -> (17, 26, 34)
        assert_eq!(BrandPalette::SECONDARY_BG.r(), 17);
        assert_eq!(BrandPalette::SECONDARY_BG.g(), 26);
        assert_eq!(BrandPalette::SECONDARY_BG.b(), 34);

        // Slate surfaces: #18212B -> (24, 33, 43)
        assert_eq!(BrandPalette::SLATE_SURFACE.r(), 24);
        assert_eq!(BrandPalette::SLATE_SURFACE.g(), 33);
        assert_eq!(BrandPalette::SLATE_SURFACE.b(), 43);

        // Elevated cards: #202B36 -> (32, 43, 54)
        assert_eq!(BrandPalette::ELEVATED_CARD.r(), 32);
        assert_eq!(BrandPalette::ELEVATED_CARD.g(), 43);
        assert_eq!(BrandPalette::ELEVATED_CARD.b(), 54);

        // Subtle border: #293540 -> (41, 53, 64)
        assert_eq!(BrandPalette::BORDER_SUBTLE.r(), 41);
        assert_eq!(BrandPalette::BORDER_SUBTLE.g(), 53);
        assert_eq!(BrandPalette::BORDER_SUBTLE.b(), 64);

        // Slate border: #34434D -> (52, 67, 77)
        assert_eq!(BrandPalette::BORDER_SLATE.r(), 52);
        assert_eq!(BrandPalette::BORDER_SLATE.g(), 67);
        assert_eq!(BrandPalette::BORDER_SLATE.b(), 77);

        // Primary text: #F4F5F0 -> (244, 245, 240)
        assert_eq!(BrandPalette::PRIMARY_TEXT.r(), 244);
        assert_eq!(BrandPalette::PRIMARY_TEXT.g(), 245);
        assert_eq!(BrandPalette::PRIMARY_TEXT.b(), 240);

        // Secondary text: #A5AFB9 -> (165, 175, 185)
        assert_eq!(BrandPalette::SECONDARY_TEXT.r(), 165);
        assert_eq!(BrandPalette::SECONDARY_TEXT.g(), 175);
        assert_eq!(BrandPalette::SECONDARY_TEXT.b(), 185);

        // Electric Lime: #C5F36A -> (197, 243, 106)
        assert_eq!(BrandPalette::ELECTRIC_LIME.r(), 197);
        assert_eq!(BrandPalette::ELECTRIC_LIME.g(), 243);
        assert_eq!(BrandPalette::ELECTRIC_LIME.b(), 106);
    }
}
