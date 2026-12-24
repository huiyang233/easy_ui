//! Zero-copy `.euf` (Easy UI Font) binary 4-bit anti-aliased font parser (`EUF1` and compact `EUF2`).
//!
//! Binary format layouts (little-endian throughout, zero heap allocation, zero `unsafe`, zero panics):
//! - Header (12 bytes):
//!   - `[0..4]`: magic `b"EUF1"` or `b"EUF2"`
//!   - `[4..6]`: `line_height: u16`
//!   - `[6..10]`: `glyph_count: u32`
//!   - `[10..12]`: `reserved: u16` (currently 0)
//! - `EUF1` Index Table (`glyph_count * 18` bytes, sorted ascending by `codepoint`):
//!   - `[0..4]`: `codepoint: u32`
//!   - `[4..6]`: `width: u16`, `[6..8]`: `height: u16`, `[8..10]`: `advance_x: u16`
//!   - `[10..12]`: `offset_x: i16`, `[12..14]`: `offset_y: i16`
//!   - `[14..18]`: `data_offset: u32`
//! - `EUF2` Compact Index Table (`glyph_count * 12` bytes, 33% smaller index table):
//!   - `[0..4]`: `codepoint: u32`
//!   - `[4]`: `width: u8`, `[5]`: `height: u8`, `[6]`: `advance_x: u8`
//!   - `[7]`: `offset_x: i8`, `[8]`: `offset_y: i8`
//!   - `[9..12]`: `data_offset: u24` (3 bytes LE, up to 16 MB data pool)
//! - Data Pool: packed 4-bit pixel data per glyph (`(width * height).div_ceil(2)` bytes).

use crate::error::AssetError;
use crate::render::font::{FontProvider, GrayscaleGlyph};
use crate::style::FontId;

/// `.euf` v1 file header magic bytes.
pub const EUF_MAGIC: &[u8; 4] = b"EUF1";
/// `.euf` v2 compact file header magic bytes (12-byte index entries).
pub const EUF2_MAGIC: &[u8; 4] = b"EUF2";
/// Header size in bytes (shared by `EUF1` and `EUF2`).
pub const EUF_HEADER_SIZE: usize = 12;
/// `EUF1` index entry size in bytes.
pub const EUF_ENTRY_SIZE: usize = 18;
/// `EUF2` compact index entry size in bytes (33% smaller than `EUF1`).
pub const EUF2_ENTRY_SIZE: usize = 12;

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
/// Supports both `EUF1` and compact `EUF2` formats. Detects contiguous printable ASCII
/// (`0x20..=0x7E`) in Flash at `parse()` time for O(1) lookup with **zero RAM lookup table**
/// (only 2 bytes for the base index), falling back to O(log N) binary search for sparse fonts
/// and non-ASCII (e.g. CJK) codepoints.
#[derive(Clone, Copy, Debug)]
pub struct EufFont<'a> {
    bytes: &'a [u8],
    data_pool_start: u32,
    glyph_count: u32,
    line_height: u16,
    /// Index of `' '` (`0x20`) if all 95 printable ASCII codepoints `0x20..=0x7E` are contiguous,
    /// otherwise `u16::MAX`.
    ascii_contiguous_base: u16,
    /// First index strictly greater than `0x7E` (clamped to `u16::MAX`), used to narrow binary search.
    ascii_end_idx: u16,
    is_v2: bool,
}

impl<'a> EufFont<'a> {
    /// Parses and validates a `.euf` (`EUF1` or `EUF2`) byte slice; returns an [`AssetError`] on invalid format (never panics).
    pub fn parse(bytes: &'a [u8]) -> Result<Self, AssetError> {
        let header = bytes
            .get(..EUF_HEADER_SIZE)
            .ok_or(AssetError::TruncatedData)?;
        let magic = header.get(..4).ok_or(AssetError::TruncatedData)?;
        let (is_v2, entry_size) = if magic == EUF_MAGIC {
            (false, EUF_ENTRY_SIZE)
        } else if magic == EUF2_MAGIC {
            (true, EUF2_ENTRY_SIZE)
        } else {
            return Err(AssetError::InvalidHeader);
        };
        let line_height = read_u16_le(header, 4).ok_or(AssetError::TruncatedData)?;
        let glyph_count_u32 = read_u32_le(header, 6).ok_or(AssetError::TruncatedData)?;
        let glyph_count = glyph_count_u32 as usize;
        let index_bytes = glyph_count
            .checked_mul(entry_size)
            .ok_or(AssetError::InvalidHeader)?;
        let data_pool_start = EUF_HEADER_SIZE
            .checked_add(index_bytes)
            .ok_or(AssetError::InvalidHeader)?;
        if data_pool_start > bytes.len() || data_pool_start > u32::MAX as usize {
            return Err(AssetError::TruncatedData);
        }

        // Detect O(1) contiguous printable ASCII range (0x20..=0x7E) directly in Flash with 0 RAM table.
        // Because index entries are sorted ascending by codepoint, if entry[base] == 0x20 and
        // entry[base + 94] == 0x7E (with strictly increasing codepoints), all 95 ASCII chars are
        // contiguous at `base + (cp - 0x20)`.
        let mut ascii_contiguous_base = u16::MAX;
        let mut ascii_end_idx = 0usize;
        let scan_limit = glyph_count.min(u16::MAX as usize);
        let mut first_ascii_idx: Option<usize> = None;
        let mut seen_ascii = 0usize;
        let mut prev_cp: Option<u32> = None;

        for idx in 0..scan_limit {
            let start = EUF_HEADER_SIZE.saturating_add(idx.saturating_mul(entry_size));
            let Some(cp) = read_u32_le(bytes, start) else {
                break;
            };
            if cp > ASCII_END {
                break;
            }
            if cp >= ASCII_START {
                if first_ascii_idx.is_none() && cp == ASCII_START {
                    first_ascii_idx = Some(idx);
                }
                if prev_cp.is_none_or(|p| cp > p) {
                    seen_ascii = seen_ascii.saturating_add(1);
                }
                prev_cp = Some(cp);
            }
            ascii_end_idx = idx.saturating_add(1);
        }

        if let Some(base) = first_ascii_idx
            && seen_ascii == ASCII_COUNT
            && base.saturating_add(ASCII_COUNT) == ascii_end_idx
            && base < u16::MAX as usize
        {
            ascii_contiguous_base = base as u16;
        }

        Ok(Self {
            bytes,
            data_pool_start: data_pool_start as u32,
            glyph_count: glyph_count_u32,
            line_height,
            ascii_contiguous_base,
            ascii_end_idx: ascii_end_idx.min(u16::MAX as usize) as u16,
            is_v2,
        })
    }

