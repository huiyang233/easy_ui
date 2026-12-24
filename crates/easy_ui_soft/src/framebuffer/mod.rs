//! Software framebuffer renderers: full-screen (`full`), low-RAM strip/Ping-Pong DMA (`strip`),
//! and 1-bit vertical page-packed monochrome OLED (`mono`).

mod full;
mod mono;
mod strip;

use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect};
use easy_ui_core::render::{BuiltinFontMeasurer, GrayscaleGlyph, glyph_8x8};
use easy_ui_core::style::FontId;

pub use full::{Rgb32Framebuffer, Rgb565Framebuffer};
pub use mono::MonoPageFramebuffer;
pub use strip::{
    BandFlusher, Rgb565StripFramebuffer, render_rgb565_dirty_strips,
    render_rgb565_ping_pong_dirty, render_rgb565_ping_pong_dirty_be, render_rgb565_strips,
};

/// Unrolled safe slice fill that lets LLVM emit 32-bit `STR`/`STM` bursts on 32-bit MCUs.
#[inline]
pub(crate) fn fill_u16_fast(row: &mut [u16], val: u16) {
    let (chunks, rem) = row.as_chunks_mut::<8>();
    let block = [val; 8];
    for chunk in chunks {
        *chunk = block;
    }
    rem.fill(val);
}

/// Exact division-free `(a * b + 127) / 255` identity for all `u8` inputs.
#[inline]
pub(crate) const fn mul_alpha_u8(a: u8, b: u8) -> u8 {
    if b == 255 {
        a
    } else if a == 255 {
        b
    } else {
        let t = (a as u32) * (b as u32) + 128;
        ((t + (t >> 8)) >> 8) as u8
    }
}

/// Direct row-buffer blitter for big-endian RGB565 pixel rows into an RGB565 framebuffer/strip.
///
/// Zero `Color` conversion overhead; on little-endian targets with `big_endian == true`, copies raw
/// wire-order halfwords with zero byte-swapping. Returns the touched screen-space rect.
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_rgb565_row_buf(
    buffer: &mut [u16],
    stride: usize,
    y_offset: u32,
    band_height: u32,
    big_endian: bool,
    origin: Point,
    pixels_be: &[u8],
) -> Rect {
    let count = pixels_be.len() / 2;
    if count == 0 || origin.y < 0 {
        return Rect::ZERO;
    }
    let y = origin.y as u32;
    if y < y_offset || y >= y_offset.saturating_add(band_height) {
        return Rect::ZERO;
    }
    let x_start = origin.x.max(0);
    let x_end = origin.x.saturating_add(count as i32).min(stride as i32);
    if x_start >= x_end {
        return Rect::ZERO;
    }
    let src_skip = (x_start - origin.x) as usize;
    let copy_len = (x_end - x_start) as usize;
    let local_y = y.saturating_sub(y_offset) as usize;
    let dst_start = local_y.saturating_mul(stride).saturating_add(x_start as usize);
    let dst_end = dst_start.saturating_add(copy_len);
    let src_byte_start = src_skip.saturating_mul(2);
    let src_byte_end = src_byte_start.saturating_add(copy_len.saturating_mul(2));
    if let (Some(dst), Some(src)) = (
        buffer.get_mut(dst_start..dst_end),
        pixels_be.get(src_byte_start..src_byte_end),
    ) {
        let (chunks, _) = src.as_chunks::<2>();
        if big_endian {
            for (d, &[hi, lo]) in dst.iter_mut().zip(chunks.iter()) {
                *d = u16::from_le_bytes([hi, lo]);
            }
        } else {
            for (d, &[hi, lo]) in dst.iter_mut().zip(chunks.iter()) {
                *d = u16::from_be_bytes([hi, lo]);
            }
        }
        Rect::new(x_start, origin.y, copy_len as u32, 1)
    } else {
        Rect::ZERO
    }
}

