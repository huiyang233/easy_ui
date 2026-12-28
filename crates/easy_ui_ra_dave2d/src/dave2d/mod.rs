//! Renesas RA TES D/AVE 2D hardware operation trait and RGB565 GPU framebuffer renderer.

use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::{BuiltinFontMeasurer, GrayscaleGlyph, Renderer, glyph_8x8};
use easy_ui_core::style::FontId;

/// Renesas RA Dave2D hardware 2D GPU primitive abstraction (implemented by HAL layers to keep UI `0 unsafe`).
pub trait Dave2dOps {
    /// Hardware error type.
    type Error;

    /// Hardware solid RGB565 rectangle fill.
    fn fill_rect(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
    ) -> Result<(), Self::Error>;

    /// Hardware translucent RGB565 rectangle alpha blend (`alpha` in `0..=255`).
    fn blend_rect(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error>;

    /// Hardware 256-level anti-aliased filled circle (`QUAD1ENABLE`).
    #[allow(clippy::too_many_arguments)]
    fn fill_circle_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        center: Point,
        radius: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error>;

    /// Hardware 256-level anti-aliased filled rounded rectangle.
    #[allow(clippy::too_many_arguments)]
    fn fill_rounded_rect_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        radius: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error>;

    /// Optional hardware 256-level anti-aliased thick line segment (`Ok(true)` if accelerated,
    /// `Ok(false)` to fall back cleanly to software rendering).
    #[allow(clippy::too_many_arguments)]
    fn fill_line_aa(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        _p0: Point,
        _p1: Point,
        _width: u16,
        _rgb565: u16,
        _alpha: u8,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }

    /// Optional hardware 256-level anti-aliased vertical trapezoid (`Chart` / `Sparkline` area fill).
    #[allow(clippy::too_many_arguments)]
    fn fill_trapezoid_aa(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        _p0: Point,
        _p1: Point,
        _bottom_y: i32,
        _rgb565: u16,
        _alpha: u8,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }

    /// Optional hardware 256-level anti-aliased circular ring or clockwise arc (`RingGauge` & `Spinner`).
    #[allow(clippy::too_many_arguments)]
    fn fill_ring_arc_aa(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        _center: Point,
        _outer_r: u16,
        _inner_r: u16,
        _start_permille: u16,
        _sweep_permille: u16,
        _rgb565: u16,
        _alpha: u8,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }

    /// Optional hardware 8-bit alpha-mask (A8) glyph/bitmap tint & blend onto an RGB565 framebuffer
    /// (`Ok(true)` if accelerated, `Ok(false)` to fall back cleanly to software blending).
    #[allow(clippy::too_many_arguments)]
    fn blend_a8_mask(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        _dst_x: u32,
        _dst_y: u32,
        _mask: &[u8],
        _mask_stride: u32,
        _w: u32,
        _h: u32,
        _rgb565: u16,
        _alpha: u8,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
}

impl<T: Dave2dOps> Dave2dOps for &mut T {
    type Error = T::Error;

    #[inline]
    fn fill_rect(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
    ) -> Result<(), Self::Error> {
        (**self).fill_rect(fb, fb_stride, rect, rgb565)
    }

    #[inline]
    fn blend_rect(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        (**self).blend_rect(fb, fb_stride, rect, rgb565, alpha)
    }

    #[inline]
    fn fill_circle_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        center: Point,
        radius: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        (**self).fill_circle_aa(fb, fb_stride, center, radius, rgb565, alpha)
    }

    #[inline]
    fn fill_rounded_rect_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        radius: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        (**self).fill_rounded_rect_aa(fb, fb_stride, rect, radius, rgb565, alpha)
    }

