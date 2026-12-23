//! `Radio` button widget (256-level antialiased concentric rings + strongly-typed enum value binding).

use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::{Style, StyleRef, Styled};
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Strongly-typed radio button widget (supports `.static_style(&'static Style)`).
pub struct Radio<'a, State, Val: Copy + PartialEq, Msg, S: StyleRef = Style> {
    label: &'a str,
    value: Val,
    selected_fn: fn(&State) -> Val,
    on_select: Option<fn(Val) -> Msg>,
    on_select_state: Option<fn(&mut State, Val)>,
    style: S,
}

impl<'a, State, Val: Copy + PartialEq, Msg> Radio<'a, State, Val, Msg, Style> {
    /// Create a radio button option.
    #[must_use]
    pub const fn new(label: &'a str, value: Val, selected_fn: fn(&State) -> Val) -> Self {
        Self {
            label,
            value,
            selected_fn,
            on_select: None,
            on_select_state: None,
            style: Style::new(),
        }
    }
}

impl<'a, State, Val: Copy + PartialEq, Msg, S: StyleRef> Radio<'a, State, Val, Msg, S> {
    /// Replaces the radio button's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> Radio<'a, State, Val, Msg, &'static Style> {
        Radio {
            label: self.label,
            value: self.value,
            selected_fn: self.selected_fn,
            on_select: self.on_select,
            on_select_state: self.on_select_state,
            style,
        }
    }

    /// Bind a strongly-typed message to emit when this option is selected.
    #[must_use]
    pub const fn on_select(mut self, f: fn(Val) -> Msg) -> Self {
        self.on_select = Some(f);
        self
    }

    /// Bind a callback to mutate `&mut State` directly when this option is selected.
    #[must_use]
    pub const fn on_select_state(mut self, f: fn(&mut State, Val)) -> Self {
        self.on_select_state = Some(f);
        self
    }
}

impl<State, Val: Copy + PartialEq, Msg> Styled for Radio<'_, State, Val, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Val: Copy + PartialEq, Msg, S: StyleRef> Widget<State, Msg>
    for Radio<'_, State, Val, Msg, S>
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, _available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let dot_d = 18u32;
        let inherited = ctx.inherited.inherit(style);
        let ts = ctx.measure_text(self.label, inherited.font);
        Size::new(
            dot_d
                .saturating_add(8)
                .saturating_add(ts.width)
                .saturating_add(style.padding.horizontal()),
            dot_d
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
        let cx = content.left().saturating_add(9);
        let cy = content.top().saturating_add((content.size.height / 2) as i32);
        let selected = (self.selected_fn)(state) == self.value;

        let border_color = if selected {
            ctx.theme.color(ColorToken::Primary)
        } else {
            ctx.theme.color(ColorToken::Border)
        };
        ctx.renderer.draw_circle(
            Point::new(cx, cy),
            9,
            Some(ctx.theme.color(ColorToken::Surface)),
            Some((2, border_color)),
        )?;

        if selected {
            ctx.renderer.draw_circle(
                Point::new(cx, cy),
                5,
                Some(ctx.theme.color(ColorToken::Primary)),
                None,
            )?;
        }

        let ts = ctx.measure_text(self.label, inherited.font);
        let tx = content.left().saturating_add(24);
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

        match event {
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                if let Some(f) = self.on_select_state {
                    f(state, self.value);
                    ctx.changed = true;
                }
                EventResult::consumed_or_emit(self.on_select.map(|f| f(self.value)))
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) if rect.contains(pos) => {
                ctx.focus.set_current(slot);
                if let Some(f) = self.on_select_state {
                    f(state, self.value);
                }
                ctx.changed = true;
                EventResult::consumed_or_emit(self.on_select.map(|f| f(self.value)))
            }
            _ => EventResult::Ignored,
        }
    }
}