/// Direct row-buffer blitter for big-endian RGB565 pixel rows into an `0x00RRGGBB` 32-bit framebuffer.
pub(crate) fn blit_rgb565_row_rgb32(
    buffer: &mut [u32],
    stride: usize,
    height: u32,
    origin: Point,
    pixels_be: &[u8],
) -> Rect {
    let count = pixels_be.len() / 2;
    if count == 0 || origin.y < 0 || (origin.y as u32) >= height {
        return Rect::ZERO;
    }
    let x_start = origin.x.max(0);
    let x_end = origin.x.saturating_add(count as i32).min(stride as i32);
    if x_start >= x_end {
        return Rect::ZERO;
    }
    let src_skip = (x_start - origin.x) as usize;
    let copy_len = (x_end - x_start) as usize;
    let dst_start = (origin.y as usize)
        .saturating_mul(stride)
        .saturating_add(x_start as usize);
    let dst_end = dst_start.saturating_add(copy_len);
    let src_byte_start = src_skip.saturating_mul(2);
    let src_byte_end = src_byte_start.saturating_add(copy_len.saturating_mul(2));
    if let (Some(dst), Some(src)) = (
        buffer.get_mut(dst_start..dst_end),
        pixels_be.get(src_byte_start..src_byte_end),
    ) {
        let (chunks, _) = src.as_chunks::<2>();
        for (d, &[hi, lo]) in dst.iter_mut().zip(chunks.iter()) {
            let c = Color::from_rgb565(Rgb565(u16::from_be_bytes([hi, lo])));
            *d = c.to_u32_rgb();
        }
        Rect::new(x_start, origin.y, copy_len as u32, 1)
    } else {
        Rect::ZERO
    }
}

