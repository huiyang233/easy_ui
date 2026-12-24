//! `Slider` widget (supports continuous touch click/drag and stepped encoder/keyboard adjustment).

use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, PointerEvent, UiEvent};
use crate::layout::{EditNavAction, EventCtx, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::{Style, StyleRef, Styled};
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Continuous / stepped numeric slider widget (supports `.static_style(&'static Style)`).
pub struct Slider<State, Msg, S: StyleRef = Style> {
    value_fn: fn(&State) -> i32,
    min: i32,
    max: i32,
    step: i32,
    on_change: Option<fn(i32) -> Msg>,
    on_change_state: Option<fn(&mut State, i32)>,
    dragging: bool,
    style: S,
}

impl<State, Msg> Slider<State, Msg, Style> {
    /// Create a slider widget with value range `[min, max]`.
    #[must_use]
    pub const fn new(value_fn: fn(&State) -> i32, min: i32, max: i32) -> Self {
        Self {
            value_fn,
            min,
            max,
            step: 5,
            on_change: None,
            on_change_state: None,
            dragging: false,
            style: Style::new(),
        }
    }
}

impl<State, Msg, S: StyleRef> Slider<State, Msg, S> {
    /// Replaces the slider's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Slider<State, Msg, &'static Style> {
        Slider {
            value_fn: self.value_fn,
            min: self.min,
            max: self.max,
            step: self.step,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            dragging: self.dragging,
            style,
        }
    }

    /// Set the step increment for keyboard / encoder navigation.
    #[must_use]
    pub const fn step(mut self, step: i32) -> Self {
        self.step = if step <= 0 { 1 } else { step };
        self
    }

    /// Bind a strongly-typed message to emit when the value changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(i32) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Bind a callback to mutate `&mut State` directly when the value changes (no `Msg` enum needed).
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, i32)) -> Self {
        self.on_change_state = Some(f);
        self
    }

    fn value_from_x(&self, rect: Rect, x: i32) -> i32 {
        let content = rect.inset(self.style.as_style().padding);
        let left = content.left().saturating_add(9);
        let right = content.right().saturating_sub(9);
        let span = right.saturating_sub(left).max(1) as u32;
        let rel = x.saturating_sub(left).clamp(0, span as i32) as u32;
        if self.max <= self.min {
            return self.min;
        }
        let range = self.max.abs_diff(self.min);
        let offset = if range <= u32::MAX / span.max(1) {
            (range * rel + span / 2) / span
        } else {
            (range / span) * rel + ((range % span) * rel + span / 2) / span
        };
        self.min.wrapping_add_unsigned(offset).clamp(self.min, self.max)
    }
}

impl<State, Msg> Styled for Slider<State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Slider<State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let w = style
            .width
            .resolve(available.width)
            .unwrap_or(available.width.min(180));
        let h = style.height.resolve(available.height).unwrap_or(24);
        Size::new(w, h)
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
        let inherited = ctx.inherited.inherit(self.style.as_style());
        if !inherited.disabled {
            let _ = ctx.next_focus_slot(rect);
        }

        let content = rect.inset(self.style.as_style().padding);
        let track_h = 6u32;
        let cy = content.top().saturating_add((content.size.height / 2) as i32);
        let track_left = content.left().saturating_add(9);
        let track_w = content.size.width.saturating_sub(18);
        let track_rect = Rect::new(track_left, cy.saturating_sub(3), track_w, track_h);

        // Track background
        ctx.renderer.draw_rounded_rect(
            track_rect,
            3,
            Some(ctx.theme.color(ColorToken::Border)),
            None,
        )?;

        // Compute filled width ratio (pure 32-bit math)
        let val = (self.value_fn)(state).clamp(self.min, self.max);
        let range = self.max.abs_diff(self.min).max(1);
        let delta = val.abs_diff(self.min);
        let fill_w = if delta <= u32::MAX / track_w.max(1) {
            (delta * track_w) / range
        } else {
            (delta / range) * track_w + ((delta % range) * track_w) / range
        };

        if fill_w > 0 {
            let active_rect = Rect::new(track_left, cy.saturating_sub(3), fill_w, track_h);
            ctx.renderer.draw_rounded_rect(
                active_rect,
                3,
                Some(ctx.theme.color(ColorToken::Primary)),
                None,
            )?;
        }

        // Antialiased circular thumb
        let thumb_x = track_left.saturating_add(fill_w as i32);
        ctx.renderer.draw_circle(
            Point::new(thumb_x, cy),
            8,
            Some(ctx.theme.color(ColorToken::Surface)),
            Some((2, ctx.theme.color(ColorToken::Primary))),
        )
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

        let apply_val = |state: &mut State, v: i32, ctx: &mut EventCtx<'_>| -> EventResult<Msg> {
            if let Some(f) = self.on_change_state {
                f(state, v);
                ctx.changed = true;
            }
            EventResult::consumed_or_emit(self.on_change.map(|f| f(v)))
        };

        match ctx.handle_edit_nav(is_focused, event) {
            EditNavAction::Handled => return EventResult::Consumed,
            EditNavAction::Adjust(delta) => {
                let cur = (self.value_fn)(state);
                let next = cur
                    .saturating_add(i32::from(delta).saturating_mul(self.step))
                    .clamp(self.min, self.max);
                return apply_val(state, next, ctx);
            }
            EditNavAction::Ignored => {}
        }

        match event {
            UiEvent::Pointer(PointerEvent::PressDown(pos)) if rect.contains(pos) => {
                self.dragging = true;
                ctx.focus.set_current(slot);
                ctx.changed = true;
                let v = self.value_from_x(rect, pos.x);
                apply_val(state, v, ctx)
            }
            UiEvent::Pointer(PointerEvent::DragStart { start, current }) if rect.contains(start) => {
                self.dragging = true;
                ctx.changed = true;
                let v = self.value_from_x(rect, current.x);
                apply_val(state, v, ctx)
            }
            UiEvent::Pointer(PointerEvent::DragMove { current, .. }) if self.dragging => {
                ctx.changed = true;
                let v = self.value_from_x(rect, current.x);
                apply_val(state, v, ctx)
            }
            UiEvent::Pointer(
                PointerEvent::PressUp(_) | PointerEvent::DragEnd { .. } | PointerEvent::Cancel,
            ) => {
                if self.dragging {
                    self.dragging = false;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }
}
