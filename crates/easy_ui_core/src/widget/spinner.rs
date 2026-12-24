//! Animated circular loading `Spinner` widget (narrow-band integer SDF + `fast-shapes` mode, zero floating-point math, `no_std`).

use crate::color::Color;
use crate::geometry::{CompactRect, Point, Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Smooth rotating arc loading indicator (`Spinner`, supports `.static_style(&'static Style)` and localized dirty-rect ticks).
pub struct Spinner<S: StyleRef = Style> {
    thickness: u16,
    arc_deg: u16,
    speed_deg_per_sec: u16,
    angle_mdeg: u32,
    color: Option<Color>,
    track_color: Option<Color>,
    last_rect: CompactRect,
    style: S,
}

impl Spinner<Style> {
    /// Creates a new animated loading spinner (default 28x28px, 3px stroke, 110° arc, 360°/s).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            thickness: 3,
            arc_deg: 110,
            speed_deg_per_sec: 360,
            angle_mdeg: 0,
            color: None,
            track_color: None,
            last_rect: CompactRect::ZERO,
            style: Style::new(),
        }
    }
}

impl<S: StyleRef> Spinner<S> {
    /// Replaces the spinner's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Spinner<&'static Style> {
        Spinner {
            thickness: self.thickness,
            arc_deg: self.arc_deg,
            speed_deg_per_sec: self.speed_deg_per_sec,
            angle_mdeg: self.angle_mdeg,
            color: self.color,
            track_color: self.track_color,
            last_rect: self.last_rect,
            style,
        }
    }

    /// Sets ring stroke thickness in pixels.
    #[must_use]
    pub const fn thickness(mut self, px: u16) -> Self {
        self.thickness = px;
        self
    }

    /// Sets the sweep angle of the active arc in degrees (`10..=350`).
    #[must_use]
    pub const fn arc_deg(mut self, deg: u16) -> Self {
        self.arc_deg = deg;
        self
    }

    /// Sets rotation speed in degrees per second (default `360`).
    #[must_use]
    pub const fn speed(mut self, deg_per_sec: u16) -> Self {
        self.speed_deg_per_sec = deg_per_sec;
        self
    }

    /// Sets the active arc color (defaults to `ColorToken::Primary`).
    #[must_use]
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets the background track ring color (defaults to `ColorToken::Border`).
    #[must_use]
    pub const fn track_color(mut self, color: Color) -> Self {
        self.track_color = Some(color);
        self
    }
}

impl Default for Spinner<Style> {
    fn default() -> Self {
        Self::new()
    }
}

impl Styled for Spinner<Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