/// Direct row-buffer blitter for 4-bit anti-aliased grayscale glyphs into an RGB565 buffer
/// (hoists `color.to_rgb565()`, endianness, clip intersection, and skips clipped top/bottom rows in `O(1)`).
///
/// Returns the clipped bounding box that was touched (or `Rect::ZERO` if fully clipped).
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_grayscale_glyph_rgb565(
    buffer: &mut [u16],
    stride: usize,
    y_offset: u32,
    band_height: u32,
    big_endian: bool,
    origin: Point,
    glyph: GrayscaleGlyph<'_>,
    color: Color,
    clip: Rect,
) -> Rect {
    let color_alpha = color.alpha();
    let w = usize::from(glyph.width);
    let h = usize::from(glyph.height);
    if color_alpha == 0 || w == 0 || h == 0 {
        return Rect::ZERO;
    }
    let band_rect = Rect::new(0, y_offset as i32, stride as u32, band_height);
    let eff_clip = clip.intersect(band_rect);
    let glyph_rect = Rect::new(
        origin.x,
        origin.y,
        u32::from(glyph.width),
        u32::from(glyph.height),
    );
    let visible = glyph_rect.intersect(eff_clip);
    if visible.is_empty() {
        return Rect::ZERO;
    }

    let fg = color.to_rgb565();
    let fg_raw = if big_endian { fg.0.swap_bytes() } else { fg.0 };
    let clip_l = visible.left();
    let clip_r = visible.right();
    let clip_t = visible.top();
    let clip_b = visible.bottom();
    let y_off_i32 = y_offset as i32;

    // Pre-skip top rows clipped above `visible.top()` in O(1)
    let start_row = (clip_t - origin.y).max(0) as usize;
    let end_row = (clip_b - origin.y).clamp(0, h as i32) as usize;
    let start_px = start_row.saturating_mul(w);
    let start_byte = start_px / 2;
    let (mut x, mut y) = if (start_px & 1) == 1 && start_row > 0 {
        // High nibble of `start_byte` is `(w - 1, start_row - 1)` which fails `py >= clip_t`
        (w - 1, start_row - 1)
    } else {
        (0usize, start_row)
    };
    let Some(data) = glyph.data.get(start_byte..) else {
        return Rect::ZERO;
    };

    for &byte in data {
        if byte == 0 {
            x = x.saturating_add(2);
            while x >= w {
                x = x.saturating_sub(w);
                y = y.saturating_add(1);
            }
            if y >= end_row {
                break;
            }
            continue;
        }

        // High nibble
        let hi = (byte >> 4) & 0x0F;
        if hi != 0 {
            let py = origin.y.saturating_add(y as i32);
            let px = origin.x.saturating_add(x as i32);
            if py >= clip_t && py < clip_b && px >= clip_l && px < clip_r {
                let local_y = (py - y_off_i32) as usize;
                let idx = local_y.saturating_mul(stride).saturating_add(px as usize);
                if let Some(pixel) = buffer.get_mut(idx) {
                    let alpha = mul_alpha_u8(hi.saturating_mul(17), color_alpha);
                    if alpha == 255 {
                        *pixel = fg_raw;
                    } else if alpha > 0 {
                        let bg = if big_endian {
                            Rgb565(pixel.swap_bytes())
                        } else {
                            Rgb565(*pixel)
                        };
                        let blended = Rgb565::blend(bg, fg, alpha).0;
                        *pixel = if big_endian {
                            blended.swap_bytes()
                        } else {
                            blended
                        };
                    }
                }
            }
        }
        x = x.saturating_add(1);
        if x >= w {
            x = 0;
            y = y.saturating_add(1);
            if y >= end_row {
                break;
            }
        }

        // Low nibble
        let lo = byte & 0x0F;
        if lo != 0 {
            let py = origin.y.saturating_add(y as i32);
            let px = origin.x.saturating_add(x as i32);
            if py >= clip_t && py < clip_b && px >= clip_l && px < clip_r {
                let local_y = (py - y_off_i32) as usize;
                let idx = local_y.saturating_mul(stride).saturating_add(px as usize);
                if let Some(pixel) = buffer.get_mut(idx) {
                    let alpha = mul_alpha_u8(lo.saturating_mul(17), color_alpha);
                    if alpha == 255 {
                        *pixel = fg_raw;
                    } else if alpha > 0 {
                        let bg = if big_endian {
                            Rgb565(pixel.swap_bytes())
                        } else {
                            Rgb565(*pixel)
                        };
                        let blended = Rgb565::blend(bg, fg, alpha).0;
                        *pixel = if big_endian {
                            blended.swap_bytes()
                        } else {
                            blended
                        };
                    }
                }
            }
        }
        x = x.saturating_add(1);
        if x >= w {
            x = 0;
            y = y.saturating_add(1);
            if y >= end_row {
                break;
            }
        }
    }

    visible
}

