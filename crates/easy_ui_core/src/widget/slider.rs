//! `Slider` widget (supports continuous touch click/drag and stepped encoder/keyboard adjustment).

use crate::geometry::{Point, Rect, Size};
use crate::impl_styled;
use crate::input::{NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::Style;
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Continuous / stepped numeric slider widget.
pub struct Slider<State, Msg> {
    value_fn: fn(&State) -> i32,
    min: i32,
    max: i32,
    step: i32,
    on_change: Option<fn(i32) -> Msg>,
    on_change_state: Option<fn(&mut State, i32)>,
    dragging: bool,
    style: Style,
}

impl<State, Msg> Slider<State, Msg> {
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
        let content = rect.inset(self.style.padding);
        let left = content.left().saturating_add(9);
        let right = content.right().saturating_sub(9);
        let span = right.saturating_sub(left).max(1);
        let rel = x.saturating_sub(left).clamp(0, span);
        let range = i64::from(self.max).saturating_sub(i64::from(self.min));
        if range <= 0 {
            return self.min;
        }
        let val = i64::from(self.min) + (range * i64::from(rel) + i64::from(span) / 2) / i64::from(span);
        val.clamp(i64::from(self.min), i64::from(self.max)) as i32
    }
}

impl_styled!(Slider<State, Msg>, style);

impl<State, Msg> Widget<State, Msg> for Slider<State, Msg> {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let w = self
            .style
            .width
            .resolve(available.width)
            .unwrap_or(available.width.min(180));
        let h = self.style.height.resolve(available.height).unwrap_or(24);
        Size::new(w, h)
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

        let content = rect.inset(self.style.padding);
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

        // Compute filled width ratio
        let val = (self.value_fn)(state).clamp(self.min, self.max);
        let range = (i64::from(self.max) - i64::from(self.min)).max(1);
        let fill_w = (((i64::from(val) - i64::from(self.min)) * i64::from(track_w)) / range) as u32;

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
    ) -> Option<Msg> {
        let inherited = ctx.inherited.inherit(&self.style);
        if inherited.disabled {
            return None;
        }
        let (slot, is_focused) = ctx.next_focus_slot();

        let apply_val = |state: &mut State, v: i32, ctx: &mut EventCtx<'_>| -> Option<Msg> {
            if let Some(f) = self.on_change_state {
                f(state, v);
                ctx.changed = true;
            }
            self.on_change.map(|f| f(v))
        };

        match event {
            // Encoder: Confirm toggles edit mode; Adjust steps the value while editing (or with left/right keys)
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                if ctx.focus.is_editing() {
                    ctx.focus.exit_edit();
                } else {
                    ctx.focus.enter_edit();
                }
                ctx.changed = true;
                None
            }
            UiEvent::Nav(NavEvent::Back) if is_focused && ctx.focus.is_editing() => {
                ctx.focus.exit_edit();
                ctx.changed = true;
                None
            }
            UiEvent::Nav(NavEvent::Adjust(delta)) if is_focused => {
                let cur = (self.value_fn)(state);
                let next = cur
                    .saturating_add(i32::from(delta).saturating_mul(self.step))
                    .clamp(self.min, self.max);
                apply_val(state, next, ctx)
            }
            UiEvent::Pointer(PointerEvent::PressDown(pos)) if rect.contains(pos) => {
                self.dragging = true;
                ctx.focus.set_current(slot);
                ctx.changed = true;
                ctx.consume();
                let v = self.value_from_x(rect, pos.x);
                apply_val(state, v, ctx)
            }
            UiEvent::Pointer(PointerEvent::DragStart { start, current }) if rect.contains(start) => {
                self.dragging = true;
                ctx.changed = true;
                ctx.consume();
                let v = self.value_from_x(rect, current.x);
                apply_val(state, v, ctx)
            }
            UiEvent::Pointer(PointerEvent::DragMove { current, .. }) if self.dragging => {
                ctx.changed = true;
                ctx.consume();
                let v = self.value_from_x(rect, current.x);
                apply_val(state, v, ctx)
            }
            UiEvent::Pointer(
                PointerEvent::PressUp(_) | PointerEvent::DragEnd { .. } | PointerEvent::Cancel,
            ) => {
                if self.dragging {
                    self.dragging = false;
                    ctx.consume();
                }
                None
            }
            _ => None,
        }
    }
}
