//! Pure `#![no_std]`, zero-heap-allocation, zero-copy runtime BMP parser (supports uncompressed 24-bit BGR and 32-bit BGRA BMPs).

use easy_ui_core::color::Color;
use easy_ui_core::widget::ImageData;

/// Zero-copy BMP image view (borrows raw byte slice directly, zero heap allocation).
#[derive(Clone, Copy, Debug)]
pub struct BmpImage<'a> {
    width: u16,
    height: u16,
    bpp: u16,
    top_down: bool,
    row_stride: usize,
    pixel_data: &'a [u8],
}

impl<'a> BmpImage<'a> {
    /// Image width in pixels.
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Image height in pixels.
    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// Reads the unified [`Color`] at `(x, y)` (returns `None` if out of bounds).
    #[must_use]
    pub fn pixel(&self, x: u16, y: u16) -> Option<Color> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let src_y = if self.top_down {
            usize::from(y)
        } else {
            usize::from(self.height.saturating_sub(1).saturating_sub(y))
        };
        let bytes_per_px = usize::from(self.bpp / 8);
        let offset = src_y
            .checked_mul(self.row_stride)?
            .checked_add(usize::from(x).checked_mul(bytes_per_px)?)?;
        let b = *self.pixel_data.get(offset)?;
        let g = *self.pixel_data.get(offset.checked_add(1)?)?;
        let r = *self.pixel_data.get(offset.checked_add(2)?)?;
        let a = if self.bpp == 32 {
            *self.pixel_data.get(offset.checked_add(3)?)?
        } else {
            255
        };
        Some(Color::rgba(r, g, b, a))
    }

    /// Decodes BMP pixels into a caller-provided RGB565 buffer with zero heap allocation (buffer length must be `>= width * height * 2`).
    pub fn decode_rgb565_into<'b>(&self, dst: &'b mut [u8]) -> Option<ImageData<'b>> {
        let needed = usize::from(self.width)
            .checked_mul(usize::from(self.height))?
            .checked_mul(2)?;
        if dst.len() < needed {
            return None;
        }
        let mut out_idx = 0usize;
        for y in 0..self.height {
            for x in 0..self.width {
                let c = self.pixel(x, y)?;
                let be = c.to_rgb565().0.to_be_bytes();
                let slot = dst.get_mut(out_idx..out_idx.checked_add(2)?)?;
                slot.copy_from_slice(&be);
                out_idx = out_idx.checked_add(2)?;
            }
        }
        let slice = dst.get(..needed)?;
        Some(ImageData::from_rgb565(self.width, self.height, slice))
    }
}

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let lo = *bytes.get(off)?;
    let hi = *bytes.get(off.checked_add(1)?)?;
    Some(u16::from_le_bytes([lo, hi]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let b0 = *bytes.get(off)?;
    let b1 = *bytes.get(off.checked_add(1)?)?;
    let b2 = *bytes.get(off.checked_add(2)?)?;
    let b3 = *bytes.get(off.checked_add(3)?)?;
    Some(u32::from_le_bytes([b0, b1, b2, b3]))
}

fn read_i32_le(bytes: &[u8], off: usize) -> Option<i32> {
    read_u32_le(bytes, off).map(|v| v as i32)
}

/// Zero-copy parser for uncompressed 24-bit / 32-bit BMP byte streams (safely returns `None` on invalid format or out-of-bounds, never panics).
#[must_use]
pub fn decode_bmp(bytes: &[u8]) -> Option<BmpImage<'_>> {
    if bytes.len() < 54 {
        return None;
    }
    if bytes.get(0..2) != Some(b"BM") {
        return None;
    }
    let data_offset = read_u32_le(bytes, 10)? as usize;
    let dib_size = read_u32_le(bytes, 14)?;
    if dib_size < 40 {
        return None;
    }
    let raw_w = read_i32_le(bytes, 18)?;
    let raw_h = read_i32_le(bytes, 22)?;
    let planes = read_u16_le(bytes, 26)?;
    let bpp = read_u16_le(bytes, 28)?;
    let compression = read_u32_le(bytes, 30)?;

    if planes != 1 || (bpp != 24 && bpp != 32) || compression != 0 || raw_w <= 0 || raw_h == 0 {
        return None;
    }

    let top_down = raw_h < 0;
    let abs_h = raw_h.unsigned_abs();
    let width = u16::try_from(raw_w).ok()?;
    let height = u16::try_from(abs_h).ok()?;

    // BMP rows are padded to 4-byte boundaries
    let row_bits = usize::from(width).checked_mul(usize::from(bpp))?;
    let row_stride = row_bits.div_ceil(32).checked_mul(4)?;
    let total_bytes = row_stride.checked_mul(usize::from(height))?;
    let pixel_data = bytes.get(data_offset..data_offset.checked_add(total_bytes)?)?;

    Some(BmpImage {
        width,
        height,
        bpp,
        top_down,
        row_stride,
        pixel_data,
    })
}
