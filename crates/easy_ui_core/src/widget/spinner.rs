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

        let start_deg = (self.angle_mdeg / 1000) % 360;
        let sweep_deg = u32::from(self.arc_deg.clamp(10, 350));
        let start_permille = ((start_deg * 1000) / 360) as u16;
        let sweep_permille = ((sweep_deg * 1000) / 360).max(1) as u16;
        let center = Point::new(cx, cy);
        let r_out_u16 = r_out.clamp(1, i32::from(u16::MAX)) as u16;
        let r_in_u16 = r_in.clamp(0, i32::from(u16::MAX)) as u16;

        ctx.renderer
            .draw_arc_ring(center, r_out_u16, r_in_u16, 0, 1000, track_col)?;
        ctx.renderer.draw_arc_ring(
            center,
            r_out_u16,
            r_in_u16,
            start_permille,
            sweep_permille,
            active_col,
        )?;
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