/// Direct row-buffer blitter for 4-bit anti-aliased grayscale glyphs into an `0x00RRGGBB` 32-bit buffer.
pub(crate) fn blit_grayscale_glyph_rgb32(
    buffer: &mut [u32],
    stride: usize,
    height: u32,
    origin: Point,
    glyph: GrayscaleGlyph<'_>,
    color: Color,
    clip: Rect,
) -> Rect {
    let color_alpha = color.alpha();
    let w = usize::from(glyph.width);
    let h = usize::from(glyph.height);
    if color_alpha == 0 || w == 0 || h == 0 {
        return Rect::ZERO;
    }
    let bounds = Rect::new(0, 0, stride as u32, height);
    let eff_clip = clip.intersect(bounds);
    let glyph_rect = Rect::new(
        origin.x,
        origin.y,
        u32::from(glyph.width),
        u32::from(glyph.height),
    );
    let visible = glyph_rect.intersect(eff_clip);
    if visible.is_empty() {
        return Rect::ZERO;
    }

    let fg_raw = color.to_u32_rgb();
    let clip_l = visible.left();
    let clip_r = visible.right();
    let clip_t = visible.top();
    let clip_b = visible.bottom();

    let start_row = (clip_t - origin.y).max(0) as usize;
    let end_row = (clip_b - origin.y).clamp(0, h as i32) as usize;
    let start_px = start_row.saturating_mul(w);
    let start_byte = start_px / 2;
    let (mut x, mut y) = if (start_px & 1) == 1 && start_row > 0 {
        (w - 1, start_row - 1)
    } else {
        (0usize, start_row)
    };
    let Some(data) = glyph.data.get(start_byte..) else {
        return Rect::ZERO;
    };

    for &byte in data {
        if byte == 0 {
            x = x.saturating_add(2);
            while x >= w {
                x = x.saturating_sub(w);
                y = y.saturating_add(1);
            }
            if y >= end_row {
                break;
            }
            continue;
        }

        let hi = (byte >> 4) & 0x0F;
        if hi != 0 {
            let py = origin.y.saturating_add(y as i32);
            let px = origin.x.saturating_add(x as i32);
            if py >= clip_t && py < clip_b && px >= clip_l && px < clip_r {
                let idx = (py as usize).saturating_mul(stride).saturating_add(px as usize);
                if let Some(pixel) = buffer.get_mut(idx) {
                    let alpha = mul_alpha_u8(hi.saturating_mul(17), color_alpha);
                    if alpha == 255 {
                        *pixel = fg_raw;
                    } else if alpha > 0 {
                        let bg = Color::from_u32_rgb(*pixel);
                        *pixel = Color::blend(bg, color, alpha).to_u32_rgb();
                    }
                }
            }
        }
        x = x.saturating_add(1);
        if x >= w {
            x = 0;
            y = y.saturating_add(1);
            if y >= end_row {
                break;
            }
        }

        let lo = byte & 0x0F;
        if lo != 0 {
            let py = origin.y.saturating_add(y as i32);
            let px = origin.x.saturating_add(x as i32);
            if py >= clip_t && py < clip_b && px >= clip_l && px < clip_r {
                let idx = (py as usize).saturating_mul(stride).saturating_add(px as usize);
                if let Some(pixel) = buffer.get_mut(idx) {
                    let alpha = mul_alpha_u8(lo.saturating_mul(17), color_alpha);
                    if alpha == 255 {
                        *pixel = fg_raw;
                    } else if alpha > 0 {
                        let bg = Color::from_u32_rgb(*pixel);
                        *pixel = Color::blend(bg, color, alpha).to_u32_rgb();
                    }
                }
            }
        }
        x = x.saturating_add(1);
        if x >= w {
            x = 0;
            y = y.saturating_add(1);
            if y >= end_row {
                break;
            }
        }
    }

    visible
}

