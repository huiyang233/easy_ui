//! Real-time anti-aliased font provider based on `fontdue` (with fixed-capacity glyph cache, supporting `no_std + alloc`).

use alloc::vec::Vec;
use core::cell::RefCell;

use easy_ui_core::render::{FontProvider, GrayscaleGlyph};
use easy_ui_core::style::FontId;
use fontdue::{Font, FontSettings};

/// TTF loading error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TtfError {
    /// Failed to parse font binary data.
    InvalidFontData,
}

#[derive(Clone, Debug)]
struct CachedGlyph {
    key: (u16, char),
    width: u16,
    height: u16,
    advance_x: u16,
    offset_x: i16,
    offset_y: i16,
    data: Vec<u8>,
}

/// Real-time TTF/OTF/TTC font provider (built-in bounded glyph cache, zero `unsafe`, zero panic).
///
/// Suitable for desktop simulators, ESP32-S3 (with PSRAM), or embedded Linux platforms with ample memory.
pub struct TtfFont {
    font: Font,
    small_px: f32,
    medium_px: f32,
    small_line_h: u16,
    medium_line_h: u16,
    small_ascent: i32,
    medium_ascent: i32,
    max_cache: usize,
    cache: RefCell<Vec<CachedGlyph>>,
}

impl TtfFont {
    /// Creates a font provider from an in-memory `.ttf` / `.otf` / `.ttc` byte slice.
    pub fn from_bytes(bytes: &[u8], small_px: f32, medium_px: f32) -> Result<Self, TtfError> {
        Self::from_bytes_with_index(bytes, 0, small_px, medium_px, 256)
    }

    /// Creates a font provider with a specified collection index (`.ttc`) and glyph cache capacity.
    pub fn from_bytes_with_index(
        bytes: &[u8],
        collection_index: u32,
        small_px: f32,
        medium_px: f32,
        max_cache: usize,
    ) -> Result<Self, TtfError> {
        let settings = FontSettings {
            collection_index,
            scale: medium_px.max(small_px),
            ..FontSettings::default()
        };
        let font = Font::from_bytes(bytes, settings).map_err(|_| TtfError::InvalidFontData)?;
        let (small_line_h, small_ascent) = compute_line_metrics(&font, small_px);
        let (medium_line_h, medium_ascent) = compute_line_metrics(&font, medium_px);

        Ok(Self {
            font,
            small_px,
            medium_px,
            small_line_h,
            medium_line_h,
            small_ascent,
            medium_ascent,
            max_cache: max_cache.max(32),
            cache: RefCell::new(Vec::new()),
        })
    }

    fn size_params(&self, font_id: FontId) -> (f32, i32) {
        match font_id.0 {
            0 => (self.small_px, self.small_ascent),
            _ => (self.medium_px, self.medium_ascent),
        }
    }

    fn rasterize_packed(&self, font_id: FontId, ch: char) -> Option<CachedGlyph> {
        // If the font lacks this character (glyph index == 0 and non-whitespace), return None for core fallback
        if self.font.lookup_glyph_index(ch) == 0 && !ch.is_whitespace() {
            return None;
        }
        let (px, ascent) = self.size_params(font_id);
        let (metrics, bitmap) = self.font.rasterize(ch, px);

        let width = metrics.width.min(usize::from(u16::MAX)) as u16;
        let height = metrics.height.min(usize::from(u16::MAX)) as u16;
        let advance_x = (metrics.advance_width + 0.5).max(0.0) as u16;
        let offset_x = metrics.xmin.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let glyph_top_from_baseline = metrics.ymin.saturating_add(i32::from(height));
        let offset_y = ascent
            .saturating_sub(glyph_top_from_baseline)
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;

        let packed = pack_4bit_alpha(&bitmap);
        Some(CachedGlyph {
            key: (font_id.0, ch),
            width,
            height,
            advance_x,
            offset_x,
            offset_y,
            data: packed,
        })
    }
}

impl FontProvider for TtfFont {
    fn line_height(&self, font: FontId) -> u16 {
        match font.0 {
            0 => self.small_line_h,
            _ => self.medium_line_h,
        }
    }

    fn advance_x(&self, font: FontId, ch: char) -> Option<u16> {
        if self.font.lookup_glyph_index(ch) == 0 && !ch.is_whitespace() {
            return None;
        }
        let (px, _) = self.size_params(font);
        let m = self.font.metrics(ch, px);
        Some((m.advance_width + 0.5).max(0.0) as u16)
    }

    fn with_glyph(
        &self,
        font: FontId,
        ch: char,
        f: &mut dyn FnMut(GrayscaleGlyph<'_>),
    ) -> bool {
        let key = (font.0, ch);
        let Ok(mut cache) = self.cache.try_borrow_mut() else {
            return false;
        };

        if let Some(pos) = cache.iter().position(|entry| entry.key == key) {
            if let Some(entry) = cache.get(pos) {
                f(GrayscaleGlyph {
                    width: entry.width,
                    height: entry.height,
                    advance_x: entry.advance_x,
                    offset_x: entry.offset_x,
                    offset_y: entry.offset_y,
                    data: &entry.data,
                });
                return true;
            }
            return false;
        }

        let Some(new_glyph) = self.rasterize_packed(font, ch) else {
            return false;
        };

        if cache.len() >= self.max_cache {
            let _ = cache.remove(0);
        }
        cache.push(new_glyph);
        if let Some(entry) = cache.last() {
            f(GrayscaleGlyph {
                width: entry.width,
                height: entry.height,
                advance_x: entry.advance_x,
                offset_x: entry.offset_x,
                offset_y: entry.offset_y,
                data: &entry.data,
            });
            true
        } else {
            false
        }
    }
}

fn compute_line_metrics(font: &Font, px: f32) -> (u16, i32) {
    if let Some(lm) = font.horizontal_line_metrics(px) {
        let ascent = (lm.ascent + 0.5) as i32;
        let line_h = (lm.new_line_size + 0.5).max(px) as u16;
        (line_h, ascent)
    } else {
        let h = (px + 2.0) as u16;
        (h, (px * 0.85) as i32)
    }
}

/// Packs an 8-bit grayscale bitmap into 4-bit (2 pixels per byte, high nibble first).
fn pack_4bit_alpha(bitmap: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bitmap.len().div_ceil(2));
    let mut iter = bitmap.iter().copied();
    while let Some(a0) = iter.next() {
        let hi = (a0 >> 4) & 0x0F;
        let lo = iter.next().map_or(0, |a1| (a1 >> 4) & 0x0F);
        out.push((hi << 4) | lo);
    }
    out
}
