//! `Switch` toggle widget (pill track + 256-level antialiased knob + smooth sliding animation).

use crate::anim::{Animatable, Animated, Easing};
use crate::color::Color;
use crate::geometry::{CompactRect, Point, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Toggle switch widget with smooth transition animation (supports `.static_style(&'static Style)`).
pub struct Switch<'a, State, Msg, S: StyleRef = Style> {
    label: Option<&'a str>,
    checked_fn: fn(&State) -> bool,
    on_toggle: Option<fn(bool) -> Msg>,
    on_toggle_state: Option<fn(&mut State, bool)>,
    knob_pos: Animated<u16>,
    last_rect: CompactRect,
    initialized: bool,
    style: S,
}

impl<'a, State, Msg> Switch<'a, State, Msg, Style> {
    /// Create a toggle switch widget.
    #[must_use]
    pub const fn new(checked_fn: fn(&State) -> bool) -> Self {
        Self {
            label: None,
            checked_fn,
            on_toggle: None,
            on_toggle_state: None,
            knob_pos: Animated::new(0, 150, Easing::EaseOutCubic),
            last_rect: CompactRect::ZERO,
            initialized: false,
            style: Style::new(),
        }
    }
}

impl<'a, State, Msg, S: StyleRef> Switch<'a, State, Msg, S> {
    /// Replaces the switch's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Switch<'a, State, Msg, &'static Style> {
        Switch {
            label: self.label,
            checked_fn: self.checked_fn,
            on_toggle: self.on_toggle,
            on_toggle_state: self.on_toggle_state,
            knob_pos: self.knob_pos,
            last_rect: self.last_rect,
            initialized: self.initialized,
            style,
        }
    }

    /// Attach label text on the right (zero-copy).
    #[must_use]
    pub const fn label(mut self, text: &'a str) -> Self {
        self.label = Some(text);
        self
    }

    /// Bind a strongly-typed message to emit when toggled.
    #[must_use]
    pub const fn on_toggle(mut self, f: fn(bool) -> Msg) -> Self {
        self.on_toggle = Some(f);
        self
    }

    /// Bind a callback to mutate `&mut State` directly when toggled (no `Msg` enum needed).
    #[must_use]
    pub const fn on_toggle_state(mut self, f: fn(&mut State, bool)) -> Self {
        self.on_toggle_state = Some(f);
        self
    }
}

impl<State, Msg> Styled for Switch<'_, State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Switch<'_, State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, _available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let track_w = 42u32;
        let track_h = 22u32;
        let inherited = ctx.inherited.inherit(style);
        let (w, h) = if let Some(text) = self.label {
            let ts = ctx.measure_text(text, inherited.font);
            (track_w.saturating_add(8).saturating_add(ts.width), track_h.max(ts.height))
        } else {
            (track_w, track_h)
        };
        Size::new(
            w.saturating_add(style.padding.horizontal()),
            h.saturating_add(style.padding.vertical()),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.as_style().disabled == Some(true) { 0 } else { 1 }
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        if !inherited.disabled {
            let _ = ctx.next_focus_slot(rect);
        }
        self.last_rect = CompactRect::from_rect(rect);

        let checked = (self.checked_fn)(state);
        let target: u16 = if checked { 1000 } else { 0 };
        if !self.initialized {
            self.knob_pos.snap(target);
            self.initialized = true;
        } else {
            self.knob_pos.animate_to(target);
        }

        if rect.intersect(ctx.renderer.raster_clip()).is_empty() {
            return Ok(());
        }

        let content = rect.inset(style.padding);
        let track_w = 42u32;
        let track_h = 22u32;
        let track_y = content
            .top()
            .saturating_add((content.size.height.saturating_sub(track_h) / 2) as i32);
        let track_rect = Rect::new(content.left(), track_y, track_w, track_h);

        let off_bg = ctx.theme.color(ColorToken::Border);
        let on_bg = ctx.theme.color(ColorToken::Primary);
        let knob_cur = self.knob_pos.current();
        let t_u16 = ((u32::from(knob_cur) * u32::from(u16::MAX)) / 1000) as u16;
        let track_color = Color::lerp(off_bg, on_bg, t_u16);

        ctx.renderer
            .draw_rounded_rect(track_rect, (track_h / 2) as u16, Some(track_color), None)?;

        let knob_r = 8u16;
        let min_cx = track_rect.left().saturating_add(11);
        let max_cx = track_rect.right().saturating_sub(11);
        let travel = max_cx.saturating_sub(min_cx);
        let cx = min_cx.saturating_add((travel.saturating_mul(i32::from(knob_cur))) / 1000);
        let cy = track_rect.top().saturating_add((track_h / 2) as i32);
        ctx.renderer.draw_circle(
            Point::new(cx, cy),
            knob_r,
            Some(ctx.theme.color(ColorToken::OnPrimary)),
            None,
        )?;

        if let Some(text) = self.label {
            let ts = ctx.measure_text(text, inherited.font);
            let tx = track_rect.right().saturating_add(8);
            let ty = content
                .top()
                .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
            ctx.draw_text(
                Point::new(tx, ty),
                text,
                inherited.font,
                inherited.resolved_text_color(ctx.theme),
            )?;
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let inherited = ctx.inherited.inherit(self.style.as_style());
        if inherited.disabled {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = ctx.next_focus_slot();
        let next_val = !(self.checked_fn)(state);

        match event {
            // Encoder / keyboard: single Confirm press toggles directly without edit mode
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                if let Some(f) = self.on_toggle_state {
                    f(state, next_val);
                }
                ctx.changed = true;
                EventResult::consumed_or_emit(self.on_toggle.map(|f| f(next_val)))
            }
            // Touch: clicking toggles directly
            UiEvent::Pointer(PointerEvent::Click(pos)) if rect.contains(pos) => {
                ctx.focus.set_current(slot);
                if let Some(f) = self.on_toggle_state {
                    f(state, next_val);
                }
                ctx.changed = true;
                EventResult::consumed_or_emit(self.on_toggle.map(|f| f(next_val)))
            }
            _ => EventResult::Ignored,
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.knob_pos.tick(dt_ms)
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        if self.knob_pos.tick(dt_ms) {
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
        self.knob_pos.next_tick_in_ms()
    }
}