/// Direct row-buffer blitter for 1x built-in 8x8 ASCII bitmap text into an RGB565 buffer.
/// Returns `Some(touched_rect)` if handled (scale == 1), or `None` if caller should fall back (scale > 1).
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_text_8x8_rgb565(
    buffer: &mut [u16],
    stride: usize,
    y_offset: u32,
    band_height: u32,
    big_endian: bool,
    origin: Point,
    text: &str,
    font: FontId,
    color: Color,
    clip: Rect,
) -> Option<Rect> {
    if BuiltinFontMeasurer::scale(font) != 1 {
        return None;
    }
    let band_rect = Rect::new(0, y_offset as i32, stride as u32, band_height);
    let eff_clip = clip.intersect(band_rect);
    if eff_clip.is_empty()
        || origin.y >= eff_clip.bottom()
        || origin.y.saturating_add(8) <= eff_clip.top()
    {
        return Some(Rect::ZERO);
    }

    let fg = color.to_rgb565();
    let fg_raw = if big_endian { fg.0.swap_bytes() } else { fg.0 };
    let clip_l = eff_clip.left();
    let clip_r = eff_clip.right();
    let clip_t = eff_clip.top();
    let clip_b = eff_clip.bottom();
    let y_off_i32 = y_offset as i32;

    let row_start_idx = (clip_t - origin.y).clamp(0, 8) as usize;
    let row_end_idx = (clip_b - origin.y).clamp(0, 8) as usize;

    let mut cursor_x = origin.x;
    for ch in text.chars() {
        if cursor_x >= clip_r {
            break;
        }
        if cursor_x.saturating_add(8) > clip_l {
            let bitmap = glyph_8x8(ch);
            for row_idx in row_start_idx..row_end_idx {
                let row_bits = bitmap.get(row_idx).copied().unwrap_or(0);
                if row_bits == 0 {
                    continue;
                }
                let py = origin.y.saturating_add(row_idx as i32);
                let local_y = (py - y_off_i32) as usize;
                let base = local_y.saturating_mul(stride);
                for col_idx in 0..8i32 {
                    if (row_bits & (0x80 >> col_idx)) != 0 {
                        let px = cursor_x.saturating_add(col_idx);
                        if px >= clip_l
                            && px < clip_r
                            && let Some(pixel) = buffer.get_mut(base.saturating_add(px as usize))
                        {
                            *pixel = fg_raw;
                        }
                    }
                }
            }
        }
        cursor_x = cursor_x.saturating_add(8);
    }

    let text_rect = Rect::new(
        origin.x,
        origin.y,
        cursor_x.saturating_sub(origin.x).max(0) as u32,
        8,
    );
    Some(text_rect.intersect(eff_clip))
}

/// Direct row-buffer blitter for 1x built-in 8x8 ASCII bitmap text into an `0x00RRGGBB` 32-bit buffer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_text_8x8_rgb32(
    buffer: &mut [u32],
    stride: usize,
    height: u32,
    origin: Point,
    text: &str,
    font: FontId,
    color: Color,
    clip: Rect,
) -> Option<Rect> {
    if BuiltinFontMeasurer::scale(font) != 1 {
        return None;
    }
    let bounds = Rect::new(0, 0, stride as u32, height);
    let eff_clip = clip.intersect(bounds);
    if eff_clip.is_empty()
        || origin.y >= eff_clip.bottom()
        || origin.y.saturating_add(8) <= eff_clip.top()
    {
        return Some(Rect::ZERO);
    }

    let fg_raw = color.to_u32_rgb();
    let clip_l = eff_clip.left();
    let clip_r = eff_clip.right();
    let clip_t = eff_clip.top();
    let clip_b = eff_clip.bottom();

    let row_start_idx = (clip_t - origin.y).clamp(0, 8) as usize;
    let row_end_idx = (clip_b - origin.y).clamp(0, 8) as usize;

    let mut cursor_x = origin.x;
    for ch in text.chars() {
        if cursor_x >= clip_r {
            break;
        }
        if cursor_x.saturating_add(8) > clip_l {
            let bitmap = glyph_8x8(ch);
            for row_idx in row_start_idx..row_end_idx {
                let row_bits = bitmap.get(row_idx).copied().unwrap_or(0);
                if row_bits == 0 {
                    continue;
                }
                let py = origin.y.saturating_add(row_idx as i32);
                let base = (py as usize).saturating_mul(stride);
                for col_idx in 0..8i32 {
                    if (row_bits & (0x80 >> col_idx)) != 0 {
                        let px = cursor_x.saturating_add(col_idx);
                        if px >= clip_l
                            && px < clip_r
                            && let Some(pixel) = buffer.get_mut(base.saturating_add(px as usize))
                        {
                            *pixel = fg_raw;
                        }
                    }
                }
            }
        }
        cursor_x = cursor_x.saturating_add(8);
    }

    let text_rect = Rect::new(
        origin.x,
        origin.y,
        cursor_x.saturating_sub(origin.x).max(0) as u32,
        8,
    );
    Some(text_rect.intersect(eff_clip))
}