    #[inline]
    const fn entry_size(&self) -> usize {
        if self.is_v2 {
            EUF2_ENTRY_SIZE
        } else {
            EUF_ENTRY_SIZE
        }
    }

    /// Returns `true` if this font uses the compact `EUF2` (12-byte index entry) format.
    #[must_use]
    pub const fn is_v2(&self) -> bool {
        self.is_v2
    }

    /// Returns the font line height in pixels.
    #[must_use]
    pub const fn line_height(&self) -> u16 {
        self.line_height
    }

    /// Returns the number of glyphs in the font.
    #[must_use]
    pub const fn glyph_count(&self) -> usize {
        self.glyph_count as usize
    }

    fn read_entry(&self, idx: usize) -> Option<EufEntry> {
        if idx >= self.glyph_count as usize {
            return None;
        }
        let esz = self.entry_size();
        let start = EUF_HEADER_SIZE.checked_add(idx.checked_mul(esz)?)?;
        let slice = self.bytes.get(start..start.checked_add(esz)?)?;
        if self.is_v2 {
            let b9 = u32::from(*slice.get(9)?);
            let b10 = u32::from(*slice.get(10)?);
            let b11 = u32::from(*slice.get(11)?);
            Some(EufEntry {
                width: u16::from(*slice.get(4)?),
                height: u16::from(*slice.get(5)?),
                advance_x: u16::from(*slice.get(6)?),
                offset_x: i16::from(*slice.get(7)? as i8),
                offset_y: i16::from(*slice.get(8)? as i8),
                data_offset: b9 | (b10 << 8) | (b11 << 16),
            })
        } else {
            Some(EufEntry {
                width: read_u16_le(slice, 4)?,
                height: read_u16_le(slice, 6)?,
                advance_x: read_u16_le(slice, 8)?,
                offset_x: read_i16_le(slice, 10)?,
                offset_y: read_i16_le(slice, 12)?,
                data_offset: read_u32_le(slice, 14)?,
            })
        }
    }

    #[inline]
    fn read_codepoint(&self, idx: usize) -> Option<u32> {
        let start = EUF_HEADER_SIZE.checked_add(idx.checked_mul(self.entry_size())?)?;
        read_u32_le(self.bytes, start)
    }

    #[inline]
    fn find_entry_index(&self, ch: char) -> Option<usize> {
        let target = ch as u32;
        if (ASCII_START..=ASCII_END).contains(&target) && self.ascii_contiguous_base != u16::MAX {
            let idx = usize::from(self.ascii_contiguous_base)
                .saturating_add((target - ASCII_START) as usize);
            return Some(idx);
        }
        let (mut lo, mut hi) = if target > ASCII_END {
            (usize::from(self.ascii_end_idx), self.glyph_count as usize)
        } else if self.ascii_end_idx < u16::MAX {
            (0usize, usize::from(self.ascii_end_idx))
        } else {
            (0usize, self.glyph_count as usize)
        };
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
        let data_start = (self.data_pool_start as usize).checked_add(entry.data_offset as usize)?;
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
        let start = EUF_HEADER_SIZE.checked_add(idx.checked_mul(self.entry_size())?)?;
        if self.is_v2 {
            self.bytes.get(start.checked_add(6)?).copied().map(u16::from)
        } else {
            read_u16_le(self.bytes, start.checked_add(8)?)
        }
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

/// Arbitrary multi-size `.euf` font table mapping `FontId(0..N)` (`SMALL`, `MEDIUM`, `LARGE`, `XLARGE`, ...)
/// with clamping to the largest slot when `font.0 >= N`.
#[derive(Clone, Copy, Debug)]
pub struct EufFontTable<'a, const N: usize> {
    fonts: [EufFont<'a>; N],
}

impl<'a, const N: usize> EufFontTable<'a, N> {
    /// Constructs a font table of `N` sizes indexed by [`FontId`].
    #[must_use]
    pub const fn new(fonts: [EufFont<'a>; N]) -> Self {
        Self { fonts }
    }

    #[inline]
    fn select(&self, font: FontId) -> Option<&EufFont<'a>> {
        if N == 0 {
            return None;
        }
        let idx = usize::from(font.0).min(N.saturating_sub(1));
        self.fonts.get(idx)
    }
}

impl<const N: usize> FontProvider for EufFontTable<'_, N> {
    fn line_height(&self, font: FontId) -> u16 {
        self.select(font).map_or(8, EufFont::line_height)
    }

    fn advance_x(&self, font: FontId, ch: char) -> Option<u16> {
        self.select(font)?.advance_x(font, ch)
    }

    fn with_glyph(
        &self,
        font: FontId,
        ch: char,
        f: &mut dyn FnMut(GrayscaleGlyph<'_>),
    ) -> bool {
        self.select(font)
            .is_some_and(|euf| euf.with_glyph(font, ch, f))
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
