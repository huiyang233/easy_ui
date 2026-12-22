//! `Switch` toggle widget (pill track + 256-level antialiased knob + smooth sliding animation).

use crate::anim::{Animatable, Animated, Easing};
use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::impl_styled;
use crate::input::{NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::Style;
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Toggle switch widget with smooth transition animation.
pub struct Switch<'a, State, Msg> {
    label: Option<&'a str>,
    checked_fn: fn(&State) -> bool,
    on_toggle: Option<fn(bool) -> Msg>,
    on_toggle_state: Option<fn(&mut State, bool)>,
    knob_pos: Animated<u32>,
    initialized: bool,
    style: Style,
}

impl<'a, State, Msg> Switch<'a, State, Msg> {
    /// Create a toggle switch widget.
    #[must_use]
    pub const fn new(checked_fn: fn(&State) -> bool) -> Self {
        Self {
            label: None,
            checked_fn,
            on_toggle: None,
            on_toggle_state: None,
            knob_pos: Animated::new(0, 150, Easing::EaseOutCubic),
            initialized: false,
            style: Style::new(),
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

impl_styled!(Switch<'a, State, Msg>, style);

impl<State, Msg> Widget<State, Msg> for Switch<'_, State, Msg> {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, _available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let track_w = 42u32;
        let track_h = 22u32;
        let inherited = ctx.inherited.inherit(&self.style);
        let (w, h) = if let Some(text) = self.label {
            let ts = ctx.measure_text(text, inherited.font);
            (track_w.saturating_add(8).saturating_add(ts.width), track_h.max(ts.height))
        } else {
            (track_w, track_h)
        };
        Size::new(
            w.saturating_add(self.style.padding.horizontal()),
            h.saturating_add(self.style.padding.vertical()),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.disabled == Some(true) { 0 } else { 1 }
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let inherited = ctx.inherited.inherit(&self.style);
        if !inherited.disabled {
            let _ = ctx.next_focus_slot(rect);
        }

        let checked = (self.checked_fn)(state);
        let target = if checked { 1000 } else { 0 };
        if !self.initialized {
            self.knob_pos.snap(target);
            self.initialized = true;
        } else {
            self.knob_pos.animate_to(target);
        }

        let content = rect.inset(self.style.padding);
        let track_w = 42u32;
        let track_h = 22u32;
        let track_y = content
            .top()
            .saturating_add((content.size.height.saturating_sub(track_h) / 2) as i32);
        let track_rect = Rect::new(content.left(), track_y, track_w, track_h);

        let off_bg = ctx.theme.color(ColorToken::Border);
        let on_bg = ctx.theme.color(ColorToken::Primary);
        let t_u16 = ((u64::from(self.knob_pos.current()) * u64::from(u16::MAX)) / 1000) as u16;
        let track_color = Color::lerp(off_bg, on_bg, t_u16);

        ctx.renderer
            .draw_rounded_rect(track_rect, (track_h / 2) as u16, Some(track_color), None)?;

        let knob_r = 8u16;
        let min_cx = track_rect.left().saturating_add(11);
        let max_cx = track_rect.right().saturating_sub(11);
        let travel = max_cx.saturating_sub(min_cx);
        let cx = min_cx.saturating_add(
            ((i64::from(travel) * i64::from(self.knob_pos.current())) / 1000) as i32,
        );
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
    ) -> Option<Msg> {
        let inherited = ctx.inherited.inherit(&self.style);
        if inherited.disabled {
            return None;
        }
        let (slot, is_focused) = ctx.next_focus_slot();
        let next_val = !(self.checked_fn)(state);

        match event {
            // Encoder: Confirm enters/exits edit mode; Adjust toggles while editing; Back exits edit mode
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                if ctx.focus.is_editing() {
                    ctx.focus.exit_edit();
                } else {
                    ctx.focus.enter_edit();
                }
                ctx.changed = true;
                None
            }
            UiEvent::Nav(NavEvent::Adjust(delta)) if is_focused && delta != 0 => {
                if let Some(f) = self.on_toggle_state {
                    f(state, next_val);
                }
                ctx.changed = true;
                self.on_toggle.map(|f| f(next_val))
            }
            UiEvent::Nav(NavEvent::Back) if is_focused && ctx.focus.is_editing() => {
                ctx.focus.exit_edit();
                ctx.changed = true;
                None
            }
            // Touch: clicking toggles directly without entering edit mode
            UiEvent::Pointer(PointerEvent::Click(pos)) if rect.contains(pos) => {
                ctx.focus.set_current(slot);
                if let Some(f) = self.on_toggle_state {
                    f(state, next_val);
                }
                ctx.changed = true;
                self.on_toggle.map(|f| f(next_val))
            }
            _ => None,
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.knob_pos.tick(dt_ms)
    }
}
