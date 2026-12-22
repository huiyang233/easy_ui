//! Software framebuffer renderers split into full-screen (`full`) and low-RAM strip (`strip`) modules.

mod full;
mod strip;

use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect};
use easy_ui_core::render::{BuiltinFontMeasurer, GrayscaleGlyph, glyph_8x8};
use easy_ui_core::style::FontId;

pub use full::{Rgb32Framebuffer, Rgb565Framebuffer};
pub use strip::{Rgb565StripFramebuffer, render_rgb565_dirty_strips, render_rgb565_strips};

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

#[inline]
const fn mul_alpha_u8(a: u8, b: u8) -> u8 {
    if b == 255 {
        a
    } else if a == 255 {
        b
    } else {
        ((a as u16 * b as u16 + 127) / 255) as u8
    }
}

/// Direct row-buffer blitter for 4-bit anti-aliased grayscale glyphs into an RGB565 buffer
/// (hoists `color.to_rgb565()`, endianness, and clip intersection outside the pixel loop).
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

    let mut x = 0usize;
    let mut y = 0usize;
    for &byte in glyph.data {
        if byte == 0 {
            x = x.saturating_add(2);
            while x >= w {
                x = x.saturating_sub(w);
                y = y.saturating_add(1);
            }
            if y >= h {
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
            if y >= h {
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
            if y >= h {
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
    if eff_clip.is_empty() || origin.y >= eff_clip.bottom() || origin.y.saturating_add(8) <= eff_clip.top() {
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
                        if px >= clip_l && px < clip_r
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
