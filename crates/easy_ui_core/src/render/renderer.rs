//! Rendering backend abstraction `Renderer` (minimal primitives + unified software anti-aliased defaults) and automatic clipping wrapper.

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::render::clip::ClipStack;
use crate::render::font::{BuiltinFontMeasurer, GrayscaleFont, GrayscaleGlyph, glyph_8x8};
use crate::style::{BorderSides, FontId, GradientDir};

/// Unified rendering backend trait.
///
/// Any new backend only needs to implement `viewport`, `draw_pixel`, and `fill_rect` to run the entire UI;
/// overriding `blend_pixel` automatically enables anti-aliased rounded corners, circles, and fonts;
/// if the underlying target supports GPU (`wgpu`) or hardware 2D acceleration (e.g., DMA2D), high-level primitives can be overridden as needed.
pub trait Renderer {
    /// Rendering error type (infallible backends can use `core::convert::Infallible`).
    type Error;

    /// Returns the canvas viewport size.
    #[must_use]
    fn viewport(&self) -> Size;

    /// Returns the active rasterization clip bounds (defaults to the full viewport).
    ///
    /// Used by default shape and text primitives to cull off-band or off-dirty-rect
    /// draw calls before entering per-pixel loops.
    #[must_use]
    #[inline]
    fn clip_bounds(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.viewport())
    }

    /// Draws a single pixel (safely ignored if out of bounds, never panics).
    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error>;

    /// Blends a single pixel with alpha coverage (`0..=255`) (base primitive for anti-aliasing).
    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha >= 128 {
            self.draw_pixel(pos, color)
        } else {
            Ok(())
        }
    }

    /// Fills a solid rectangle.
    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error>;

    /// Draws a hollow rectangle border.
    fn draw_border(&mut self, rect: Rect, width: u16, color: Color) -> Result<(), Self::Error> {
        let bw = u32::from(width);
        if bw == 0 || rect.is_empty() {
            return Ok(());
        }
        let top_h = bw.min(rect.size.height);
        let side_w = bw.min(rect.size.width);

        self.fill_rect(Rect::new(rect.left(), rect.top(), rect.size.width, top_h), color)?;
        let bottom_y = rect.bottom().saturating_sub(top_h as i32);
        self.fill_rect(Rect::new(rect.left(), bottom_y, rect.size.width, top_h), color)?;
        let inner_h = rect.size.height.saturating_sub(top_h.saturating_mul(2));
        if inner_h > 0 {
            let mid_y = rect.top().saturating_add(top_h as i32);
            self.fill_rect(Rect::new(rect.left(), mid_y, side_w, inner_h), color)?;
            let right_x = rect.right().saturating_sub(side_w as i32);
            self.fill_rect(Rect::new(right_x, mid_y, side_w, inner_h), color)?;
        }
        Ok(())
    }

    /// Draws individual sides of a rectangle border selected by [`BorderSides`].
    fn draw_border_sides(
        &mut self,
        rect: Rect,
        width: u16,
        color: Color,
        sides: BorderSides,
    ) -> Result<(), Self::Error> {
        let bw = u32::from(width);
        if bw == 0 || rect.is_empty() || sides.is_empty() {
            return Ok(());
        }
        if sides.is_all() {
            return self.draw_border(rect, width, color);
        }
        let top_h = bw.min(rect.size.height);
        let side_w = bw.min(rect.size.width);

        let has_top = sides.contains(BorderSides::TOP);
        let has_bottom = sides.contains(BorderSides::BOTTOM);
        if has_top {
            self.fill_rect(Rect::new(rect.left(), rect.top(), rect.size.width, top_h), color)?;
        }
        if has_bottom {
            let bottom_y = rect.bottom().saturating_sub(top_h as i32);
            self.fill_rect(Rect::new(rect.left(), bottom_y, rect.size.width, top_h), color)?;
        }
        let top_inset = if has_top { top_h } else { 0 };
        let bottom_inset = if has_bottom { top_h } else { 0 };
        let inner_h = rect
            .size
            .height
            .saturating_sub(top_inset.saturating_add(bottom_inset));
        if inner_h > 0 {
            let mid_y = rect.top().saturating_add(top_inset as i32);
            if sides.contains(BorderSides::LEFT) {
                self.fill_rect(Rect::new(rect.left(), mid_y, side_w, inner_h), color)?;
            }
            if sides.contains(BorderSides::RIGHT) {
                let right_x = rect.right().saturating_sub(side_w as i32);
                self.fill_rect(Rect::new(right_x, mid_y, side_w, inner_h), color)?;
            }
        }
        Ok(())
    }

    /// Draws an anti-aliased rounded rectangle filled with a pure-integer two-stop linear gradient.
    fn draw_gradient_rounded_rect(
        &mut self,
        rect: Rect,
        radius: u16,
        start: Color,
        end: Color,
        dir: GradientDir,
        border: Option<(u16, Color)>,
    ) -> Result<(), Self::Error> {
        let visible = rect.intersect(self.clip_bounds());
        if rect.is_empty() || visible.is_empty() {
            return Ok(());
        }
        let max_r = (rect.size.width.min(rect.size.height) / 2) as u16;
        let r = radius.min(max_r);
        let r_i32 = i32::from(r);

        match dir {
            GradientDir::Vertical => {
                let span = rect.size.height.saturating_sub(1).max(1);
                let top_corner_end = rect.top().saturating_add(r_i32);
                let bot_corner_start = rect.bottom().saturating_sub(r_i32);
                let mid_x_start = rect.left().saturating_add(r_i32);
                let mid_x_end = rect.right().saturating_sub(r_i32);
                let vis_mid_l = mid_x_start.max(visible.left());
                let vis_mid_r = mid_x_end.min(visible.right());

                for y in visible.top()..visible.bottom() {
                    let t = ((y.saturating_sub(rect.top()) as u32)
                        .saturating_mul(255)
                        / span) as u8;
                    let row_col = Color::blend(start, end, t);

                    if r == 0 || (y >= top_corner_end && y < bot_corner_start) {
                        self.fill_rect(Rect::new(visible.left(), y, visible.size.width, 1), row_col)?;
                    } else {
                        if vis_mid_r > vis_mid_l {
                            self.fill_rect(
                                Rect::new(vis_mid_l, y, (vis_mid_r - vis_mid_l) as u32, 1),
                                row_col,
                            )?;
                        }
                        let dy = if y < top_corner_end {
                            y.saturating_sub(rect.top())
                        } else {
                            rect.bottom().saturating_sub(1).saturating_sub(y)
                        };
                        for dx in 0..r_i32 {
                            let alpha = corner_alpha_only(dx, dy, r_i32);
                            if alpha == 0 {
                                continue;
                            }
                            let lx = rect.left().saturating_add(dx);
                            if lx >= visible.left() && lx < visible.right() {
                                self.blend_pixel(Point::new(lx, y), row_col, alpha)?;
                            }
                            let rx = rect.right().saturating_sub(1).saturating_sub(dx);
                            if rx >= visible.left() && rx < visible.right() {
                                self.blend_pixel(Point::new(rx, y), row_col, alpha)?;
                            }
                        }
                    }
                }
            }
            GradientDir::Horizontal => {
                let span = rect.size.width.saturating_sub(1).max(1);
                let left_corner_end = rect.left().saturating_add(r_i32);
                let right_corner_start = rect.right().saturating_sub(r_i32);
                let mid_y_start = rect.top().saturating_add(r_i32);
                let mid_y_end = rect.bottom().saturating_sub(r_i32);
                let vis_mid_t = mid_y_start.max(visible.top());
                let vis_mid_b = mid_y_end.min(visible.bottom());

                for x in visible.left()..visible.right() {
                    let t = ((x.saturating_sub(rect.left()) as u32)
                        .saturating_mul(255)
                        / span) as u8;
                    let col_col = Color::blend(start, end, t);

                    if r == 0 || (x >= left_corner_end && x < right_corner_start) {
                        self.fill_rect(Rect::new(x, visible.top(), 1, visible.size.height), col_col)?;
                    } else {
                        if vis_mid_b > vis_mid_t {
                            self.fill_rect(
                                Rect::new(x, vis_mid_t, 1, (vis_mid_b - vis_mid_t) as u32),
                                col_col,
                            )?;
                        }
                        let dx = if x < left_corner_end {
                            x.saturating_sub(rect.left())
                        } else {
                            rect.right().saturating_sub(1).saturating_sub(x)
                        };
                        for dy in 0..r_i32 {
                            let alpha = corner_alpha_only(dx, dy, r_i32);
                            if alpha == 0 {
                                continue;
                            }
                            let ty = rect.top().saturating_add(dy);
                            if ty >= visible.top() && ty < visible.bottom() {
                                self.blend_pixel(Point::new(x, ty), col_col, alpha)?;
                            }
                            let by = rect.bottom().saturating_sub(1).saturating_sub(dy);
                            if by >= visible.top() && by < visible.bottom() {
                                self.blend_pixel(Point::new(x, by), col_col, alpha)?;
                            }
                        }
                    }
                }
            }
        }

        if let Some((bw, bc)) = border
            && bw > 0
        {
            self.draw_rounded_rect(rect, radius, None, Some((bw, bc)))?;
        }
        Ok(())
    }

    /// Draws an anti-aliased rounded rectangle (256-level pure integer SDF + single-pass compositing, zero color bleeding, zero floats).
    fn draw_rounded_rect(
        &mut self,
        rect: Rect,
        radius: u16,
        fill: Option<Color>,
        border: Option<(u16, Color)>,
    ) -> Result<(), Self::Error> {
        if rect.is_empty() || rect.intersect(self.clip_bounds()).is_empty() {
            return Ok(());
        }
        let max_r = (rect.size.width.min(rect.size.height) / 2) as u16;
        let r = radius.min(max_r);

        if r == 0 {
            if let Some(bg) = fill {
                self.fill_rect(rect, bg)?;
            }
            if let Some((bw, bc)) = border {
                self.draw_border(rect, bw, bc)?;
            }
            return Ok(());
        }

        let r_i32 = i32::from(r);
        let bw = border.map_or(0u16, |(w, _)| w);
        let border_color = border.and_then(|(w, c)| if w > 0 { Some(c) } else { None });
        let bw_i32 = i32::from(bw);
        let inner_r = r_i32.saturating_sub(bw_i32).max(0);

        // 1. Center body and four straight edges (non-overlapping to prevent double-pass blending)
        let mid_w = rect.size.width.saturating_sub(u32::from(r).saturating_mul(2));
        let mid_h = rect.size.height.saturating_sub(u32::from(r).saturating_mul(2));

        if let Some(bg) = fill {
            // Center rectangle (excluding left/right border widths)
            let inner_mid_w = rect.size.width.saturating_sub(u32::from(bw).saturating_mul(2));
            if mid_h > 0 && inner_mid_w > 0 {
                self.fill_rect(
                    Rect::new(
                        rect.left().saturating_add(bw_i32),
                        rect.top().saturating_add(r_i32),
                        inner_mid_w,
                        mid_h,
                    ),
                    bg,
                )?;
            }
            // Inner fill for top/bottom straight caps (excluding top/bottom border widths)
            let cap_fill_h = u32::from(r).saturating_sub(u32::from(bw));
            if mid_w > 0 && cap_fill_h > 0 {
                let x = rect.left().saturating_add(r_i32);
                self.fill_rect(
                    Rect::new(x, rect.top().saturating_add(bw_i32), mid_w, cap_fill_h),
                    bg,
                )?;
                self.fill_rect(
                    Rect::new(x, rect.bottom().saturating_sub(r_i32), mid_w, cap_fill_h),
                    bg,
                )?;
            }
        }

        if let Some(bc) = border_color {
            if mid_w > 0 {
                let x = rect.left().saturating_add(r_i32);
                self.fill_rect(Rect::new(x, rect.top(), mid_w, u32::from(bw)), bc)?;
                self.fill_rect(
                    Rect::new(x, rect.bottom().saturating_sub(bw_i32), mid_w, u32::from(bw)),
                    bc,
                )?;
            }
            if mid_h > 0 {
                let y = rect.top().saturating_add(r_i32);
                self.fill_rect(Rect::new(rect.left(), y, u32::from(bw), mid_h), bc)?;
                self.fill_rect(
                    Rect::new(rect.right().saturating_sub(bw_i32), y, u32::from(bw), mid_h),
                    bc,
                )?;
            }
        }

        // 2. Four rounded corner regions (45-degree diagonal symmetry: 1 calculation reused for 8 pixels, bit-identical quality at half the compute)
        #[cfg(not(feature = "fast-shapes"))]
        {
            for dy in 0..r_i32 {
                for dx in dy..r_i32 {
                    let dist = corner_sdf_dist_fp(dx, dy, r_i32);
                    let outer_alpha = sdf_coverage(dist, r_i32);
                    if outer_alpha == 0 {
                        continue;
                    }

                    let (fg, alpha) = match (fill, border_color) {
                        (Some(bg), Some(bc)) => {
                            let inner_alpha = sdf_coverage(dist, inner_r);
                            (Color::blend(bc, bg, inner_alpha), outer_alpha)
                        }
                        (Some(bg), None) => (bg, outer_alpha),
                        (None, Some(bc)) => {
                            let inner_alpha = sdf_coverage(dist, inner_r);
                            (bc, outer_alpha.saturating_sub(inner_alpha))
                        }
                        (None, None) => continue,
                    };

                    if alpha == 0 {
                        continue;
                    }

                    plot_4_corners_blend(self, rect, dx, dy, fg, alpha)?;
                    if dx != dy {
                        plot_4_corners_blend(self, rect, dy, dx, fg, alpha)?;
                    }
                }
            }
        }
        #[cfg(feature = "fast-shapes")]
        {
            // Fast integer mode: zero isqrt, zero blending; ideal for low-clock MCUs and 1-bit monochrome displays
            let r_sq = (i64::from(r_i32) * 2).pow(2);
            let inner_sq = (i64::from(inner_r) * 2).pow(2);
            for dy in 0..r_i32 {
                let py = i64::from(r_i32.saturating_sub(dy)) * 2 - 1;
                let py_sq = py * py;
                for dx in dy..r_i32 {
                    let px = i64::from(r_i32.saturating_sub(dx)) * 2 - 1;
                    let d_sq = px * px + py_sq;
                    if d_sq > r_sq {
                        continue;
                    }
                    let color = match (fill, border_color) {
                        (Some(bg), Some(bc)) => {
                            if d_sq <= inner_sq { bg } else { bc }
                        }
                        (Some(bg), None) => bg,
                        (None, Some(bc)) => {
                            if d_sq <= inner_sq {
                                continue;
                            }
                            bc
                        }
                        (None, None) => continue,
                    };
                    plot_4_corners_solid(self, rect, dx, dy, color)?;
                    if dx != dy {
                        plot_4_corners_solid(self, rect, dy, dx, color)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Draws an anti-aliased circle (256-level pure integer SDF + octant symmetry by default; zero-sqrt fast mode with `fast-shapes`).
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
        let r = i32::from(radius);
        let bbox = Rect::new(
            center.x.saturating_sub(r),
            center.y.saturating_sub(r),
            u32::from(radius).saturating_mul(2),
            u32::from(radius).saturating_mul(2),
        );
        if bbox.intersect(self.clip_bounds()).is_empty() {
            return Ok(());
        }
        let bw = border.map_or(0u16, |(w, _)| w);
        let border_color = border.and_then(|(w, c)| if w > 0 { Some(c) } else { None });
        let inner_r = r.saturating_sub(i32::from(bw)).max(0);

        // Narrow-band SDF + solid horizontal scanline fill:
        // Interior opaque pixels use `fill_rect` spans (zero isqrt, zero blend_pixel, triggers 8-px burst fills),
        // while the 1-2px AA/border edge uses exact 256-level SDF (bit-identical to per-pixel SDF).
        #[cfg(not(feature = "fast-shapes"))]
        {
            let solid_r = if border_color.is_some() { inner_r } else { r };
            let solid_lim = (i64::from(solid_r) * 256 - 127).max(0);
            let solid_lim_sq = solid_lim * solid_lim;
            let outer_lim = i64::from(r) * 256 + 128;
            let outer_lim_sq = outer_lim * outer_lim;
            let hollow_lim = (i64::from(inner_r) * 256 - 128).max(0);
            let hollow_lim_sq = hollow_lim * hollow_lim;

            for dy in 0..r {
                let py = i64::from(dy) * 256 + 128;
                let py_sq = py * py;
                if py_sq >= outer_lim_sq {
                    break;
                }

                // 1. Fast solid horizontal span for opaque circle interior
                let start_dx = if let Some(bg) = fill {
                    if solid_r > 0 && py_sq <= solid_lim_sq {
                        let max_px = ((solid_lim_sq - py_sq) as u64).isqrt() as i64;
                        if max_px >= 128 {
                            let span = (((max_px - 128) / 256) + 1) as i32;
                            let span_w = (span as u32).saturating_mul(2);
                            let x0 = center.x.saturating_sub(span);
                            self.fill_rect(Rect::new(x0, center.y.saturating_add(dy), span_w, 1), bg)?;
                            self.fill_rect(
                                Rect::new(
                                    x0,
                                    center.y.saturating_sub(1).saturating_sub(dy),
                                    span_w,
                                    1,
                                ),
                                bg,
                            )?;
                            span
                        } else {
                            0
                        }
                    } else {
                        0
                    }
                } else if inner_r > 0 && py_sq < hollow_lim_sq {
                    // Hollow ring: skip completely empty interior
                    let min_px = ((hollow_lim_sq - py_sq) as u64).isqrt() as i64;
                    if min_px > 128 {
                        ((min_px - 128) / 256) as i32
                    } else {
                        0
                    }
                } else {
                    0
                };

                // 2. Narrow AA / border band only
                for dx in start_dx..r {
                    let px = i64::from(dx) * 256 + 128;
                    let dist_sq = px * px + py_sq;
                    if dist_sq >= outer_lim_sq {
                        break;
                    }
                    let dist = (dist_sq as u64).isqrt() as i32;
                    let outer_alpha = sdf_coverage(dist, r);
                    if outer_alpha == 0 {
                        continue;
                    }

                    let (fg, alpha) = match (fill, border_color) {
                        (Some(bg), Some(bc)) => {
                            let inner_alpha = sdf_coverage(dist, inner_r);
                            (Color::blend(bc, bg, inner_alpha), outer_alpha)
                        }
                        (Some(bg), None) => (bg, outer_alpha),
                        (None, Some(bc)) => {
                            let inner_alpha = sdf_coverage(dist, inner_r);
                            (bc, outer_alpha.saturating_sub(inner_alpha))
                        }
                        (None, None) => continue,
                    };

                    if alpha > 0 {
                        plot_4_quadrants_blend(self, center, dx, dy, fg, alpha)?;
                    }
                }
            }
        }
        #[cfg(feature = "fast-shapes")]
        {
            let r_sq = (i64::from(r) * 2).pow(2);
            let inner_sq = (i64::from(inner_r) * 2).pow(2);
            for dy in 0..r {
                let py = i64::from(dy) * 2 + 1;
                let py_sq = py * py;
                for dx in dy..r {
                    let px = i64::from(dx) * 2 + 1;
                    let d_sq = px * px + py_sq;
                    if d_sq > r_sq {
                        continue;
                    }
                    let color = match (fill, border_color) {
                        (Some(bg), Some(bc)) => {
                            if d_sq <= inner_sq { bg } else { bc }
                        }
                        (Some(bg), None) => bg,
                        (None, Some(bc)) => {
                            if d_sq <= inner_sq {
                                continue;
                            }
                            bc
                        }
                        (None, None) => continue,
                    };
                    plot_4_quadrants_solid(self, center, dx, dy, color)?;
                    if dx != dy {
                        plot_4_quadrants_solid(self, center, dy, dx, color)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Fills a rectangle supporting the color's alpha channel (uses fast `fill_rect` when opaque, per-pixel `blend_pixel` when translucent).
    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let a = color.alpha();
        if a == 0 || rect.is_empty() {
            return Ok(());
        }
        if a == 255 {
            return self.fill_rect(rect, color);
        }
        let clipped = rect.intersect(self.clip_bounds());
        if clipped.is_empty() {
            return Ok(());
        }
        for y in clipped.top()..clipped.bottom() {
            for x in clipped.left()..clipped.right() {
                self.blend_pixel(Point::new(x, y), color, a)?;
            }
        }
        Ok(())
    }

    /// Draws a 256-level anti-aliased line segment (narrow-band fixed-point SDF with zero inner-loop division;
    /// uses pure integer Bresenham when `fast-shapes` is enabled).
    fn draw_line(
        &mut self,
        p0: Point,
        p1: Point,
        width: u16,
        color: Color,
    ) -> Result<(), Self::Error> {
        let color_alpha = color.alpha();
        if width == 0 || color_alpha == 0 {
            return Ok(());
        }
        let pad = i32::from(width).saturating_add(2);
        let lmin_x = p0.x.min(p1.x).saturating_sub(pad);
        let lmax_x = p0.x.max(p1.x).saturating_add(pad);
        let lmin_y = p0.y.min(p1.y).saturating_sub(pad);
        let lmax_y = p0.y.max(p1.y).saturating_add(pad);
        let clip = self.clip_bounds();
        if lmax_x < clip.left()
            || lmin_x >= clip.right()
            || lmax_y < clip.top()
            || lmin_y >= clip.bottom()
        {
            return Ok(());
        }

        #[cfg(feature = "fast-shapes")]
        {
            // Ultra-fast integer Bresenham line (zero division, zero isqrt, zero blending)
            let mut x0 = p0.x;
            let mut y0 = p0.y;
            let x1 = p1.x;
            let y1 = p1.y;
            let dx = (x1.saturating_sub(x0)).abs();
            let sx: i32 = if x0 < x1 { 1 } else { -1 };
            let dy = -(y1.saturating_sub(y0)).abs();
            let sy: i32 = if y0 < y1 { 1 } else { -1 };
            let mut err = dx.saturating_add(dy);
            let w = u32::from(width);
            let half = (w / 2) as i32;

            loop {
                if w == 1 {
                    if color_alpha == 255 {
                        self.draw_pixel(Point::new(x0, y0), color)?;
                    } else {
                        self.blend_pixel(Point::new(x0, y0), color, color_alpha)?;
                    }
                } else {
                    let stamp = Rect::new(x0.saturating_sub(half), y0.saturating_sub(half), w, w);
                    if color_alpha == 255 {
                        self.fill_rect(stamp, color)?;
                    } else {
                        self.fill_rect_alpha(stamp, color)?;
                    }
                }
                if x0 == x1 && y0 == y1 {
                    break;
                }
                let e2 = err.saturating_mul(2);
                if e2 >= dy {
                    if x0 == x1 {
                        break;
                    }
                    err = err.saturating_add(dy);
                    x0 = x0.saturating_add(sx);
                }
                if e2 <= dx {
                    if y0 == y1 {
                        break;
                    }
                    err = err.saturating_add(dx);
                    y0 = y0.saturating_add(sy);
                }
            }
            return Ok(());
        }

        #[cfg(not(feature = "fast-shapes"))]
        {
            let dx = i64::from(p1.x) - i64::from(p0.x);
            let dy = i64::from(p1.y) - i64::from(p0.y);
            let len_sq = dx * dx + dy * dy;
            let radius_fp = i32::from(width).saturating_mul(128);
            let pad = i32::from(width.div_ceil(2)).saturating_add(2);

            if len_sq == 0 {
                return self.draw_circle(p0, width.div_ceil(2).max(1), Some(color), None);
            }

            // Precompute reciprocal segment length once per line (zero division inside the pixel loop)
            let len_fp = ((len_sq as u64) << 16).isqrt().max(1) as i64;
            let recip = ((1i64 << 30) + len_fp / 2) / len_fp;
            let max_dist_fp = radius_fp.saturating_add(128);

            let mut plot_sdf = |x: i32, y: i32| -> Result<(), Self::Error> {
                let apx = i64::from(x) - i64::from(p0.x);
                let apy = i64::from(y) - i64::from(p0.y);
                let dot = apx * dx + apy * dy;

                let dist_fp = if dot <= 0 {
                    let d2 = (apx * apx + apy * apy) as u64;
                    ((d2 << 16).isqrt()) as i32
                } else if dot >= len_sq {
                    let bpx = i64::from(x) - i64::from(p1.x);
                    let bpy = i64::from(y) - i64::from(p1.y);
                    let d2 = (bpx * bpx + bpy * bpy) as u64;
                    ((d2 << 16).isqrt()) as i32
                } else {
                    let cross = (apx * dy - apy * dx).abs();
                    ((cross * recip) >> 14) as i32
                };

                if dist_fp < max_dist_fp {
                    let cov = 128i32.saturating_sub(dist_fp.saturating_sub(radius_fp));
                    if cov > 0 {
                        let shape_alpha = cov.min(255) as u8;
                        let final_alpha = mul_alpha(shape_alpha, color_alpha);
                        if final_alpha > 0 {
                            self.blend_pixel(Point::new(x, y), color, final_alpha)?;
                        }
                    }
                }
                Ok(())
            };

            let min_x = p0.x.min(p1.x);
            let max_x = p0.x.max(p1.x);
            let min_y = p0.y.min(p1.y);
            let max_y = p0.y.max(p1.y);

            // Narrow-band scan along major axis (~6px perpendicular band instead of full bounding box)
            if dx.abs() >= dy.abs() {
                let band_pad = pad.saturating_add(1);
                for x in min_x.saturating_sub(pad)..=max_x.saturating_add(pad) {
                    let yc = (i64::from(p0.y) + ((i64::from(x) - i64::from(p0.x)) * dy) / dx)
                        .clamp(i64::from(min_y), i64::from(max_y)) as i32;
                    for y in yc.saturating_sub(band_pad)..=yc.saturating_add(band_pad) {
                        plot_sdf(x, y)?;
                    }
                }
            } else {
                let band_pad = pad.saturating_add(1);
                for y in min_y.saturating_sub(pad)..=max_y.saturating_add(pad) {
                    let xc = (i64::from(p0.x) + ((i64::from(y) - i64::from(p0.y)) * dx) / dy)
                        .clamp(i64::from(min_x), i64::from(max_x)) as i32;
                    for x in xc.saturating_sub(band_pad)..=xc.saturating_add(band_pad) {
                        plot_sdf(x, y)?;
                    }
                }
            }
            Ok(())
        }
    }

    /// Draws a 4-bit anti-aliased grayscale glyph (byte-at-a-time nibble unpacking, skipping zero pairs
    /// and fast-pathing opaque core pixels to `draw_pixel`).
    fn draw_grayscale_glyph(
        &mut self,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        color: Color,
    ) -> Result<(), Self::Error> {
        let color_alpha = color.alpha();
        let w = usize::from(glyph.width);
        let h = usize::from(glyph.height);
        if color_alpha == 0 || w == 0 || h == 0 {
            return Ok(());
        }
        let glyph_rect = Rect::new(origin.x, origin.y, u32::from(glyph.width), u32::from(glyph.height));
        if glyph_rect.intersect(self.clip_bounds()).is_empty() {
            return Ok(());
        }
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
            let hi = (byte >> 4) & 0x0F;
            if hi != 0 {
                let pt = Point::new(
                    origin.x.saturating_add(x as i32),
                    origin.y.saturating_add(y as i32),
                );
                let alpha = mul_alpha(hi.saturating_mul(17), color_alpha);
                if alpha == 255 {
                    self.draw_pixel(pt, color)?;
                } else if alpha > 0 {
                    self.blend_pixel(pt, color, alpha)?;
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
            let lo = byte & 0x0F;
            if lo != 0 {
                let pt = Point::new(
                    origin.x.saturating_add(x as i32),
                    origin.y.saturating_add(y as i32),
                );
                let alpha = mul_alpha(lo.saturating_mul(17), color_alpha);
                if alpha == 255 {
                    self.draw_pixel(pt, color)?;
                } else if alpha > 0 {
                    self.blend_pixel(pt, color, alpha)?;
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
        Ok(())
    }

    /// Draws text using a 4-bit anti-aliased font (zero-copy).
    fn draw_grayscale_text<F: GrayscaleFont>(
        &mut self,
        origin: Point,
        text: &str,
        font: &F,
        color: Color,
    ) -> Result<(), Self::Error> {
        let mut cursor_x = origin.x;
        for ch in text.chars() {
            if let Some(g) = font.glyph(ch) {
                self.draw_grayscale_glyph(Point::new(cursor_x, origin.y), g, color)?;
                cursor_x = cursor_x.saturating_add(i32::from(g.advance_x));
            }
        }
        Ok(())
    }

    /// Draws a 4-bit anti-aliased grayscale glyph clipped to `clip`.
    ///
    /// Framebuffer backends can override this to blit directly into pixel rows without per-pixel
    /// clip checks or color conversions.
    fn draw_grayscale_glyph_clipped(
        &mut self,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        let color_alpha = color.alpha();
        let w = usize::from(glyph.width);
        let h = usize::from(glyph.height);
        if color_alpha == 0 || w == 0 || h == 0 {
            return Ok(());
        }
        let glyph_rect = Rect::new(
            origin.x,
            origin.y,
            u32::from(glyph.width),
            u32::from(glyph.height),
        );
        if glyph_rect.intersect(clip).is_empty() {
            return Ok(());
        }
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
            let hi = (byte >> 4) & 0x0F;
            if hi != 0 {
                let pt = Point::new(
                    origin.x.saturating_add(x as i32),
                    origin.y.saturating_add(y as i32),
                );
                if clip.contains(pt) {
                    let alpha = mul_alpha(hi.saturating_mul(17), color_alpha);
                    if alpha == 255 {
                        self.draw_pixel(pt, color)?;
                    } else if alpha > 0 {
                        self.blend_pixel(pt, color, alpha)?;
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
            let lo = byte & 0x0F;
            if lo != 0 {
                let pt = Point::new(
                    origin.x.saturating_add(x as i32),
                    origin.y.saturating_add(y as i32),
                );
                if clip.contains(pt) {
                    let alpha = mul_alpha(lo.saturating_mul(17), color_alpha);
                    if alpha == 255 {
                        self.draw_pixel(pt, color)?;
                    } else if alpha > 0 {
                        self.blend_pixel(pt, color, alpha)?;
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
        Ok(())
    }

    /// Draws a single line of built-in 8x8 bitmap text clipped to `clip`.
    ///
    /// Framebuffer backends can override this for direct row-buffer writes without per-pixel
    /// clip checks or color conversions.
    fn draw_text_clipped(
        &mut self,
        origin: Point,
        text: &str,
        font: FontId,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        let scale = BuiltinFontMeasurer::scale(font) as i32;
        let line_h = 8i32.saturating_mul(scale);
        if origin.y >= clip.bottom() || origin.y.saturating_add(line_h) <= clip.top() {
            return Ok(());
        }
        if scale == 1 {
            let mut cursor_x = origin.x;
            for ch in text.chars() {
                if cursor_x >= clip.right() {
                    break;
                }
                if cursor_x.saturating_add(8) > clip.left() {
                    let bitmap = glyph_8x8(ch);
                    for (row_idx, &row_bits) in bitmap.iter().enumerate() {
                        if row_bits == 0 {
                            continue;
                        }
                        let py = origin.y.saturating_add(row_idx as i32);
                        if py < clip.top() || py >= clip.bottom() {
                            continue;
                        }
                        for col_idx in 0..8i32 {
                            if (row_bits & (0x80 >> col_idx)) != 0 {
                                let px = cursor_x.saturating_add(col_idx);
                                if px >= clip.left() && px < clip.right() {
                                    self.draw_pixel(Point::new(px, py), color)?;
                                }
                            }
                        }
                    }
                }
                cursor_x = cursor_x.saturating_add(8);
            }
            Ok(())
        } else {
            // 2x scaling with clip bounds check on each cell
            let step_x = line_h;
            let mut cursor_x = origin.x;
            for ch in text.chars() {
                if cursor_x >= clip.right() {
                    break;
                }
                if cursor_x.saturating_add(step_x) > clip.left() {
                    let bitmap = glyph_8x8(ch);
                    for (r, &row_bits) in bitmap.iter().enumerate() {
                        if row_bits == 0 {
                            continue;
                        }
                        let base_y = origin.y.saturating_add((r as i32).saturating_mul(scale));
                        for c in 0..8i32 {
                            if (row_bits & (0x80 >> c)) != 0 {
                                let cell = Rect::new(
                                    cursor_x.saturating_add(c.saturating_mul(scale)),
                                    base_y,
                                    scale as u32,
                                    scale as u32,
                                )
                                .intersect(clip);
                                if !cell.is_empty() {
                                    self.fill_rect(cell, color)?;
                                }
                            }
                        }
                    }
                }
                cursor_x = cursor_x.saturating_add(step_x);
            }
            Ok(())
        }
    }

    /// Draws a single line of text (the built-in 8x8 font automatically enables diagonal edge anti-aliasing at 2x scale).
    fn draw_text(
        &mut self,
        origin: Point,
        text: &str,
        font: FontId,
        color: Color,
    ) -> Result<(), Self::Error> {
        let scale = BuiltinFontMeasurer::scale(font) as i32;
        let line_h = 8i32.saturating_mul(scale);
        let clip = self.clip_bounds();
        if origin.y >= clip.bottom() || origin.y.saturating_add(line_h) <= clip.top() {
            return Ok(());
        }
        let step_x = line_h;
        let mut cursor_x = origin.x;

        for ch in text.chars() {
            let bitmap = glyph_8x8(ch);
            if scale == 1 {
                for (row_idx, &row_bits) in bitmap.iter().enumerate() {
                    if row_bits == 0 {
                        continue;
                    }
                    let py = origin.y.saturating_add(row_idx as i32);
                    for col_idx in 0..8i32 {
                        if (row_bits & (0x80 >> col_idx)) != 0 {
                            self.draw_pixel(Point::new(cursor_x.saturating_add(col_idx), py), color)?;
                        }
                    }
                }
            } else {
                // 2x scaling anti-aliased smoothing: fill diagonal jagged corners with translucent pixels
                let bit_at = |r: i32, c: i32| -> bool {
                    if !(0..8).contains(&r) || !(0..8).contains(&c) {
                        return false;
                    }
                    bitmap
                        .get(r as usize)
                        .is_some_and(|&bits| (bits & (0x80 >> c)) != 0)
                };

                for r in 0..8i32 {
                    for c in 0..8i32 {
                        let base_x = cursor_x.saturating_add(c.saturating_mul(scale));
                        let base_y = origin.y.saturating_add(r.saturating_mul(scale));
                        if bit_at(r, c) {
                            self.fill_rect(
                                Rect::new(base_x, base_y, scale as u32, scale as u32),
                                color,
                            )?;
                        } else {
                            // Detect diagonal corner connections across 4 quadrants and smooth stair-stepping with translucent pixels
                            let up = bit_at(r - 1, c);
                            let down = bit_at(r + 1, c);
                            let left = bit_at(r, c - 1);
                            let right = bit_at(r, c + 1);
                            if up && left {
                                self.blend_pixel(Point::new(base_x, base_y), color, 110)?;
                            }
                            if up && right {
                                self.blend_pixel(
                                    Point::new(base_x.saturating_add(scale - 1), base_y),
                                    color,
                                    110,
                                )?;
                            }
                            if down && left {
                                self.blend_pixel(
                                    Point::new(base_x, base_y.saturating_add(scale - 1)),
                                    color,
                                    110,
                                )?;
                            }
                            if down && right {
                                self.blend_pixel(
                                    Point::new(
                                        base_x.saturating_add(scale - 1),
                                        base_y.saturating_add(scale - 1),
                                    ),
                                    color,
                                    110,
                                )?;
                            }
                        }
                    }
                }
            }
            cursor_x = cursor_x.saturating_add(step_x);
        }
        Ok(())
    }
}

#[inline]
const fn mul_alpha(a: u8, b: u8) -> u8 {
    if b == 255 {
        a
    } else if a == 255 {
        b
    } else {
        ((a as u16 * b as u16 + 127) / 255) as u8
    }
}

#[cfg(not(feature = "fast-shapes"))]
#[inline]
fn plot_4_corners_blend<R: Renderer + ?Sized>(
    r: &mut R,
    rect: Rect,
    dx: i32,
    dy: i32,
    fg: Color,
    alpha: u8,
) -> Result<(), R::Error> {
    let lx = rect.left().saturating_add(dx);
    let rx = rect.right().saturating_sub(1).saturating_sub(dx);
    let ty = rect.top().saturating_add(dy);
    let by = rect.bottom().saturating_sub(1).saturating_sub(dy);
    r.blend_pixel(Point::new(lx, ty), fg, alpha)?;
    r.blend_pixel(Point::new(rx, ty), fg, alpha)?;
    r.blend_pixel(Point::new(lx, by), fg, alpha)?;
    r.blend_pixel(Point::new(rx, by), fg, alpha)
}

#[cfg(feature = "fast-shapes")]
#[inline]
fn plot_4_corners_solid<R: Renderer + ?Sized>(
    r: &mut R,
    rect: Rect,
    dx: i32,
    dy: i32,
    color: Color,
) -> Result<(), R::Error> {
    let lx = rect.left().saturating_add(dx);
    let rx = rect.right().saturating_sub(1).saturating_sub(dx);
    let ty = rect.top().saturating_add(dy);
    let by = rect.bottom().saturating_sub(1).saturating_sub(dy);
    r.draw_pixel(Point::new(lx, ty), color)?;
    r.draw_pixel(Point::new(rx, ty), color)?;
    r.draw_pixel(Point::new(lx, by), color)?;
    r.draw_pixel(Point::new(rx, by), color)
}

#[cfg(not(feature = "fast-shapes"))]
#[inline]
fn plot_4_quadrants_blend<R: Renderer + ?Sized>(
    r: &mut R,
    center: Point,
    dx: i32,
    dy: i32,
    fg: Color,
    alpha: u8,
) -> Result<(), R::Error> {
    let ndx = (-1i32).saturating_sub(dx);
    let ndy = (-1i32).saturating_sub(dy);
    r.blend_pixel(center.offset(dx, dy), fg, alpha)?;
    r.blend_pixel(center.offset(ndx, dy), fg, alpha)?;
    r.blend_pixel(center.offset(dx, ndy), fg, alpha)?;
    r.blend_pixel(center.offset(ndx, ndy), fg, alpha)
}

#[cfg(feature = "fast-shapes")]
#[inline]
fn plot_4_quadrants_solid<R: Renderer + ?Sized>(
    r: &mut R,
    center: Point,
    dx: i32,
    dy: i32,
    color: Color,
) -> Result<(), R::Error> {
    let ndx = (-1i32).saturating_sub(dx);
    let ndy = (-1i32).saturating_sub(dy);
    r.draw_pixel(center.offset(dx, dy), color)?;
    r.draw_pixel(center.offset(ndx, dy), color)?;
    r.draw_pixel(center.offset(dx, ndy), color)?;
    r.draw_pixel(center.offset(ndx, ndy), color)
}

/// Computes fixed-point distance from a corner pixel center to the arc center (1 pixel = 256 units, pure integer `isqrt`).
#[cfg(not(feature = "fast-shapes"))]
#[inline]
const fn corner_sdf_dist_fp(dx: i32, dy: i32, r: i32) -> i32 {
    let px = (r.saturating_sub(dx)).saturating_mul(256).saturating_sub(128) as i64;
    let py = (r.saturating_sub(dy)).saturating_mul(256).saturating_sub(128) as i64;
    let dist_sq = (px * px + py * py) as u64;
    dist_sq.isqrt() as i32
}

/// Converts a fixed-point distance and radius into 256-level anti-aliased coverage (`0..=255`).
#[cfg(not(feature = "fast-shapes"))]
#[inline]
const fn sdf_coverage(dist_fp: i32, radius_px: i32) -> u8 {
    if radius_px <= 0 {
        return 0;
    }
    let radius_fp = radius_px.saturating_mul(256);
    let signed_dist = dist_fp.saturating_sub(radius_fp);
    // 1-pixel transition band: linearly map [-128, +128] to [255, 0]
    let cov = 128i32.saturating_sub(signed_dist);
    if cov <= 0 {
        0
    } else if cov >= 255 {
        255
    } else {
        cov as u8
    }
}

/// Returns corner coverage alpha (`0..=255`) for a pixel `(dx, dy)` inside a corner of radius `r`.
#[inline]
const fn corner_alpha_only(dx: i32, dy: i32, r: i32) -> u8 {
    #[cfg(not(feature = "fast-shapes"))]
    {
        let dist = corner_sdf_dist_fp(dx, dy, r);
        sdf_coverage(dist, r)
    }
    #[cfg(feature = "fast-shapes")]
    {
        let px = (r.saturating_sub(dx) as i64) * 2 - 1;
        let py = (r.saturating_sub(dy) as i64) * 2 - 1;
        let r2 = (r as i64) * 2;
        let r_sq = r2 * r2;
        if px * px + py * py <= r_sq { 255 } else { 0 }
    }
}

/// Renderer wrapper with clip stack and container-level opacity stack, intercepting all draw calls uniformly so backends and widgets need no duplicate logic.
pub struct ClippedRenderer<'a, R: Renderer, const DEPTH: usize = 16> {
    inner: &'a mut R,
    clips: ClipStack<DEPTH>,
    band_clip: Rect,
    effective_clip: Rect,
    opacity_stack: [u8; DEPTH],
    opacity_len: usize,
    effective_opacity: u8,
}

impl<'a, R: Renderer, const DEPTH: usize> ClippedRenderer<'a, R, DEPTH> {
    /// Wraps an underlying renderer and initializes viewport clipping and 100% opacity.
    #[must_use]
    pub fn new(inner: &'a mut R) -> Self {
        let vp = inner.viewport();
        let root_rect = Rect::from_origin_size(Point::ZERO, vp);
        let mut opacity_stack = [255u8; DEPTH];
        if let Some(first) = opacity_stack.first_mut() {
            *first = 255;
        }
        Self {
            inner,
            clips: ClipStack::new(root_rect),
            band_clip: root_rect,
            effective_clip: root_rect,
            opacity_stack,
            opacity_len: if DEPTH > 0 { 1 } else { 0 },
            effective_opacity: 255,
        }
    }

    /// Restricts pixel rasterization to a dirty rect or horizontal strip band without altering
    /// the logical widget clip stack returned by [`current_clip`](Self::current_clip).
    pub fn set_raster_clip(&mut self, rect: Rect) {
        let root_rect = Rect::from_origin_size(Point::ZERO, self.inner.viewport());
        self.band_clip = root_rect.intersect(rect);
        self.effective_clip = self.clips.current().intersect(self.band_clip);
    }

    /// Returns the effective pixel-level clip rectangle (logical clip intersected with raster clip).
    #[must_use]
    #[inline]
    pub const fn raster_clip(&self) -> Rect {
        self.effective_clip
    }

    /// Pushes a new clip region.
    pub fn push_clip(&mut self, rect: Rect) -> bool {
        let ok = self.clips.push(rect);
        if ok {
            self.effective_clip = self.clips.current().intersect(self.band_clip);
        }
        ok
    }

    /// Pops the current clip region.
    pub fn pop_clip(&mut self) {
        self.clips.pop();
        self.effective_clip = self.clips.current().intersect(self.band_clip);
    }

    /// Returns the currently active clip rectangle.
    #[must_use]
    pub fn current_clip(&self) -> Rect {
        self.clips.current()
    }

    /// Returns the currently active container opacity (`0..=255`).
    #[must_use]
    #[inline]
    pub const fn current_opacity(&self) -> u8 {
        self.effective_opacity
    }

    /// Pushes container-level opacity (automatically multiplied by parent opacity; returns `false` without panicking if full).
    pub fn push_opacity(&mut self, alpha: u8) -> bool {
        let next = mul_alpha(self.effective_opacity, alpha);
        if let Some(slot) = self.opacity_stack.get_mut(self.opacity_len) {
            *slot = next;
            self.opacity_len = self.opacity_len.saturating_add(1);
            self.effective_opacity = next;
            true
        } else {
            false
        }
    }

    /// Pops the current container-level opacity.
    pub fn pop_opacity(&mut self) {
        if self.opacity_len > 1 {
            self.opacity_len = self.opacity_len.saturating_sub(1);
            self.effective_opacity = self
                .opacity_stack
                .get(self.opacity_len.saturating_sub(1))
                .copied()
                .unwrap_or(255);
        }
    }
}

impl<R: Renderer, const DEPTH: usize> Renderer for ClippedRenderer<'_, R, DEPTH> {
    type Error = R::Error;

    fn viewport(&self) -> Size {
        self.inner.viewport()
    }

    #[inline]
    fn clip_bounds(&self) -> Rect {
        self.effective_clip
    }

    #[inline]
    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        let opacity = self.effective_opacity;
        if opacity == 0 || !self.effective_clip.contains(pos) {
            return Ok(());
        }
        if opacity == 255 {
            self.inner.draw_pixel(pos, color)
        } else {
            self.inner
                .blend_pixel(pos, color, mul_alpha(color.a, opacity))
        }
    }

    #[inline]
    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        let opacity = self.effective_opacity;
        if opacity == 0 || !self.effective_clip.contains(pos) {
            return Ok(());
        }
        let eff = if opacity == 255 {
            alpha
        } else {
            mul_alpha(alpha, opacity)
        };
        if eff == 0 {
            return Ok(());
        }
        self.inner.blend_pixel(pos, color, eff)
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let opacity = self.effective_opacity;
        if opacity == 0 {
            return Ok(());
        }
        let clipped = rect.intersect(self.effective_clip);
        if clipped.is_empty() {
            return Ok(());
        }
        if opacity == 255 {
            self.inner.fill_rect(clipped, color)
        } else {
            let eff = mul_alpha(color.a, opacity);
            if eff == 0 {
                return Ok(());
            }
            for y in clipped.top()..clipped.bottom() {
                for x in clipped.left()..clipped.right() {
                    self.inner.blend_pixel(Point::new(x, y), color, eff)?;
                }
            }
            Ok(())
        }
    }

    fn draw_grayscale_glyph(
        &mut self,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        color: Color,
    ) -> Result<(), Self::Error> {
        let opacity = self.effective_opacity;
        if opacity == 0 {
            return Ok(());
        }
        let glyph_rect = Rect::new(
            origin.x,
            origin.y,
            u32::from(glyph.width),
            u32::from(glyph.height),
        );
        let clip = self.effective_clip;
        if glyph_rect.intersect(clip).is_empty() {
            return Ok(());
        }
        let eff_color = if opacity == 255 {
            color
        } else {
            Color::rgba(color.r, color.g, color.b, mul_alpha(color.a, opacity))
        };
        self.inner
            .draw_grayscale_glyph_clipped(origin, glyph, eff_color, clip)
    }

    fn draw_text(
        &mut self,
        origin: Point,
        text: &str,
        font: FontId,
        color: Color,
    ) -> Result<(), Self::Error> {
        let opacity = self.effective_opacity;
        if opacity == 0 {
            return Ok(());
        }
        let scale = BuiltinFontMeasurer::scale(font) as i32;
        let line_h = 8i32.saturating_mul(scale);
        let clip = self.effective_clip;
        if origin.y >= clip.bottom() || origin.y.saturating_add(line_h) <= clip.top() {
            return Ok(());
        }
        if opacity == 255 && scale == 1 {
            self.inner
                .draw_text_clipped(origin, text, font, color, clip)
        } else {
            // Fall back to per-pixel opacity blending via self
            let step_x = line_h;
            let mut cursor_x = origin.x;
            for ch in text.chars() {
                let bitmap = glyph_8x8(ch);
                for (row_idx, &row_bits) in bitmap.iter().enumerate() {
                    if row_bits == 0 {
                        continue;
                    }
                    let py = origin.y.saturating_add((row_idx as i32).saturating_mul(scale));
                    for col_idx in 0..8i32 {
                        if (row_bits & (0x80 >> col_idx)) != 0 {
                            let px = cursor_x.saturating_add(col_idx.saturating_mul(scale));
                            if scale == 1 {
                                self.draw_pixel(Point::new(px, py), color)?;
                            } else {
                                self.fill_rect(
                                    Rect::new(px, py, scale as u32, scale as u32),
                                    color,
                                )?;
                            }
                        }
                    }
                }
                cursor_x = cursor_x.saturating_add(step_x);
            }
            Ok(())
        }
    }
}
