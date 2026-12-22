//! Zero-copy `.euf` (Easy UI Font) binary 4-bit anti-aliased font parser.
//!
//! Binary format layout (little-endian throughout, zero heap allocation, zero `unsafe`, zero panics):
//! - Header (12 bytes):
//!   - `[0..4]`: magic `b"EUF1"`
//!   - `[4..6]`: `line_height: u16`
//!   - `[6..10]`: `glyph_count: u32`
//!   - `[10..12]`: `reserved: u16` (currently 0)
//! - Index Table (`glyph_count * 18` bytes, sorted ascending by `codepoint` for `O(log N)` binary search):
//!   - `[0..4]`: `codepoint: u32`
//!   - `[4..6]`: `width: u16`
//!   - `[6..8]`: `height: u16`
//!   - `[8..10]`: `advance_x: u16`
//!   - `[10..12]`: `offset_x: i16`
//!   - `[12..14]`: `offset_y: i16`
//!   - `[14..18]`: `data_offset: u32` (byte offset relative to the start of the data pool)
//! - Data Pool: packed 4-bit pixel data per glyph (`(width * height).div_ceil(2)` bytes).

use crate::render::font::{FontProvider, GrayscaleGlyph};
use crate::style::FontId;

/// `.euf` file header magic bytes.
pub const EUF_MAGIC: &[u8; 4] = b"EUF1";
/// Header size in bytes.
pub const EUF_HEADER_SIZE: usize = 12;
/// Index entry size in bytes.
pub const EUF_ENTRY_SIZE: usize = 18;

#[derive(Clone, Copy, Debug)]
struct EufEntry {
    width: u16,
    height: u16,
    advance_x: u16,
    offset_x: i16,
    offset_y: i16,
    data_offset: u32,
}

const ASCII_START: u32 = 0x20;
const ASCII_END: u32 = 0x7E;
const ASCII_COUNT: usize = (ASCII_END - ASCII_START + 1) as usize; // 95 printable ASCII chars

/// Zero-copy `.euf` single-size font view (borrows `&'a [u8]` directly from Flash).
///
/// Pre-indexes printable ASCII (`0x20..=0x7E`) in an O(1) 190-byte lookup table at `parse()` time,
/// while non-ASCII codepoints (e.g. CJK) use O(log N) binary search.
#[derive(Clone, Copy, Debug)]
pub struct EufFont<'a> {
    bytes: &'a [u8],
    line_height: u16,
    glyph_count: usize,
    data_pool_start: usize,
    ascii_idx: [u16; ASCII_COUNT],
    ascii_end_idx: usize,
}

use crate::error::AssetError;

impl<'a> EufFont<'a> {
    /// Parses and validates a `.euf` byte slice; returns an [`AssetError`] on invalid format (never panics).
    pub fn parse(bytes: &'a [u8]) -> Result<Self, AssetError> {
        let header = bytes.get(..EUF_HEADER_SIZE).ok_or(AssetError::TruncatedData)?;
        if header.get(..4).ok_or(AssetError::TruncatedData)? != EUF_MAGIC {
            return Err(AssetError::InvalidHeader);
        }
        let line_height = read_u16_le(header, 4).ok_or(AssetError::TruncatedData)?;
        let glyph_count = read_u32_le(header, 6).ok_or(AssetError::TruncatedData)? as usize;
        let index_bytes = glyph_count
            .checked_mul(EUF_ENTRY_SIZE)
            .ok_or(AssetError::InvalidHeader)?;
        let data_pool_start = EUF_HEADER_SIZE
            .checked_add(index_bytes)
            .ok_or(AssetError::InvalidHeader)?;
        if data_pool_start > bytes.len() {
            return Err(AssetError::TruncatedData);
        }

        // Build O(1) direct index for printable ASCII (entries are sorted ascending by codepoint)
        let mut ascii_idx = [u16::MAX; ASCII_COUNT];
        let mut ascii_end_idx = 0usize;
        let scan_limit = glyph_count.min(u16::MAX as usize);
        for idx in 0..scan_limit {
            let start = EUF_HEADER_SIZE.saturating_add(idx.saturating_mul(EUF_ENTRY_SIZE));
            let Some(cp) = read_u32_le(bytes, start) else {
                break;
            };
            if cp > ASCII_END {
                break;
            }
            if cp >= ASCII_START {
                let slot = (cp - ASCII_START) as usize;
                if let Some(cell) = ascii_idx.get_mut(slot) {
                    *cell = idx as u16;
                }
            }
            ascii_end_idx = idx.saturating_add(1);
        }

        Ok(Self {
            bytes,
            line_height,
            glyph_count,
            data_pool_start,
            ascii_idx,
            ascii_end_idx,
        })
    }

    /// Returns the font line height in pixels.
    #[must_use]
    pub const fn line_height(&self) -> u16 {
        self.line_height
    }

    /// Returns the number of glyphs in the font.
    #[must_use]
    pub const fn glyph_count(&self) -> usize {
        self.glyph_count
    }

    fn read_entry(&self, idx: usize) -> Option<EufEntry> {
        if idx >= self.glyph_count {
            return None;
        }
        let start = EUF_HEADER_SIZE.checked_add(idx.checked_mul(EUF_ENTRY_SIZE)?)?;
        let slice = self.bytes.get(start..start.checked_add(EUF_ENTRY_SIZE)?)?;
        Some(EufEntry {
            width: read_u16_le(slice, 4)?,
            height: read_u16_le(slice, 6)?,
            advance_x: read_u16_le(slice, 8)?,
            offset_x: read_i16_le(slice, 10)?,
            offset_y: read_i16_le(slice, 12)?,
            data_offset: read_u32_le(slice, 14)?,
        })
    }

