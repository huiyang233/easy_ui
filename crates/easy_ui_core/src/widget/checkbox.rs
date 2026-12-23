//! `Checkbox` widget (anti-aliased rounded box + SDF checkmark + zero-copy label).

use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::{Style, StyleRef, Styled};
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Checkbox widget (supports `.static_style(&'static Style)`).
pub struct Checkbox<'a, State, Msg, S: StyleRef = Style> {
    label: &'a str,
    checked_fn: fn(&State) -> bool,
    on_toggle: Option<fn(bool) -> Msg>,
    on_toggle_state: Option<fn(&mut State, bool)>,
    style: S,
}

impl<'a, State, Msg> Checkbox<'a, State, Msg, Style> {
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
}

impl<'a, State, Msg, S: StyleRef> Checkbox<'a, State, Msg, S> {
    /// Replaces the checkbox's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> Checkbox<'a, State, Msg, &'static Style> {
        Checkbox {
            label: self.label,
            checked_fn: self.checked_fn,
            on_toggle: self.on_toggle,
            on_toggle_state: self.on_toggle_state,
            style,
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

impl<State, Msg> Styled for Checkbox<'_, State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Checkbox<'_, State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, _available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let box_sz = 18u32;
        let inherited = ctx.inherited.inherit(style);
        let ts = ctx.measure_text(self.label, inherited.font);
        Size::new(
            box_sz
                .saturating_add(8)
                .saturating_add(ts.width)
                .saturating_add(style.padding.horizontal()),
            box_sz
                .max(ts.height)
                .saturating_add(style.padding.vertical()),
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

        let content = rect.inset(style.padding);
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
        let inherited = ctx.inherited.inherit(self.style.as_style());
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
