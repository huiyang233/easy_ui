//! `Checkbox` widget (anti-aliased rounded box + SDF checkmark + zero-copy label).

use crate::geometry::{Point, Rect, Size};
use crate::impl_styled;
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::Style;
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Checkbox widget.
pub struct Checkbox<'a, State, Msg> {
    label: &'a str,
    checked_fn: fn(&State) -> bool,
    on_toggle: Option<fn(bool) -> Msg>,
    on_toggle_state: Option<fn(&mut State, bool)>,
    style: Style,
}

impl<'a, State, Msg> Checkbox<'a, State, Msg> {
    /// Creates a checkbox widget.
    #[must_use]
    pub const fn new(label: &'a str, checked_fn: fn(&State) -> bool) -> Self {
        Self {
            label,
            checked_fn,
            on_toggle: None,
            on_toggle_state: None,
            style: Style::new(),
        }
    }

    /// Binds a message constructor invoked when the checked state toggles.
    #[must_use]
    pub const fn on_toggle(mut self, f: fn(bool) -> Msg) -> Self {
        self.on_toggle = Some(f);
        self
    }

    /// Binds a callback that mutates `&mut State` directly when the checked state toggles.
    #[must_use]
    pub const fn on_toggle_state(mut self, f: fn(&mut State, bool)) -> Self {
        self.on_toggle_state = Some(f);
        self
    }
}

impl_styled!(Checkbox<'a, State, Msg>, style);

impl<State, Msg> Widget<State, Msg> for Checkbox<'_, State, Msg> {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, _available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let box_sz = 18u32;
        let inherited = ctx.inherited.inherit(&self.style);
        let ts = ctx.measure_text(self.label, inherited.font);
        Size::new(
            box_sz
                .saturating_add(8)
                .saturating_add(ts.width)
                .saturating_add(self.style.padding.horizontal()),
            box_sz
                .max(ts.height)
                .saturating_add(self.style.padding.vertical()),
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

        let content = rect.inset(self.style.padding);
        let box_sz = 18u32;
        let by = content
            .top()
            .saturating_add((content.size.height.saturating_sub(box_sz) / 2) as i32);
        let box_rect = Rect::new(content.left(), by, box_sz, box_sz);
        let checked = (self.checked_fn)(state);

        if checked {
            ctx.renderer.draw_rounded_rect(
                box_rect,
                4,
                Some(ctx.theme.color(ColorToken::Primary)),
                None,
            )?;
            // Draw the checkmark "✓" using two anti-aliased SDF line segments
            let check_color = ctx.theme.color(ColorToken::OnPrimary);
            let p0 = Point::new(box_rect.left().saturating_add(4), box_rect.top().saturating_add(9));
            let p1 = Point::new(box_rect.left().saturating_add(7), box_rect.top().saturating_add(13));
            let p2 = Point::new(box_rect.left().saturating_add(14), box_rect.top().saturating_add(5));
            ctx.renderer.draw_line(p0, p1, 2, check_color)?;
            ctx.renderer.draw_line(p1, p2, 2, check_color)?;
        } else {
            ctx.renderer.draw_rounded_rect(
                box_rect,
                4,
                Some(ctx.theme.color(ColorToken::Surface)),
                Some((2, ctx.theme.color(ColorToken::Border))),
            )?;
        }

        let ts = ctx.measure_text(self.label, inherited.font);
        let tx = box_rect.right().saturating_add(8);
        let ty = content
            .top()
            .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
        ctx.draw_text(
            Point::new(tx, ty),
            self.label,
            inherited.font,
            inherited.resolved_text_color(ctx.theme),
        )
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let inherited = ctx.inherited.inherit(&self.style);
        if inherited.disabled {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = ctx.next_focus_slot();
        let next = !(self.checked_fn)(state);

        match event {
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                if let Some(f) = self.on_toggle_state {
                    f(state, next);
                    ctx.changed = true;
                }
                EventResult::consumed_or_emit(self.on_toggle.map(|f| f(next)))
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) if rect.contains(pos) => {
                ctx.focus.set_current(slot);
                if let Some(f) = self.on_toggle_state {
                    f(state, next);
                }
                ctx.changed = true;
                EventResult::consumed_or_emit(self.on_toggle.map(|f| f(next)))
            }
            _ => EventResult::Ignored,
        }
    }
}