    #[inline]
    fn read_codepoint(&self, idx: usize) -> Option<u32> {
        let start = EUF_HEADER_SIZE.checked_add(idx.checked_mul(EUF_ENTRY_SIZE)?)?;
        read_u32_le(self.bytes, start)
    }

    #[inline]
    fn find_entry_index(&self, ch: char) -> Option<usize> {
        let target = ch as u32;
        if (ASCII_START..=ASCII_END).contains(&target) {
            let slot = (target - ASCII_START) as usize;
            let idx = *self.ascii_idx.get(slot)?;
            if idx != u16::MAX {
                return Some(usize::from(idx));
            }
            // Fall through only if table had >65535 glyphs before ASCII (virtually impossible)
            if self.glyph_count <= u16::MAX as usize {
                return None;
            }
        }
        let mut lo = if target > ASCII_END {
            self.ascii_end_idx
        } else {
            0usize
        };
        let mut hi = self.glyph_count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let cp = self.read_codepoint(mid)?;
            if cp == target {
                return Some(mid);
            } else if cp < target {
                lo = mid.saturating_add(1);
            } else {
                hi = mid;
            }
        }
        None
    }

    fn find_entry(&self, ch: char) -> Option<EufEntry> {
        let idx = self.find_entry_index(ch)?;
        self.read_entry(idx)
    }

    /// Looks up the zero-copy 4-bit anti-aliased glyph for the given character.
    #[must_use]
    pub fn glyph(&self, ch: char) -> Option<GrayscaleGlyph<'a>> {
        let entry = self.find_entry(ch)?;
        let pixel_count = usize::from(entry.width).checked_mul(usize::from(entry.height))?;
        let byte_len = pixel_count.div_ceil(2);
        let data_start = self
            .data_pool_start
            .checked_add(entry.data_offset as usize)?;
        let data_end = data_start.checked_add(byte_len)?;
        let data = self.bytes.get(data_start..data_end)?;
        Some(GrayscaleGlyph {
            width: entry.width,
            height: entry.height,
            advance_x: entry.advance_x,
            offset_x: entry.offset_x,
            offset_y: entry.offset_y,
            data,
        })
    }
}

impl FontProvider for EufFont<'_> {
    fn line_height(&self, _font: FontId) -> u16 {
        self.line_height
    }

    fn advance_x(&self, _font: FontId, ch: char) -> Option<u16> {
        let idx = self.find_entry_index(ch)?;
        let start = EUF_HEADER_SIZE.checked_add(idx.checked_mul(EUF_ENTRY_SIZE)?)?;
        read_u16_le(self.bytes, start.checked_add(8)?)
    }

    fn with_glyph(
        &self,
        _font: FontId,
        ch: char,
        f: &mut dyn FnMut(GrayscaleGlyph<'_>),
    ) -> bool {
        if let Some(g) = self.glyph(ch) {
            f(g);
            true
        } else {
            false
        }
    }
}

/// Multi-size `.euf` font family (maps `FontId::SMALL` and `FontId::MEDIUM` to different font sizes).
#[derive(Clone, Copy, Debug)]
pub struct EufFontFamily<'a> {
    /// Small body font (`FontId::SMALL`).
    pub small: EufFont<'a>,
    /// Medium heading font (`FontId::MEDIUM` and above).
    pub medium: EufFont<'a>,
}

impl<'a> EufFontFamily<'a> {
    /// Constructs a dual-size `.euf` font family.
    #[must_use]
    pub const fn new(small: EufFont<'a>, medium: EufFont<'a>) -> Self {
        Self { small, medium }
    }

    const fn select(&self, font: FontId) -> &EufFont<'a> {
        match font.0 {
            0 => &self.small,
            _ => &self.medium,
        }
    }
}

impl FontProvider for EufFontFamily<'_> {
    fn line_height(&self, font: FontId) -> u16 {
        self.select(font).line_height()
    }

    fn advance_x(&self, font: FontId, ch: char) -> Option<u16> {
        self.select(font).advance_x(font, ch)
    }

    fn with_glyph(
        &self,
        font: FontId,
        ch: char,
        f: &mut dyn FnMut(GrayscaleGlyph<'_>),
    ) -> bool {
        self.select(font).with_glyph(font, ch, f)
    }
}

#[inline]
fn read_u16_le(slice: &[u8], offset: usize) -> Option<u16> {
    let b0 = *slice.get(offset)?;
    let b1 = *slice.get(offset.checked_add(1)?)?;
    Some(u16::from_le_bytes([b0, b1]))
}

#[inline]
fn read_i16_le(slice: &[u8], offset: usize) -> Option<i16> {
    let b0 = *slice.get(offset)?;
    let b1 = *slice.get(offset.checked_add(1)?)?;
    Some(i16::from_le_bytes([b0, b1]))
}

#[inline]
fn read_u32_le(slice: &[u8], offset: usize) -> Option<u32> {
    let b0 = *slice.get(offset)?;
    let b1 = *slice.get(offset.checked_add(1)?)?;
    let b2 = *slice.get(offset.checked_add(2)?)?;
    let b3 = *slice.get(offset.checked_add(3)?)?;
    Some(u32::from_le_bytes([b0, b1, b2, b3]))
}