    #[inline]
    fn fill_line_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        p0: Point,
        p1: Point,
        width: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        (**self).fill_line_aa(fb, fb_stride, p0, p1, width, rgb565, alpha)
    }

    #[inline]
    fn fill_trapezoid_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        p0: Point,
        p1: Point,
        bottom_y: i32,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        (**self).fill_trapezoid_aa(fb, fb_stride, p0, p1, bottom_y, rgb565, alpha)
    }

    #[inline]
    fn fill_ring_arc_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        center: Point,
        outer_r: u16,
        inner_r: u16,
        start_permille: u16,
        sweep_permille: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        (**self).fill_ring_arc_aa(
            fb,
            fb_stride,
            center,
            outer_r,
            inner_r,
            start_permille,
            sweep_permille,
            rgb565,
            alpha,
        )
    }

    #[inline]
    fn blend_a8_mask(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        dst_x: u32,
        dst_y: u32,
        mask: &[u8],
        mask_stride: u32,
        w: u32,
        h: u32,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        (**self).blend_a8_mask(
            fb,
            fb_stride,
            dst_x,
            dst_y,
            mask,
            mask_stride,
            w,
            h,
            rgb565,
            alpha,
        )
    }
}

/// RGB565 framebuffer renderer backed by Renesas RA Dave2D 2D GPU acceleration.
pub struct Dave2dFramebuffer<'a, Ops> {
    buffer: &'a mut [u16],
    size: Size,
    ops: Ops,
}

impl<'a, Ops> Dave2dFramebuffer<'a, Ops> {
    /// Creates a Dave2D GPU-accelerated framebuffer renderer bound zero-copy to `buffer`.
    #[must_use]
    pub fn new(buffer: &'a mut [u16], width: u32, height: u32, ops: Ops) -> Self {
        Self {
            buffer,
            size: Size::new(width, height),
            ops,
        }
    }

    /// Returns a shared reference to the underlying hardware ops adapter.
    #[must_use]
    pub const fn ops(&self) -> &Ops {
        &self.ops
    }

    /// Returns a mutable reference to the underlying hardware ops adapter.
    pub fn ops_mut(&mut self) -> &mut Ops {
        &mut self.ops
    }

    #[inline]
    fn pixel_index(&self, pos: Point) -> Option<usize> {
        if pos.x < 0 || pos.y < 0 {
            return None;
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return None;
        }
        (y as usize)
            .checked_mul(self.size.width as usize)?
            .checked_add(x as usize)
    }
}