/// Fast integer `atan2` approximation returning clockwise angle in `[0, 360)` starting from 12 o'clock.
#[inline]
fn clockwise_deg_from_top(dx: i32, dy: i32) -> u16 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    let octant_deg = if ax >= ay {
        (ay.saturating_mul(45) / ax.max(1)) as u16
    } else {
        90u16.saturating_sub((ax.saturating_mul(45) / ay.max(1)) as u16)
    };
    let deg_from_east = match (dx >= 0, dy >= 0) {
        (true, true) => octant_deg,
        (false, true) => 180u16.saturating_sub(octant_deg),
        (false, false) => 180u16.saturating_add(octant_deg),
        (true, false) => 360u16.saturating_sub(octant_deg) % 360,
    };
    (deg_from_east + 90) % 360
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Spinner<S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        Size::new(
            style.width.resolve(available.width).unwrap_or(28),
            style.height.resolve(available.height).unwrap_or(28),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        _state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.last_rect = CompactRect::from_rect(rect);
        let clip = ctx.renderer.raster_clip();
        if rect.intersect(clip).is_empty() {
            return Ok(());
        }
        let content = render_box(ctx.renderer, rect, self.style.as_style(), ctx.theme)?;
        let side = content.size.width.min(content.size.height);
        if side < 6 {
            return Ok(());
        }
        let r_out = (side / 2) as i32;
        let thick = i32::from(self.thickness).clamp(1, r_out.saturating_sub(1).max(1));
        let r_in = r_out.saturating_sub(thick);
        let cx = content.left().saturating_add((content.size.width / 2) as i32);
        let cy = content.top().saturating_add((content.size.height / 2) as i32);

        let min_y = cy.saturating_sub(r_out).max(clip.top());
        let max_y = cy
            .saturating_add(r_out.saturating_sub(1))
            .min(clip.bottom().saturating_sub(1));
        let min_x = cx.saturating_sub(r_out).max(clip.left());
        let max_x = cx
            .saturating_add(r_out.saturating_sub(1))
            .min(clip.right().saturating_sub(1));
        if min_y > max_y || min_x > max_x {
            return Ok(());
        }

        let active_col = self
            .color
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Primary));
        let track_col = self
            .track_color
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Border));

        let start_deg = ((self.angle_mdeg / 1000) % 360) as u16;
        let sweep_deg = self.arc_deg.clamp(10, 350);

        #[cfg(feature = "fast-shapes")]
        {
            let outer_sq = (r_out * 2) * (r_out * 2);
            let inner_sq = (r_in * 2) * (r_in * 2);
            for py in min_y..=max_y {
                let dy = py.saturating_sub(cy);
                let sy = dy.saturating_mul(2).saturating_add(1);
                let sy_sq = sy.saturating_mul(sy);
                for px in min_x..=max_x {
                    let dx = px.saturating_sub(cx);
                    let sx = dx.saturating_mul(2).saturating_add(1);
                    let d_sq = sx.saturating_mul(sx).saturating_add(sy_sq);
                    if d_sq > outer_sq || d_sq < inner_sq {
                        continue;
                    }
                    let deg = clockwise_deg_from_top(dx, dy);
                    let rel = (deg + 360 - start_deg) % 360;
                    let col = if rel <= sweep_deg {
                        active_col
                    } else {
                        track_col
                    };
                    ctx.renderer.draw_pixel(Point::new(px, py), col)?;
                }
            }
        }

        #[cfg(not(feature = "fast-shapes"))]
        {
            let r_out_fp = r_out.saturating_mul(256);
            let r_in_fp = r_in.saturating_mul(256);
            let outer_lim = i64::from(r_out_fp) + 128;
            let outer_lim_sq = (outer_lim * outer_lim) as u64;
            let inner_lim = (i64::from(r_in_fp) - 128).max(0);
            let inner_lim_sq = (inner_lim * inner_lim) as u64;
            let solid_out = (i64::from(r_out_fp) - 127).max(0);
            let solid_out_sq = (solid_out * solid_out) as u64;
            let solid_in = i64::from(r_in_fp) + 127;
            let solid_in_sq = (solid_in * solid_in) as u64;

            for py in min_y..=max_y {
                let dy = py.saturating_sub(cy);
                let sy = i64::from(dy.saturating_mul(256).saturating_add(128));
                let sy_sq = (sy * sy) as u64;
                if sy_sq >= outer_lim_sq {
                    continue;
                }
                for px in min_x..=max_x {
                    let dx = px.saturating_sub(cx);
                    let sx = i64::from(dx.saturating_mul(256).saturating_add(128));
                    let dist_sq = (sx * sx) as u64 + sy_sq;
                    if dist_sq >= outer_lim_sq || dist_sq <= inner_lim_sq {
                        continue;
                    }

                    // Fast solid ring interior: guaranteed alpha == 255, zero isqrt, zero blend
                    if dist_sq <= solid_out_sq && dist_sq >= solid_in_sq {
                        let deg = clockwise_deg_from_top(dx, dy);
                        let rel = (deg + 360 - start_deg) % 360;
                        let col = if rel <= sweep_deg {
                            active_col
                        } else {
                            track_col
                        };
                        ctx.renderer.draw_pixel(Point::new(px, py), col)?;
                        continue;
                    }

                    let dist = if dist_sq <= u64::from(u32::MAX) {
                        (dist_sq as u32).isqrt() as i32
                    } else {
                        dist_sq.isqrt() as i32
                    };
                    let outer_a = 128i32
                        .saturating_sub(dist.saturating_sub(r_out_fp))
                        .clamp(0, 255);
                    if outer_a == 0 {
                        continue;
                    }
                    let inner_a = 128i32
                        .saturating_sub(dist.saturating_sub(r_in_fp))
                        .clamp(0, 255);
                    let ring_a = outer_a.saturating_sub(inner_a) as u8;
                    if ring_a == 0 {
                        continue;
                    }
                    let deg = clockwise_deg_from_top(dx, dy);
                    let rel = (deg + 360 - start_deg) % 360;
                    let col = if rel <= sweep_deg {
                        active_col
                    } else {
                        track_col
                    };
                    if ring_a == 255 {
                        ctx.renderer.draw_pixel(Point::new(px, py), col)?;
                    } else {
                        ctx.renderer.blend_pixel(Point::new(px, py), col, ring_a)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        if self.speed_deg_per_sec == 0 {
            return false;
        }
        let delta_mdeg = dt_ms.saturating_mul(u32::from(self.speed_deg_per_sec));
        self.angle_mdeg = (self.angle_mdeg.saturating_add(delta_mdeg)) % 360_000;
        true
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        if <Self as Widget<State, Msg>>::tick(self, dt_ms) {
            if self.last_rect.is_empty() {
                dirty.mark_full();
            } else {
                dirty.mark_rect(self.last_rect.to_rect());
            }
            true
        } else {
            false
        }
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        if self.speed_deg_per_sec > 0 {
            Some(16)
        } else {
            None
        }
    }
}
