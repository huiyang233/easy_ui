//! STM32 DMA2D hardware operation trait and RGB565 framebuffer renderer implementation.

use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::{BuiltinFontMeasurer, GrayscaleGlyph, Renderer, glyph_8x8};
use easy_ui_core::style::FontId;

#[inline]
const fn mul_alpha_u8(a: u8, b: u8) -> u8 {
    if b == 255 {
        a
    } else if a == 255 {
        b
    } else {
        let t = (a as u32) * (b as u32) + 128;
        ((t + (t >> 8)) >> 8) as u8
    }
}

/// STM32 DMA2D hardware 2D acceleration primitive abstraction (implemented by HAL layers to keep the UI layer `0 unsafe`).
pub trait Dma2dOps {
    /// Hardware error type.
    type Error;

    /// DMA2D **R2M (Register-to-Memory)** hardware solid rectangle fill (RGB565).
    ///
    /// - `fb`: Target RGB565 framebuffer slice
    /// - `fb_stride`: Framebuffer stride in pixels per row (display width)
    /// - `rect`: Target rectangle clipped to the viewport
    /// - `rgb565`: 16-bit fill color
    fn fill_rect_r2m(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
    ) -> Result<(), Self::Error>;

    /// DMA2D **M2M_BLEND** hardware translucent rectangle blending (RGB565 + global alpha `0..=255`).
    ///
    /// Falls back to the default software implementation if no hardware blending channel is configured.
    fn blend_rect_m2m(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        let fg = Rgb565(rgb565);
        let stride = fb_stride as usize;
        let x0 = rect.left() as usize;
        let x1 = rect.right() as usize;
        for y in rect.top()..rect.bottom() {
            let row_base = (y as usize).saturating_mul(stride);
            if let Some(row) = fb.get_mut(row_base.saturating_add(x0)..row_base.saturating_add(x1)) {
                for slot in row {
                    *slot = Rgb565::blend(Rgb565(*slot), fg, alpha).0;
                }
            }
        }
        Ok(())
    }

    /// DMA2D **M2M (Memory-to-Memory)** hardware row blit of big-endian RGB565 pixels (`pixels_be.len() == 2 * width`).
    ///
    /// Falls back to a safe direct row conversion loop if the HAL does not override this hook.
    fn blit_rgb565_m2m(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        origin: Point,
        pixels_be: &[u8],
    ) -> Result<(), Self::Error> {
        let count = pixels_be.len() / 2;
        if count == 0 || origin.y < 0 {
            return Ok(());
        }
        let stride = fb_stride as usize;
        let x_start = origin.x.max(0);
        let x_end = origin.x.saturating_add(count as i32).min(stride as i32);
        if x_start >= x_end {
            return Ok(());
        }
        let src_skip = (x_start - origin.x) as usize;
        let copy_len = (x_end - x_start) as usize;
        let dst_start = (origin.y as usize)
            .saturating_mul(stride)
            .saturating_add(x_start as usize);
        let dst_end = dst_start.saturating_add(copy_len);
        let src_start = src_skip.saturating_mul(2);
        let src_end = src_start.saturating_add(copy_len.saturating_mul(2));
        if let (Some(dst), Some(src)) = (fb.get_mut(dst_start..dst_end), pixels_be.get(src_start..src_end)) {
            let (chunks, _) = src.as_chunks::<2>();
            for (d, &[hi, lo]) in dst.iter_mut().zip(chunks.iter()) {
                *d = u16::from_be_bytes([hi, lo]);
            }
        }
        Ok(())
    }

