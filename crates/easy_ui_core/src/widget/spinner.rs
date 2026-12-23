//! Animated circular loading `Spinner` widget (pure integer SDF, zero floating-point math, `no_std`).

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Smooth rotating arc loading indicator (`Spinner`, supports `.static_style(&'static Style)`).
pub struct Spinner<S: StyleRef = Style> {
    thickness: u16,
    arc_deg: u16,
    speed_deg_per_sec: u16,
    angle_mdeg: u32,
    color: Option<Color>,
    track_color: Option<Color>,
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

        let active_col = self
            .color
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Primary));
        let track_col = self
            .track_color
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Border));

        let start_deg = ((self.angle_mdeg / 1000) % 360) as u16;
        let sweep_deg = self.arc_deg.clamp(10, 350);

        let r_out_fp = r_out.saturating_mul(256);
        let r_in_fp = r_in.saturating_mul(256);

        for dy in -r_out..r_out {
            let py = dy.saturating_mul(256).saturating_add(128) as i64;
            let py_sq = py * py;
            for dx in -r_out..r_out {
                let px = dx.saturating_mul(256).saturating_add(128) as i64;
                let dist = ((px * px + py_sq) as u64).isqrt() as i32;
                let outer_a = 128i32.saturating_sub(dist.saturating_sub(r_out_fp)).clamp(0, 255);
                if outer_a == 0 {
                    continue;
                }
                let inner_a = 128i32.saturating_sub(dist.saturating_sub(r_in_fp)).clamp(0, 255);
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
                ctx.renderer
                    .blend_pixel(Point::new(cx + dx, cy + dy), col, ring_a)?;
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
}
