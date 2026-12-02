//! Embedded UI fonts.
//!
//! The project ships with a modern, screen-optimised typeface pair instead of
//! egui's bundled defaults:
//!
//! - **Inter** (proportional) — body, labels, headings; SIL OFL 1.1.
//! - **JetBrains Mono** (monospace) — code, timestamps, keycaps; SIL OFL 1.1.
//!
//! Both are embedded as `&'static [u8]`, so the binary is fully self-contained
//! and rendering never depends on host-installed fonts. egui's bundled fonts
//! stay appended as fallbacks for glyphs Inter / JetBrains Mono lack. Per
//! `DESIGN.md`, the body face carries labels; monospace is reserved for code,
//! timestamps and keycaps.
//!
//! Licenses: `assets/fonts/Inter-LICENSE.txt`, `assets/fonts/JetBrainsMono-LICENSE.txt`.

use std::sync::Arc;

use eframe::egui::{self, FontFamily};

/// Family name for an explicitly bold Inter instance.
pub const FONT_FAMILY_BOLD: &str = "Inter-Bold";

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");
const JETBRAINS_MONO_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");
const JETBRAINS_MONO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf");

/// Registers the embedded fonts on `ctx`.
///
/// Proportional order: Inter, then egui's bundled fallbacks.
/// Monospace order: JetBrains Mono, then egui's bundled monospace fallbacks.
/// A named [`FONT_FAMILY_BOLD`] family exposes bold Inter for headings.
///
/// Idempotent; safe to call once during app construction. `set_fonts` replaces
/// the whole `FontDefinitions`, so this must run before any text is laid out.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let regular = "Inter".to_string();
    let bold = "Inter-Bold".to_string();
    let mono = "JetBrains Mono".to_string();
    let mono_bold = "JetBrains Mono Bold".to_string();

    fonts.font_data.insert(
        regular.clone(),
        Arc::new(egui::FontData::from_static(INTER_REGULAR)),
    );
    fonts.font_data.insert(
        bold.clone(),
        Arc::new(egui::FontData::from_static(INTER_BOLD)),
    );
    fonts.font_data.insert(
        mono.clone(),
        Arc::new(egui::FontData::from_static(JETBRAINS_MONO_REGULAR)),
    );
    fonts.font_data.insert(
        mono_bold.clone(),
        Arc::new(egui::FontData::from_static(JETBRAINS_MONO_BOLD)),
    );

    // Prepend our faces; keep egui's bundled fonts as glyph fallbacks.
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, regular.clone());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, mono.clone());

    // Explicit bold families (egui's `.strong()` only recolours text, it does
    // not switch weight, so headings/key labels can opt into real bold).
    let mut bold_family = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    bold_family.insert(0, bold.clone());
    fonts
        .families
        .insert(FontFamily::Name(FONT_FAMILY_BOLD.into()), bold_family);

    let mut mono_bold_family = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    mono_bold_family.insert(0, mono_bold);
    fonts.families.insert(
        FontFamily::Name("JetBrains Mono Bold".into()),
        mono_bold_family,
    );

    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_fonts_are_present() {
        assert!(super::INTER_REGULAR.len() > 1000);
        assert!(super::INTER_BOLD.len() > 1000);
        assert!(super::JETBRAINS_MONO_REGULAR.len() > 1000);
        assert!(super::JETBRAINS_MONO_BOLD.len() > 1000);
        // TTF magic number 0x00010000.
        assert_eq!(&super::INTER_REGULAR[0..4], &[0x00, 0x01, 0x00, 0x00]);
        assert_eq!(
            &super::JETBRAINS_MONO_REGULAR[0..4],
            &[0x00, 0x01, 0x00, 0x00]
        );
    }
}