impl<Ops: Dave2dOps> Renderer for Dave2dFramebuffer<'_, Ops> {
    type Error = Ops::Error;

    #[inline]
    fn viewport(&self) -> Size {
        self.size
    }

    #[inline]
    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        if color.a == 0 {
            return Ok(());
        }
        if let Some(idx) = self.pixel_index(pos)
            && let Some(slot) = self.buffer.get_mut(idx)
        {
            let fg = color.to_rgb565();
            if color.a == 255 {
                *slot = fg.0;
            } else {
                *slot = Rgb565::blend(Rgb565(*slot), fg, color.a).0;
            }
        }
        Ok(())
    }

    #[inline]
    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        let eff_a = if color.a == 255 {
            alpha
        } else {
            let t = u32::from(color.a) * u32::from(alpha) + 128;
            ((t + (t >> 8)) >> 8) as u8
        };
        if eff_a == 0 {
            return Ok(());
        }
        if let Some(idx) = self.pixel_index(pos)
            && let Some(slot) = self.buffer.get_mut(idx)
        {
            let fg = color.to_rgb565();
            if eff_a == 255 {
                *slot = fg.0;
            } else {
                *slot = Rgb565::blend(Rgb565(*slot), fg, eff_a).0;
            }
        }
        Ok(())
    }

    #[inline]
    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        if color.a == 0 || rect.is_empty() {
            return Ok(());
        }
        let clipped = rect.intersect(Rect::from_origin_size(Point::ZERO, self.size));
        if clipped.is_empty() {
            return Ok(());
        }
        let rgb565 = color.to_rgb565().0;
        let area = clipped.size.width.saturating_mul(clipped.size.height);
        // Smart CPU fast path for tiny/1px rects (avoids Dave2D setup + cache flush overhead)
        if clipped.size.width <= 3 || clipped.size.height <= 3 || area < 128 {
            let stride = self.size.width as usize;
            let x0 = clipped.left().max(0) as usize;
            let x1 = clipped.right().max(0) as usize;
            let y0 = clipped.top().max(0) as usize;
            let y1 = clipped.bottom().max(0) as usize;
            if color.a == 255 {
                for y in y0..y1 {
                    let row_start = y.saturating_mul(stride);
                    if let Some(row) = self.buffer.get_mut(row_start.saturating_add(x0)..row_start.saturating_add(x1)) {
                        row.fill(rgb565);
                    }
                }
            } else {
                for y in y0..y1 {
                    let row_start = y.saturating_mul(stride);
                    if let Some(row) = self.buffer.get_mut(row_start.saturating_add(x0)..row_start.saturating_add(x1)) {
                        for px in row.iter_mut() {
                            *px = Rgb565::blend(Rgb565(*px), Rgb565(rgb565), color.a).0;
                        }
                    }
                }
            }
            return Ok(());
        }
        if color.a == 255 {
            self.ops
                .fill_rect(self.buffer, self.size.width, clipped, rgb565)
        } else {
            self.ops
                .blend_rect(self.buffer, self.size.width, clipped, rgb565, color.a)
        }
    }

    #[inline]
    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        self.fill_rect(rect, color)
    }

    fn draw_rounded_rect(
        &mut self,
        rect: Rect,
        radius: u16,
        fill: Option<Color>,
        border: Option<(u16, Color)>,
    ) -> Result<(), Self::Error> {
        let clip = self.clip_bounds();
        if rect.is_empty() || rect.intersect(clip).is_empty() {
            return Ok(());
        }
        let max_r = (rect.size.width.min(rect.size.height) / 2) as u16;
        let r = radius.min(max_r);

        let fill = fill.filter(|c| c.a > 0);
        let border = border.filter(|&(w, c)| w > 0 && c.a > 0);

        match (fill, border) {
            (Some(fc), None) => {
                if r == 0 {
                    self.fill_rect(rect, fc)
                } else {
                    self.ops.fill_rounded_rect_aa(
                        self.buffer,
                        self.size.width,
                        rect,
                        r,
                        fc.to_rgb565().0,
                        fc.a,
                    )
                }
            }
            (Some(fc), Some((bw, bc))) if r > 0 => {
                // Hybrid GPU + crisp corner SDF (supports both opaque AND translucent Toast/Carousel cards!)
                let bw32 = u32::from(bw);
                let inner_w = rect.size.width.saturating_sub(bw32.saturating_mul(2));
                let inner_h = rect.size.height.saturating_sub(bw32.saturating_mul(2));
                if inner_w > 0 && inner_h > 0 {
                    let inner_rect = Rect::new(
                        rect.origin.x.saturating_add(i32::from(bw)),
                        rect.origin.y.saturating_add(i32::from(bw)),
                        inner_w,
                        inner_h,
                    );
                    let inner_r = r.saturating_sub(bw);
                    if inner_r == 0 {
                        self.fill_rect(inner_rect, fc)?;
                    } else {
                        self.ops.fill_rounded_rect_aa(
                            self.buffer,
                            self.size.width,
                            inner_rect,
                            inner_r,
                            fc.to_rgb565().0,
                            fc.a,
                        )?;
                    }
                }
                // Straight border edges between corners
                let r32 = u32::from(r);
                let h_span = rect.size.width.saturating_sub(r32.saturating_mul(2));
                let v_span = rect.size.height.saturating_sub(r32.saturating_mul(2));
                if h_span > 0 {
                    self.fill_rect(
                        Rect::new(rect.left().saturating_add(i32::from(r)), rect.top(), h_span, bw32),
                        bc,
                    )?;
                    self.fill_rect(
                        Rect::new(
                            rect.left().saturating_add(i32::from(r)),
                            rect.bottom().saturating_sub(i32::from(bw)),
                            h_span,
                            bw32,
                        ),
                        bc,
                    )?;
                }
                if v_span > 0 {
                    self.fill_rect(
                        Rect::new(rect.left(), rect.top().saturating_add(i32::from(r)), bw32, v_span),
                        bc,
                    )?;
                    self.fill_rect(
                        Rect::new(
                            rect.right().saturating_sub(i32::from(bw)),
                            rect.top().saturating_add(i32::from(r)),
                            bw32,
                            v_span,
                        ),
                        bc,
                    )?;
                }
                // Four r×r corners with single-pass 256-level SDF
                let ri = i32::from(r);
                let bwi = i32::from(bw);
                let inner_r_fp = (ri.saturating_sub(bwi).max(0)).saturating_mul(256);
                let outer_r_fp = ri.saturating_mul(256);
                let fc565 = fc.to_rgb565();
                let bc565 = bc.to_rgb565();
                let stride = self.size.width as usize;
                let max_x = self.size.width as i32;
                let max_y = self.size.height as i32;

                for cy_off in 0..ri {
                    let dy_fp = (ri.saturating_sub(cy_off)).saturating_mul(256).saturating_sub(128);
                    let dy_sq = (dy_fp as i64).saturating_mul(dy_fp as i64);
                    for cx_off in 0..ri {
                        let dx_fp = (ri.saturating_sub(cx_off)).saturating_mul(256).saturating_sub(128);
                        let dist_sq = (dx_fp as i64).saturating_mul(dx_fp as i64).saturating_add(dy_sq);
                        let dist_fp = (dist_sq as u64).isqrt() as i32;

                        let outer_cov = outer_r_fp.saturating_add(128).saturating_sub(dist_fp).clamp(0, 255) as u8;
                        if outer_cov == 0 {
                            continue;
                        }
                        let inner_cov = inner_r_fp.saturating_add(128).saturating_sub(dist_fp).clamp(0, 255) as u8;
                        // For translucent fills, GPU already painted inner_cov pixels; only paint border band!
                        let border_cov = outer_cov.saturating_sub(inner_cov);

                        let pts = [
                            (rect.left().saturating_add(cx_off), rect.top().saturating_add(cy_off)),
                            (rect.right().saturating_sub(1).saturating_sub(cx_off), rect.top().saturating_add(cy_off)),
                            (rect.left().saturating_add(cx_off), rect.bottom().saturating_sub(1).saturating_sub(cy_off)),
                            (rect.right().saturating_sub(1).saturating_sub(cx_off), rect.bottom().saturating_sub(1).saturating_sub(cy_off)),
                        ];
                        if fc.a == 255 && bc.a == 255 {
                            let blended = if inner_cov == 255 {
                                fc565
                            } else if inner_cov == 0 {
                                bc565
                            } else {
                                Rgb565::blend(bc565, fc565, inner_cov)
                            };
                            for (px, py) in pts {
                                if px >= 0 && py >= 0 && px < max_x && py < max_y {
                                    let idx = (py as usize).saturating_mul(stride).saturating_add(px as usize);
                                    if let Some(slot) = self.buffer.get_mut(idx) {
                                        if outer_cov == 255 {
                                            *slot = blended.0;
                                        } else {
                                            *slot = Rgb565::blend(Rgb565(*slot), blended, outer_cov).0;
                                        }
                                    }
                                }
                            }
                        } else if border_cov > 0 {
                            let ba = ((u16::from(bc.a) * u16::from(border_cov) + 127) / 255) as u8;
                            if ba > 0 {
                                for (px, py) in pts {
                                    if px >= 0 && py >= 0 && px < max_x && py < max_y {
                                        let idx = (py as usize).saturating_mul(stride).saturating_add(px as usize);
                                        if let Some(slot) = self.buffer.get_mut(idx) {
                                            *slot = Rgb565::blend(Rgb565(*slot), bc565, ba).0;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Ok(())
            }
            (Some(fc), Some((bw, bc))) => {
                self.fill_rect(rect, fc)?;
                self.draw_border(rect, bw, bc)
            }
            (None, Some((bw, bc))) if r > 0 => {
                // Rounded border-only outline
                let bw32 = u32::from(bw);
                let r32 = u32::from(r);
                let h_span = rect.size.width.saturating_sub(r32.saturating_mul(2));
                let v_span = rect.size.height.saturating_sub(r32.saturating_mul(2));
                if h_span > 0 {
                    self.fill_rect(Rect::new(rect.left().saturating_add(i32::from(r)), rect.top(), h_span, bw32), bc)?;
                    self.fill_rect(Rect::new(rect.left().saturating_add(i32::from(r)), rect.bottom().saturating_sub(i32::from(bw)), h_span, bw32), bc)?;
                }
                if v_span > 0 {
                    self.fill_rect(Rect::new(rect.left(), rect.top().saturating_add(i32::from(r)), bw32, v_span), bc)?;
                    self.fill_rect(Rect::new(rect.right().saturating_sub(i32::from(bw)), rect.top().saturating_add(i32::from(r)), bw32, v_span), bc)?;
                }
                let ri = i32::from(r);
                let outer_r_fp = ri.saturating_mul(256);
                let inner_r_fp = ri.saturating_sub(i32::from(bw)).max(0).saturating_mul(256);
                let bc565 = bc.to_rgb565();
                let stride = self.size.width as usize;
                let max_x = self.size.width as i32;
                let max_y = self.size.height as i32;
                for cy_off in 0..ri {
                    let dy_fp = (ri - cy_off) * 256 - 128;
                    let dy_sq = (dy_fp as i64) * (dy_fp as i64);
                    for cx_off in 0..ri {
                        let dx_fp = (ri - cx_off) * 256 - 128;
                        let dist_fp = (((dx_fp as i64) * (dx_fp as i64) + dy_sq) as u64).isqrt() as i32;
                        let outer_cov = (outer_r_fp + 128 - dist_fp).clamp(0, 255) as u8;
                        let inner_cov = (inner_r_fp + 128 - dist_fp).clamp(0, 255) as u8;
                        let cov = outer_cov.saturating_sub(inner_cov);
                        if cov == 0 {
                            continue;
                        }
                        let ba = ((u16::from(bc.a) * u16::from(cov) + 127) / 255) as u8;
                        if ba == 0 {
                            continue;
                        }
                        let pts = [
                            (rect.left() + cx_off, rect.top() + cy_off),
                            (rect.right() - 1 - cx_off, rect.top() + cy_off),
                            (rect.left() + cx_off, rect.bottom() - 1 - cy_off),
                            (rect.right() - 1 - cx_off, rect.bottom() - 1 - cy_off),
                        ];
                        for (px, py) in pts {
                            if px >= 0 && py >= 0 && px < max_x && py < max_y {
                                let idx = (py as usize) * stride + (px as usize);
                                if let Some(slot) = self.buffer.get_mut(idx) {
                                    *slot = Rgb565::blend(Rgb565(*slot), bc565, ba).0;
                                }
                            }
                        }
                    }
                }
                Ok(())
            }
            (None, Some((bw, bc))) => self.draw_border(rect, bw, bc),
            (None, None) => Ok(()),
        }
    }

    fn draw_circle(
        &mut self,
        center: Point,
        radius: u16,
        fill: Option<Color>,
        border: Option<(u16, Color)>,
    ) -> Result<(), Self::Error> {
        if radius == 0 {
            return Ok(());
        }
        // Smart CPU fast path for tiny dots (e.g. Chart markers with radius <= 3)
        if radius <= 3 && border.is_none() {
            if let Some(fc) = fill.filter(|c| c.a > 0) {
                let r = i32::from(radius);
                let r_sq = r.saturating_mul(r);
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)) <= r_sq {
                            let pt = Point::new(center.x.saturating_add(dx), center.y.saturating_add(dy));
                            if fc.a == 255 {
                                self.draw_pixel(pt, fc)?;
                            } else {
                                self.blend_pixel(pt, fc, fc.a)?;
                            }
                        }
                    }
                }
            }
            return Ok(());
        }
        let fill = fill.filter(|c| c.a > 0);
        let border = border.filter(|&(w, c)| w > 0 && c.a > 0);

        match (fill, border) {
            (Some(fc), None) => self.ops.fill_circle_aa(
                self.buffer,
                self.size.width,
                center,
                radius,
                fc.to_rgb565().0,
                fc.a,
            ),
            (Some(fc), Some((bw, bc))) if bc.a == 255 && fc.a == 255 => {
                self.ops.fill_circle_aa(
                    self.buffer,
                    self.size.width,
                    center,
                    radius,
                    bc.to_rgb565().0,
                    255,
                )?;
                let inner_r = radius.saturating_sub(bw);
                if inner_r > 0 {
                    self.ops.fill_circle_aa(
                        self.buffer,
                        self.size.width,
                        center,
                        inner_r,
                        fc.to_rgb565().0,
                        255,
                    )?;
                }
                Ok(())
            }
            (Some(fc), Some(_)) => self.ops.fill_circle_aa(
                self.buffer,
                self.size.width,
                center,
                radius,
                fc.to_rgb565().0,
                fc.a,
            ),
            (None, Some((_, bc))) => self.ops.fill_circle_aa(
                self.buffer,
                self.size.width,
                center,
                radius,
                bc.to_rgb565().0,
                bc.a,
            ),
            (None, None) => Ok(()),
        }
    }

    fn draw_line(
        &mut self,
        p0: Point,
        p1: Point,
        width: u16,
        color: Color,
    ) -> Result<(), Self::Error> {
        if width == 0 || color.a == 0 {
            return Ok(());
        }
        if self.ops.fill_line_aa(
            self.buffer,
            self.size.width,
            p0,
            p1,
            width,
            color.to_rgb565().0,
            color.a,
        )? {
            return Ok(());
        }
        // Software fallback when Dave2dOps does not implement fill_line_aa
        let dx = p1.x.saturating_sub(p0.x).abs();
        let dy = p1.y.saturating_sub(p0.y).abs();
        let steps = dx.max(dy).max(1);
        for s in 0..=steps {
            let x = p0.x.saturating_add((p1.x.saturating_sub(p0.x).saturating_mul(s)) / steps);
            let y = p0.y.saturating_add((p1.y.saturating_sub(p0.y).saturating_mul(s)) / steps);
            self.draw_pixel(Point::new(x, y), color)?;
        }
        Ok(())
    }

    fn fill_vertical_trapezoid(
        &mut self,
        p0: Point,
        p1: Point,
        bottom_y: i32,
        color: Color,
    ) -> Result<(), Self::Error> {
        if color.a == 0 || p1.x <= p0.x {
            return Ok(());
        }
        if self.ops.fill_trapezoid_aa(
            self.buffer,
            self.size.width,
            p0,
            p1,
            bottom_y,
            color.to_rgb565().0,
            color.a,
        )? {
            return Ok(());
        }
        let dx = p1.x.saturating_sub(p0.x);
        let dy = p1.y.saturating_sub(p0.y);
        for x in p0.x..p1.x {
            let y = p0.y.saturating_add((x.saturating_sub(p0.x).saturating_mul(dy)) / dx);
            let fill_h = bottom_y.saturating_sub(y).max(0) as u32;
            if fill_h > 0 {
                self.fill_rect_alpha(Rect::new(x, y, 1, fill_h), color)?;
            }
        }
        Ok(())
    }

    fn draw_arc_ring(
        &mut self,
        center: Point,
        outer_r: u16,
        inner_r: u16,
        start_permille: u16,
        sweep_permille: u16,
        color: Color,
    ) -> Result<(), Self::Error> {
        if color.a == 0 || sweep_permille == 0 || outer_r <= inner_r {
            return Ok(());
        }
        if self.ops.fill_ring_arc_aa(
            self.buffer,
            self.size.width,
            center,
            outer_r,
            inner_r,
            start_permille,
            sweep_permille,
            color.to_rgb565().0,
            color.a,
        )? {
            return Ok(());
        }
        Ok(())
    }

    fn draw_grayscale_glyph_clipped(
        &mut self,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        let glyph_rect = Rect::new(
            origin.x,
            origin.y,
            u32::from(glyph.width),
            u32::from(glyph.height),
        );
        let visible = glyph_rect.intersect(clip).intersect(bounds);
        if visible.is_empty() || color.a == 0 {
            return Ok(());
        }

        let cw = visible.size.width;
        let ch = visible.size.height;
        let area = (cw as usize).saturating_mul(ch as usize);
        let src_x0 = visible.origin.x.saturating_sub(origin.x).max(0) as u16;
        let src_y0 = visible.origin.y.saturating_sub(origin.y).max(0) as u16;
        let fg = color.to_rgb565();

        // Hardware A8 mask fast path (zero heap, 1 KB stack buffer covers up to 32x32 glyphs)
        if area <= 1024 {
            let mut a8_buf = [0u8; 1024];
            for dy in 0..ch {
                let sy = src_y0.saturating_add(dy as u16);
                let row_off = (dy as usize).saturating_mul(cw as usize);
                for dx in 0..cw {
                    let sx = src_x0.saturating_add(dx as u16);
                    if let Some(slot) = a8_buf.get_mut(row_off.saturating_add(dx as usize)) {
                        *slot = glyph.alpha_at(sx, sy);
                    }
                }
            }
            if let Some(mask) = a8_buf.get(..area)
                && self.ops.blend_a8_mask(
                    self.buffer,
                    self.size.width,
                    visible.origin.x as u32,
                    visible.origin.y as u32,
                    mask,
                    cw,
                    cw,
                    ch,
                    fg.0,
                    color.a,
                )?
            {
                return Ok(());
            }
        }

        // Software fallback when `blend_a8_mask` is not implemented or glyph exceeds 1024 px
        let stride = self.size.width as usize;
        for dy in 0..ch {
            let sy = src_y0.saturating_add(dy as u16);
            let py = (visible.origin.y as usize).saturating_add(dy as usize);
            let row_base = py.saturating_mul(stride);
            for dx in 0..cw {
                let sx = src_x0.saturating_add(dx as u16);
                let cov = glyph.alpha_at(sx, sy);
                if cov == 0 {
                    continue;
                }
                let eff_alpha = ((u16::from(cov).saturating_mul(u16::from(color.a)) + 127) / 255) as u8;
                if eff_alpha == 0 {
                    continue;
                }
                let px = (visible.origin.x as usize).saturating_add(dx as usize);
                if let Some(slot) = self.buffer.get_mut(row_base.saturating_add(px)) {
                    *slot = if eff_alpha == 255 {
                        fg.0
                    } else {
                        Rgb565::blend(Rgb565(*slot), fg, eff_alpha).0
                    };
                }
            }
        }
        Ok(())
    }

    fn draw_text_clipped(
        &mut self,
        pos: Point,
        text: &str,
        font: FontId,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        if color.a == 0 || text.is_empty() {
            return Ok(());
        }
        let bounds = clip.intersect(Rect::from_origin_size(Point::ZERO, self.size));
        if bounds.is_empty() {
            return Ok(());
        }
        let scale = BuiltinFontMeasurer::scale(font) as i32;
        let glyph_w = 8i32.saturating_mul(scale);
        let fg = color.to_rgb565();
        let stride = self.size.width as usize;
        let mut cursor_x = pos.x;

        for ch in text.chars() {
            if cursor_x >= bounds.right() {
                break;
            }
            if cursor_x.saturating_add(glyph_w) > bounds.left() {
                let bitmap = glyph_8x8(ch);
                for (row_idx, &row_bits) in bitmap.iter().enumerate() {
                    if row_bits == 0 {
                        continue;
                    }
                    for sy in 0..scale {
                        let py = pos
                            .y
                            .saturating_add((row_idx as i32).saturating_mul(scale))
                            .saturating_add(sy);
                        if py < bounds.top() || py >= bounds.bottom() {
                            continue;
                        }
                        let row_base = (py as usize).saturating_mul(stride);
                        for col_idx in 0..8usize {
                            if (row_bits & (0x80u8 >> col_idx)) == 0 {
                                continue;
                            }
                            for sx in 0..scale {
                                let px = cursor_x
                                    .saturating_add((col_idx as i32).saturating_mul(scale))
                                    .saturating_add(sx);
                                if px >= bounds.left() && px < bounds.right() {
                                    let idx = row_base.saturating_add(px as usize);
                                    if let Some(slot) = self.buffer.get_mut(idx) {
                                        if color.a == 255 {
                                            *slot = fg.0;
                                        } else {
                                            *slot = Rgb565::blend(Rgb565(*slot), fg, color.a).0;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            cursor_x = cursor_x.saturating_add(glyph_w);
        }
        Ok(())
    }
}