    /// DMA2D **A4 (4-bit Alpha-Only PFC)** hardware glyph blend against RGB565 framebuffer.
    ///
    /// Falls back to a fast safe clipped nibble blitter if the HAL does not override this hook.
    #[allow(clippy::too_many_arguments)]
    fn blend_a4_glyph(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        rgb565: u16,
        alpha: u8,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        let w = usize::from(glyph.width);
        let h = usize::from(glyph.height);
        if alpha == 0 || w == 0 || h == 0 || clip.is_empty() {
            return Ok(());
        }
        let fg = Rgb565(rgb565);
        let stride = fb_stride as usize;
        let clip_l = clip.left();
        let clip_r = clip.right();
        let clip_t = clip.top();
        let clip_b = clip.bottom();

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
            return Ok(());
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
                    if let Some(pixel) = fb.get_mut(idx) {
                        let cov = mul_alpha_u8(hi.saturating_mul(17), alpha);
                        if cov == 255 {
                            *pixel = rgb565;
                        } else if cov > 0 {
                            *pixel = Rgb565::blend(Rgb565(*pixel), fg, cov).0;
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
                    if let Some(pixel) = fb.get_mut(idx) {
                        let cov = mul_alpha_u8(lo.saturating_mul(17), alpha);
                        if cov == 255 {
                            *pixel = rgb565;
                        } else if cov > 0 {
                            *pixel = Rgb565::blend(Rgb565(*pixel), fg, cov).0;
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
        Ok(())
    }
}

/// STM32 DMA2D hardware-accelerated RGB565 framebuffer renderer (with fast 4-scalar dirty-rect bounding box tracking).
pub struct Dma2dFramebuffer<'a, Ops> {
    buffer: &'a mut [u16],
    size: Size,
    ops: Ops,
    dirty_min_x: i32,
    dirty_min_y: i32,
    dirty_max_x: i32,
    dirty_max_y: i32,
}

impl<'a, Ops> Dma2dFramebuffer<'a, Ops> {
    /// Creates a DMA2D hardware-accelerated renderer (zero-copy binding to external LTDC/RGB565 video memory).
    #[must_use]
    pub fn new(buffer: &'a mut [u16], width: u32, height: u32, ops: Ops) -> Self {
        Self {
            buffer,
            size: Size::new(width, height),
            ops,
            dirty_min_x: i32::MAX,
            dirty_min_y: i32::MAX,
            dirty_max_x: i32::MIN,
            dirty_max_y: i32::MIN,
        }
    }

    /// Returns a shared reference to the hardware abstraction instance.
    #[must_use]
    pub const fn ops(&self) -> &Ops {
        &self.ops
    }

    /// Returns a mutable reference to the hardware abstraction instance.
    pub fn ops_mut(&mut self) -> &mut Ops {
        &mut self.ops
    }

    #[inline]
    fn mark_dirty_rect(&mut self, rect: Rect) {
        if rect.left() < self.dirty_min_x {
            self.dirty_min_x = rect.left();
        }
        if rect.top() < self.dirty_min_y {
            self.dirty_min_y = rect.top();
        }
        if rect.right() > self.dirty_max_x {
            self.dirty_max_x = rect.right();
        }
        if rect.bottom() > self.dirty_max_y {
            self.dirty_max_y = rect.bottom();
        }
    }

    #[inline]
    fn mark_dirty_point(&mut self, x: i32, y: i32) {
        if x < self.dirty_min_x {
            self.dirty_min_x = x;
        }
        if y < self.dirty_min_y {
            self.dirty_min_y = y;
        }
        let x1 = x.saturating_add(1);
        let y1 = y.saturating_add(1);
        if x1 > self.dirty_max_x {
            self.dirty_max_x = x1;
        }
        if y1 > self.dirty_max_y {
            self.dirty_max_y = y1;
        }
    }

    /// Returns the minimal dirty-rect bounding box modified since the last clear.
    #[must_use]
    pub const fn dirty_rect(&self) -> Rect {
        if self.dirty_min_x >= self.dirty_max_x || self.dirty_min_y >= self.dirty_max_y {
            Rect::ZERO
        } else {
            Rect::new(
                self.dirty_min_x,
                self.dirty_min_y,
                self.dirty_max_x.saturating_sub(self.dirty_min_x) as u32,
                self.dirty_max_y.saturating_sub(self.dirty_min_y) as u32,
            )
        }
    }

    /// Clears the dirty-rect tracking state.
    pub fn clear_dirty(&mut self) {
        self.dirty_min_x = i32::MAX;
        self.dirty_min_y = i32::MAX;
        self.dirty_max_x = i32::MIN;
        self.dirty_max_y = i32::MIN;
    }
}

impl<Ops: Dma2dOps> Renderer for Dma2dFramebuffer<'_, Ops> {
    type Error = Ops::Error;

    fn viewport(&self) -> Size {
        self.size
    }

    #[inline]
    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        if pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return Ok(());
        }
        let idx = (y as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize);
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let next = color.to_rgb565().0;
            if *pixel != next {
                *pixel = next;
                self.mark_dirty_point(pos.x, pos.y);
            }
        }
        Ok(())
    }

    #[inline]
    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha == 0 || pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        if alpha == 255 {
            return self.draw_pixel(pos, color);
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return Ok(());
        }
        let idx = (y as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize);
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let bg = Rgb565(*pixel);
            let next = Rgb565::blend(bg, color.to_rgb565(), alpha).0;
            if *pixel != next {
                *pixel = next;
                self.mark_dirty_point(pos.x, pos.y);
            }
        }
        Ok(())
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let clipped = rect.intersect(bounds);
        if clipped.is_empty() {
            return Ok(());
        }
        self.ops
            .fill_rect_r2m(self.buffer, self.size.width, clipped, color.to_rgb565().0)?;
        self.mark_dirty_rect(clipped);
        Ok(())
    }

    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let a = color.alpha();
        if a == 0 {
            return Ok(());
        }
        if a == 255 {
            return self.fill_rect(rect, color);
        }
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let clipped = rect.intersect(bounds);
        if clipped.is_empty() {
            return Ok(());
        }
        self.ops.blend_rect_m2m(
            self.buffer,
            self.size.width,
            clipped,
            color.to_rgb565().0,
            a,
        )?;
        self.mark_dirty_rect(clipped);
        Ok(())
    }

    fn blit_rgb565_row(&mut self, origin: Point, pixels_be: &[u8]) -> Result<(), Self::Error> {
        let count = pixels_be.len() / 2;
        if count == 0 || origin.y < 0 || (origin.y as u32) >= self.size.height {
            return Ok(());
        }
        let x_start = origin.x.max(0);
        let x_end = origin
            .x
            .saturating_add(count as i32)
            .min(self.size.width as i32);
        if x_start >= x_end {
            return Ok(());
        }
        self.ops
            .blit_rgb565_m2m(self.buffer, self.size.width, origin, pixels_be)?;
        self.mark_dirty_rect(Rect::new(x_start, origin.y, (x_end - x_start) as u32, 1));
        Ok(())
    }

    fn draw_grayscale_glyph_clipped(
        &mut self,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let glyph_rect = Rect::new(
            origin.x,
            origin.y,
            u32::from(glyph.width),
            u32::from(glyph.height),
        );
        let visible = glyph_rect.intersect(clip).intersect(bounds);
        if visible.is_empty() || color.alpha() == 0 {
            return Ok(());
        }
        self.ops.blend_a4_glyph(
            self.buffer,
            self.size.width,
            origin,
            glyph,
            color.to_rgb565().0,
            color.alpha(),
            visible,
        )?;
        self.mark_dirty_rect(visible);
        Ok(())
    }

    fn draw_text_clipped(
        &mut self,
        origin: Point,
        text: &str,
        font: FontId,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        if BuiltinFontMeasurer::scale(font) != 1 {
            return self.draw_text(origin, text, font, color);
        }
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let eff_clip = clip.intersect(bounds);
        if eff_clip.is_empty()
            || origin.y >= eff_clip.bottom()
            || origin.y.saturating_add(8) <= eff_clip.top()
        {
            return Ok(());
        }
        let fg_raw = color.to_rgb565().0;
        let stride = self.size.width as usize;
        let clip_l = eff_clip.left();
        let clip_r = eff_clip.right();
        let row_start = (eff_clip.top() - origin.y).clamp(0, 8) as usize;
        let row_end = (eff_clip.bottom() - origin.y).clamp(0, 8) as usize;

        let mut cursor_x = origin.x;
        for ch in text.chars() {
            if cursor_x >= clip_r {
                break;
            }
            if cursor_x.saturating_add(8) > clip_l {
                let bitmap = glyph_8x8(ch);
                for row_idx in row_start..row_end {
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
                                && let Some(pixel) =
                                    self.buffer.get_mut(base.saturating_add(px as usize))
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
        let touched = text_rect.intersect(eff_clip);
        if !touched.is_empty() {
            self.mark_dirty_rect(touched);
        }
        Ok(())
    }
}
