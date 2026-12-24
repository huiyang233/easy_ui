//! Rendering backend abstraction `Renderer` (minimal primitives + unified software anti-aliased defaults) and automatic clipping wrapper.

use crate::color::{Color, Rgb565, mul_alpha_fast};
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

    /// Blits a horizontal span of big-endian RGB565 pixels starting at `origin` (`pixels_be.len() == 2 * width`).
    ///
    /// Framebuffer and DMA2D backends override this for zero-conversion direct row copies.
    fn blit_rgb565_row(&mut self, origin: Point, pixels_be: &[u8]) -> Result<(), Self::Error> {
        let mut x = origin.x;
        let (chunks, _) = pixels_be.as_chunks::<2>();
        for &[hi, lo] in chunks {
            let color = Color::from_rgb565(Rgb565(u16::from_be_bytes([hi, lo])));
            self.draw_pixel(Point::new(x, origin.y), color)?;
            x = x.saturating_add(1);
        }
        Ok(())
    }

    /// Draws a hollow rectangle border.
    fn draw_border(&mut self, rect: Rect, width: u16, color: Color) -> Result<(), Self::Error> {
        let bw = u32::from(width);
        if bw == 0 || rect.is_empty() {
            return Ok(());
        }
        let top_h = bw.min(rect.size.height);
        let side_w = bw.min(rect.size.width);

        fill_rect_with_alpha(
            self,
            Rect::new(rect.left(), rect.top(), rect.size.width, top_h),
            color,
        )?;
        let bottom_y = rect.bottom().saturating_sub(top_h as i32);
        fill_rect_with_alpha(
            self,
            Rect::new(rect.left(), bottom_y, rect.size.width, top_h),
            color,
        )?;
        let inner_h = rect.size.height.saturating_sub(top_h.saturating_mul(2));
        if inner_h > 0 {
            let mid_y = rect.top().saturating_add(top_h as i32);
            fill_rect_with_alpha(self, Rect::new(rect.left(), mid_y, side_w, inner_h), color)?;
            let right_x = rect.right().saturating_sub(side_w as i32);
            fill_rect_with_alpha(self, Rect::new(right_x, mid_y, side_w, inner_h), color)?;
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
            fill_rect_with_alpha(
                self,
                Rect::new(rect.left(), rect.top(), rect.size.width, top_h),
                color,
            )?;
        }
        if has_bottom {
            let bottom_y = rect.bottom().saturating_sub(top_h as i32);
            fill_rect_with_alpha(
                self,
                Rect::new(rect.left(), bottom_y, rect.size.width, top_h),
                color,
            )?;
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
                fill_rect_with_alpha(self, Rect::new(rect.left(), mid_y, side_w, inner_h), color)?;
            }
            if sides.contains(BorderSides::RIGHT) {
                let right_x = rect.right().saturating_sub(side_w as i32);
                fill_rect_with_alpha(self, Rect::new(right_x, mid_y, side_w, inner_h), color)?;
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
                    let rgb = Color::blend(start, end, t);
                    let row_a = lerp_u8_fast(start.a, end.a, t);
                    if row_a == 0 {
                        continue;
                    }
                    let row_col = Color::rgba(rgb.r, rgb.g, rgb.b, row_a);

                    if r == 0 || (y >= top_corner_end && y < bot_corner_start) {
                        fill_rect_with_alpha(
                            self,
                            Rect::new(visible.left(), y, visible.size.width, 1),
                            row_col,
                        )?;
                    } else {
                        if vis_mid_r > vis_mid_l {
                            fill_rect_with_alpha(
                                self,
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
                            let alpha = mul_alpha(corner_alpha_only(dx, dy, r_i32), row_a);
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
                    let rgb = Color::blend(start, end, t);
                    let col_a = lerp_u8_fast(start.a, end.a, t);
                    if col_a == 0 {
                        continue;
                    }
                    let col_col = Color::rgba(rgb.r, rgb.g, rgb.b, col_a);

                    if r == 0 || (x >= left_corner_end && x < right_corner_start) {
                        fill_rect_with_alpha(
                            self,
                            Rect::new(x, visible.top(), 1, visible.size.height),
                            col_col,
                        )?;
                    } else {
                        if vis_mid_b > vis_mid_t {
                            fill_rect_with_alpha(
                                self,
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
                            let alpha = mul_alpha(corner_alpha_only(dx, dy, r_i32), col_a);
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

    /// Draws an anti-aliased rounded rectangle (narrow-band 256-level pure integer SDF + corner clip culling; zero-sqrt fast mode with `fast-shapes`).
    fn draw_rounded_rect(
        &mut self,
        rect: Rect,
        radius: u16,
        fill: Option<Color>,
        border: Option<(u16, Color)>,
    ) -> Result<(), Self::Error> {
        let clip = self.clip_bounds();
        let visible = rect.intersect(clip);
        if rect.is_empty() || visible.is_empty() {
            return Ok(());
        }
        let max_r = (rect.size.width.min(rect.size.height) / 2) as u16;
        let r = radius.min(max_r);

        let fill = fill.filter(|c| c.a > 0);
        let border_valid = border.filter(|&(w, c)| w > 0 && c.a > 0);
        if fill.is_none() && border_valid.is_none() {
            return Ok(());
        }

        if r == 0 {
            if let Some(bg) = fill {
                fill_rect_with_alpha(self, rect, bg)?;
            }
            if let Some((bw, bc)) = border_valid {
                self.draw_border(rect, bw, bc)?;
            }
            return Ok(());
        }

        let r_i32 = i32::from(r);
        let bw = border_valid.map_or(0u16, |(w, _)| w);
        let border_color = border_valid.map(|(_, c)| c);
        let bw_i32 = i32::from(bw);
        let inner_r = r_i32.saturating_sub(bw_i32).max(0);

        // 1. Center body and left/right straight edges (non-overlapping with top/bottom rounded cap bands)
        let mid_h = rect.size.height.saturating_sub(u32::from(r).saturating_mul(2));

        if mid_h > 0 {
            let body_top = rect.top().saturating_add(r_i32);
            if let Some(bc) = border_color {
                fill_rect_with_alpha(
                    self,
                    Rect::new(rect.left(), body_top, u32::from(bw), mid_h),
                    bc,
                )?;
                fill_rect_with_alpha(
                    self,
                    Rect::new(
                        rect.right().saturating_sub(bw_i32),
                        body_top,
                        u32::from(bw),
                        mid_h,
                    ),
                    bc,
                )?;
                // Handle thick borders where bw > r cleanly
                let extra_bw = u32::from(bw).saturating_sub(u32::from(r));
                let inner_mid_w = rect.size.width.saturating_sub(u32::from(bw).saturating_mul(2));
                if extra_bw > 0 && inner_mid_w > 0 {
                    let top_extra_h = extra_bw.min(mid_h);
                    fill_rect_with_alpha(
                        self,
                        Rect::new(
                            rect.left().saturating_add(bw_i32),
                            body_top,
                            inner_mid_w,
                            top_extra_h,
                        ),
                        bc,
                    )?;
                    let bot_extra_h = extra_bw.min(mid_h.saturating_sub(top_extra_h));
                    if bot_extra_h > 0 {
                        fill_rect_with_alpha(
                            self,
                            Rect::new(
                                rect.left().saturating_add(bw_i32),
                                rect.bottom()
                                    .saturating_sub(r_i32)
                                    .saturating_sub(bot_extra_h as i32),
                                inner_mid_w,
                                bot_extra_h,
                            ),
                            bc,
                        )?;
                    }
                }
            }
            if let Some(bg) = fill {
                let inner_mid_w = rect.size.width.saturating_sub(u32::from(bw).saturating_mul(2));
                let cap_inset = u32::from(r.max(bw));
                let fill_mid_h = rect.size.height.saturating_sub(cap_inset.saturating_mul(2));
                if fill_mid_h > 0 && inner_mid_w > 0 {
                    fill_rect_with_alpha(
                        self,
                        Rect::new(
                            rect.left().saturating_add(bw_i32),
                            rect.top().saturating_add(cap_inset as i32),
                            inner_mid_w,
                            fill_mid_h,
                        ),
                        bg,
                    )?;
                }
            }
        }

        // Cull top / bottom corner bands completely if outside the active raster clip band
        let draw_top_band =
            rect.top() < visible.bottom() && rect.top().saturating_add(r_i32) > visible.top();
        let draw_bot_band = rect.bottom().saturating_sub(r_i32) < visible.bottom()
            && rect.bottom() > visible.top();
        if !draw_top_band && !draw_bot_band {
            return Ok(());
        }

        let vis_top = visible.top();
        let vis_bot = visible.bottom();

        // 2. Top & bottom rounded cap bands: narrow-band SDF + merged horizontal `fill_rect` spans
        //    (interior corner pixels + straight cap share a single burst `fill_rect` per scanline).
        #[cfg(not(feature = "fast-shapes"))]
        {
            let outer_lim = i64::from(r_i32) * 256 + 128;
            let outer_lim_sq = (outer_lim * outer_lim) as u64;
            let outer_solid_lim = (i64::from(r_i32) * 256 - 127).max(0);
            let outer_solid_lim_sq = (outer_solid_lim * outer_solid_lim) as u64;
            let solid_r = if border_color.is_some() { inner_r } else { r_i32 };
            let solid_lim = (i64::from(solid_r) * 256 - 127).max(0);
            let solid_lim_sq = (solid_lim * solid_lim) as u64;

            for dy in 0..r_i32 {
                let top_y = rect.top().saturating_add(dy);
                let bot_y = rect.bottom().saturating_sub(1).saturating_sub(dy);
                let do_top = draw_top_band && top_y >= vis_top && top_y < vis_bot;
                let do_bot = draw_bot_band && bot_y >= vis_top && bot_y < vis_bot;
                if !do_top && !do_bot {
                    continue;
                }

                let py = i64::from(r_i32.saturating_sub(dy)) * 256 - 128;
                let py_sq = (py * py) as u64;
                let in_border_cap = border_color.is_some() && dy < bw_i32;
                let mut span_dx: Option<i32> = None;

                for dx in 0..r_i32 {
                    let px = i64::from(r_i32.saturating_sub(dx)) * 256 - 128;
                    let dist_sq = (px * px) as u64 + py_sq;
                    if dist_sq >= outer_lim_sq {
                        continue;
                    }

                    // Solid span fast-path: remaining corner + straight middle + mirrored corner in 1 fill_rect
                    if in_border_cap {
                        if dist_sq <= outer_solid_lim_sq {
                            span_dx = Some(dx);
                            break;
                        }
                    } else if solid_r > 0 && dist_sq <= solid_lim_sq {
                        span_dx = Some(dx);
                        break;
                    }

                    // Narrow 1-2px AA / border ring edge only
                    let dist = if dist_sq <= u64::from(u32::MAX) {
                        (dist_sq as u32).isqrt() as i32
                    } else {
                        dist_sq.isqrt() as i32
                    };
                    let outer_alpha = sdf_coverage(dist, r_i32);
                    if outer_alpha == 0 {
                        continue;
                    }

                    let (fg, alpha) = if in_border_cap {
                        if let Some(bc) = border_color {
                            (bc, mul_alpha(outer_alpha, bc.a))
                        } else {
                            continue;
                        }
                    } else {
                        let inner_alpha = if border_color.is_some() {
                            sdf_coverage(dist, inner_r)
                        } else {
                            0
                        };
                        let Some(res) = blend_shape_edge(fill, border_color, outer_alpha, inner_alpha)
                        else {
                            continue;
                        };
                        res
                    };
                    if alpha == 0 {
                        continue;
                    }

                    let lx = rect.left().saturating_add(dx);
                    let rx = rect.right().saturating_sub(1).saturating_sub(dx);
                    if alpha == 255 {
                        let opaque = Color::rgb(fg.r, fg.g, fg.b);
                        if do_top {
                            self.draw_pixel(Point::new(lx, top_y), opaque)?;
                            self.draw_pixel(Point::new(rx, top_y), opaque)?;
                        }
                        if do_bot {
                            self.draw_pixel(Point::new(lx, bot_y), opaque)?;
                            self.draw_pixel(Point::new(rx, bot_y), opaque)?;
                        }
                    } else {
                        if do_top {
                            self.blend_pixel(Point::new(lx, top_y), fg, alpha)?;
                            self.blend_pixel(Point::new(rx, top_y), fg, alpha)?;
                        }
                        if do_bot {
                            self.blend_pixel(Point::new(lx, bot_y), fg, alpha)?;
                            self.blend_pixel(Point::new(rx, bot_y), fg, alpha)?;
                        }
                    }
                }

                // Emit merged horizontal solid span across corner interior + straight cap
                let span_color = if in_border_cap { border_color } else { fill };
                if let Some(col) = span_color {
                    let start_dx = span_dx.unwrap_or(r_i32);
                    let span_w = rect
                        .size
                        .width
                        .saturating_sub((start_dx as u32).saturating_mul(2));
                    if span_w > 0 {
                        let sx = rect.left().saturating_add(start_dx);
                        if do_top {
                            fill_rect_with_alpha(self, Rect::new(sx, top_y, span_w, 1), col)?;
                        }
                        if do_bot {
                            fill_rect_with_alpha(self, Rect::new(sx, bot_y, span_w, 1), col)?;
                        }
                    }
                }
            }
        }
        #[cfg(feature = "fast-shapes")]
        {
            // Fast scanline-span mode: zero isqrt, zero draw_pixel, 100% horizontal fill_rect bursts
            let r_sq = (i64::from(r_i32) * 2).pow(2);
            let inner_sq = (i64::from(inner_r) * 2).pow(2);
            for dy in 0..r_i32 {
                let top_y = rect.top().saturating_add(dy);
                let bot_y = rect.bottom().saturating_sub(1).saturating_sub(dy);
                let do_top = draw_top_band && top_y >= vis_top && top_y < vis_bot;
                let do_bot = draw_bot_band && bot_y >= vis_top && bot_y < vis_bot;
                if !do_top && !do_bot {
                    continue;
                }

                let py = i64::from(r_i32.saturating_sub(dy)) * 2 - 1;
                let py_sq = py * py;
                let mut dx_out = r_i32;
                for dx in 0..r_i32 {
                    let px = i64::from(r_i32.saturating_sub(dx)) * 2 - 1;
                    if px * px + py_sq <= r_sq {
                        dx_out = dx;
                        break;
                    }
                }

                if let Some(bc) = border_color {
                    if dy < bw_i32 {
                        let span_w = rect
                            .size
                            .width
                            .saturating_sub((dx_out as u32).saturating_mul(2));
                        if span_w > 0 {
                            let sx = rect.left().saturating_add(dx_out);
                            if do_top {
                                fill_rect_with_alpha(self, Rect::new(sx, top_y, span_w, 1), bc)?;
                            }
                            if do_bot {
                                fill_rect_with_alpha(self, Rect::new(sx, bot_y, span_w, 1), bc)?;
                            }
                        }
                    } else {
                        let mut dx_in = r_i32;
                        for dx in dx_out..r_i32 {
                            let px = i64::from(r_i32.saturating_sub(dx)) * 2 - 1;
                            if px * px + py_sq <= inner_sq {
                                dx_in = dx;
                                break;
                            }
                        }
                        let bw_span = dx_in.saturating_sub(dx_out) as u32;
                        if bw_span > 0 {
                            let lx = rect.left().saturating_add(dx_out);
                            let rx = rect.right().saturating_sub(dx_in);
                            if do_top {
                                fill_rect_with_alpha(self, Rect::new(lx, top_y, bw_span, 1), bc)?;
                                fill_rect_with_alpha(self, Rect::new(rx, top_y, bw_span, 1), bc)?;
                            }
                            if do_bot {
                                fill_rect_with_alpha(self, Rect::new(lx, bot_y, bw_span, 1), bc)?;
                                fill_rect_with_alpha(self, Rect::new(rx, bot_y, bw_span, 1), bc)?;
                            }
                        }
                        if let Some(bg) = fill {
                            let fill_w = rect
                                .size
                                .width
                                .saturating_sub((dx_in as u32).saturating_mul(2));
                            if fill_w > 0 {
                                let fx = rect.left().saturating_add(dx_in);
                                if do_top {
                                    fill_rect_with_alpha(
                                        self,
                                        Rect::new(fx, top_y, fill_w, 1),
                                        bg,
                                    )?;
                                }
                                if do_bot {
                                    fill_rect_with_alpha(
                                        self,
                                        Rect::new(fx, bot_y, fill_w, 1),
                                        bg,
                                    )?;
                                }
                            }
                        }
                    }
                } else if let Some(bg) = fill {
                    let fill_w = rect
                        .size
                        .width
                        .saturating_sub((dx_out as u32).saturating_mul(2));
                    if fill_w > 0 {
                        let fx = rect.left().saturating_add(dx_out);
                        if do_top {
                            fill_rect_with_alpha(self, Rect::new(fx, top_y, fill_w, 1), bg)?;
                        }
                        if do_bot {
                            fill_rect_with_alpha(self, Rect::new(fx, bot_y, fill_w, 1), bg)?;
                        }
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
        let fill = fill.filter(|c| c.a > 0);
        let border_valid = border.filter(|&(w, c)| w > 0 && c.a > 0);
        if fill.is_none() && border_valid.is_none() {
            return Ok(());
        }
        let bw = border_valid.map_or(0u16, |(w, _)| w);
        let border_color = border_valid.map(|(_, c)| c);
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
                            fill_rect_with_alpha(
                                self,
                                Rect::new(x0, center.y.saturating_add(dy), span_w, 1),
                                bg,
                            )?;
                            fill_rect_with_alpha(
                                self,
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
                    let dist = if (dist_sq as u64) <= u64::from(u32::MAX) {
                        (dist_sq as u32).isqrt() as i32
                    } else {
                        (dist_sq as u64).isqrt() as i32
                    };
                    let outer_alpha = sdf_coverage(dist, r);
                    if outer_alpha == 0 {
                        continue;
                    }

                    let inner_alpha = if border_color.is_some() {
                        sdf_coverage(dist, inner_r)
                    } else {
                        0
                    };
                    if let Some((fg, alpha)) =
                        blend_shape_edge(fill, border_color, outer_alpha, inner_alpha)
                    {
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
            Ok(())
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
    mul_alpha_fast(a, b)
}

#[inline]
const fn lerp_u8_fast(a: u8, b: u8, t: u8) -> u8 {
    if a == b {
        return a;
    }
    let inv = 255u32 - t as u32;
    let v = (a as u32 * inv) + (b as u32 * t as u32) + 128;
    ((v + (v >> 8)) >> 8) as u8
}

#[inline]
fn fill_rect_with_alpha<R: Renderer + ?Sized>(
    r: &mut R,
    rect: Rect,
    color: Color,
) -> Result<(), R::Error> {
    match color.a {
        0 => Ok(()),
        255 => r.fill_rect(rect, color),
        _ => r.fill_rect_alpha(rect, color),
    }
}

#[cfg(not(feature = "fast-shapes"))]
#[inline]
const fn blend_shape_edge(
    fill: Option<Color>,
    border: Option<Color>,
    outer_alpha: u8,
    inner_alpha: u8,
) -> Option<(Color, u8)> {
    match (fill, border) {
        (Some(bg), Some(bc)) => {
            if bg.a == 255 && bc.a == 255 {
                Some((Color::blend(bc, bg, inner_alpha), outer_alpha))
            } else {
                let fill_cov = mul_alpha(inner_alpha, bg.a);
                let border_cov = mul_alpha(outer_alpha.saturating_sub(inner_alpha), bc.a);
                let total = fill_cov.saturating_add(border_cov);
                if total == 0 {
                    None
                } else if border_cov == 0 {
                    Some((bg, fill_cov))
                } else if fill_cov == 0 {
                    Some((bc, border_cov))
                } else {
                    let mix = (((fill_cov as u32).saturating_mul(255)) / (total as u32)) as u8;
                    Some((Color::blend(bc, bg, mix), total))
                }
            }
        }
        (Some(bg), None) => {
            let a = mul_alpha(outer_alpha, bg.a);
            if a == 0 { None } else { Some((bg, a)) }
        }
        (None, Some(bc)) => {
            let a = mul_alpha(outer_alpha.saturating_sub(inner_alpha), bc.a);
            if a == 0 { None } else { Some((bc, a)) }
        }
        (None, None) => None,
    }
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
    if color.a == 0 {
        return Ok(());
    }
    let ndx = (-1i32).saturating_sub(dx);
    let ndy = (-1i32).saturating_sub(dy);
    if color.a == 255 {
        r.draw_pixel(center.offset(dx, dy), color)?;
        r.draw_pixel(center.offset(ndx, dy), color)?;
        r.draw_pixel(center.offset(dx, ndy), color)?;
        r.draw_pixel(center.offset(ndx, ndy), color)
    } else {
        r.blend_pixel(center.offset(dx, dy), color, color.a)?;
        r.blend_pixel(center.offset(ndx, dy), color, color.a)?;
        r.blend_pixel(center.offset(dx, ndy), color, color.a)?;
        r.blend_pixel(center.offset(ndx, ndy), color, color.a)
    }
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
        let eff = if opacity == 255 {
            color.a
        } else if color.a == 255 {
            opacity
        } else {
            mul_alpha(color.a, opacity)
        };
        if eff == 0 || !self.effective_clip.contains(pos) {
            return Ok(());
        }
        if eff == 255 {
            self.inner.draw_pixel(pos, color)
        } else {
            self.inner.blend_pixel(pos, color, eff)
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
        let eff = if opacity == 255 {
            color.a
        } else if color.a == 255 {
            opacity
        } else {
            mul_alpha(color.a, opacity)
        };
        if eff == 0 {
            return Ok(());
        }
        let clipped = rect.intersect(self.effective_clip);
        if clipped.is_empty() {
            return Ok(());
        }
        if eff == 255 {
            self.inner.fill_rect(clipped, color)
        } else {
            self.inner
                .fill_rect_alpha(clipped, Color::rgba(color.r, color.g, color.b, eff))
        }
    }

    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let opacity = self.effective_opacity;
        let eff = mul_alpha(color.a, opacity);
        if eff == 0 {
            return Ok(());
        }
        let clipped = rect.intersect(self.effective_clip);
        if clipped.is_empty() {
            return Ok(());
        }
        if eff == 255 {
            self.inner.fill_rect(clipped, Color::rgb(color.r, color.g, color.b))
        } else {
            self.inner
                .fill_rect_alpha(clipped, Color::rgba(color.r, color.g, color.b, eff))
        }
    }

    fn blit_rgb565_row(&mut self, origin: Point, pixels_be: &[u8]) -> Result<(), Self::Error> {
        let opacity = self.effective_opacity;
        if opacity == 0 {
            return Ok(());
        }
        let clip = self.effective_clip;
        if origin.y < clip.top() || origin.y >= clip.bottom() {
            return Ok(());
        }
        let px_count = (pixels_be.len() / 2) as i32;
        if px_count <= 0 {
            return Ok(());
        }
        let row_end = origin.x.saturating_add(px_count);
        let vis_l = origin.x.max(clip.left());
        let vis_r = row_end.min(clip.right());
        if vis_l >= vis_r {
            return Ok(());
        }
        let skip = (vis_l.saturating_sub(origin.x)) as usize;
        let take = (vis_r.saturating_sub(vis_l)) as usize;
        let byte_start = skip.saturating_mul(2);
        let byte_end = byte_start.saturating_add(take.saturating_mul(2));
        let Some(sub) = pixels_be.get(byte_start..byte_end) else {
            return Ok(());
        };
        if opacity == 255 {
            self.inner
                .blit_rgb565_row(Point::new(vis_l, origin.y), sub)
        } else {
            let mut x = vis_l;
            let (chunks, _) = sub.as_chunks::<2>();
            for &[hi, lo] in chunks {
                let c = Color::from_rgb565(Rgb565(u16::from_be_bytes([hi, lo])));
                self.inner.blend_pixel(Point::new(x, origin.y), c, opacity)?;
                x = x.saturating_add(1);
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
        if opacity == 0 || color.a == 0 {
            return Ok(());
        }
        let scale = BuiltinFontMeasurer::scale(font) as i32;
        let line_h = 8i32.saturating_mul(scale);
        let clip = self.effective_clip;
        if origin.y >= clip.bottom() || origin.y.saturating_add(line_h) <= clip.top() {
            return Ok(());
        }
        if opacity == 255 && color.a == 255 && scale == 1 {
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
