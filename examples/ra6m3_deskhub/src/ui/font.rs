//! Embedded 4-bit anti-aliased `EUF2` CJK + ASCII font provider for `ra6m3_deskhub`.
//!
//! Baked offline from `locales.toml` via `easy_ui_fontgen --toml locales.toml --locale all --v2`.

use easy_ui_core::prelude::*;

static UI_FONT_BYTES: &[u8] = include_bytes!("../../assets/ui_14.euf");

/// Zero-copy `EUF2` font provider with `BuiltinFont` fallback.
pub enum DeskHubFont {
    Euf(EufFont<'static>),
    Fallback(BuiltinFont),
}

impl DeskHubFont {
    pub fn load() -> Self {
        match EufFont::parse(UI_FONT_BYTES) {
            Ok(f) => Self::Euf(f),
            Err(_) => Self::Fallback(BuiltinFont),
        }
    }
}

impl FontProvider for DeskHubFont {
    fn line_height(&self, font: FontId) -> u16 {
        match self {
            Self::Euf(f) => f.line_height(),
            Self::Fallback(f) => f.line_height(font),
        }
    }

    fn advance_x(&self, font: FontId, ch: char) -> Option<u16> {
        match self {
            Self::Euf(f) => f.advance_x(font, ch),
            Self::Fallback(f) => f.advance_x(font, ch),
        }
    }

    fn with_glyph(
        &self,
        font: FontId,
        ch: char,
        f: &mut dyn FnMut(GrayscaleGlyph<'_>),
    ) -> bool {
        match self {
            Self::Euf(euf) => euf.with_glyph(font, ch, f),
            Self::Fallback(b) => b.with_glyph(font, ch, f),
        }
    }
}
