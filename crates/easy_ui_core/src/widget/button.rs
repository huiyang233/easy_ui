//! Focusable button widget supporting click, long-press, focus overlay tinting, direct state mutation, and unified box-model rendering.

use crate::geometry::{Edges, Point, Rect, Size};
use crate::impl_styled;
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::{Border, Style};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Interactive button widget supporting both `on_click(Msg)` and `on_click_state(|s: &mut State| ...)`.
#[derive(Clone, Debug)]
pub struct Button<'a, State, Msg: Copy> {
    text: &'a str,
    on_click: Option<Msg>,
    on_click_state: Option<fn(&mut State)>,
    on_long_press: Option<Msg>,
    pressed: bool,
    style: Style,
    focus_bg: Option<ColorValue>,
    focus_text_color: Option<ColorValue>,
    focus_border: Option<Border>,
}

impl<'a, State, Msg: Copy> Button<'a, State, Msg> {
    /// Creates a button with default theme styling.
    #[must_use]
    pub const fn new(text: &'a str) -> Self {
        Self {
            text,
            on_click: None,
            on_click_state: None,
            on_long_press: None,
            pressed: false,
            style: Style::new()
                .bg_token(ColorToken::Primary)
                .text_color(ColorValue::Token(ColorToken::OnPrimary))
                .radius(6)
                .padding(Edges::xy(12, 8)),
            focus_bg: None,
            focus_text_color: None,
            focus_border: None,
        }
    }

    /// Binds a strongly-typed message sent on short click or encoder confirm.
    #[must_use]
    pub const fn on_click(mut self, msg: Msg) -> Self {
        self.on_click = Some(msg);
        self
    }

    /// Binds a callback that mutates `&mut State` directly on click or confirm (e.g., `s.nav.push(...)`).
    #[must_use]
    pub const fn on_click_state(mut self, f: fn(&mut State)) -> Self {
        self.on_click_state = Some(f);
        self
    }

    /// Binds a strongly-typed message sent on long press (touch hold or encoder long-confirm).
    #[must_use]
    pub const fn on_long_press(mut self, msg: Msg) -> Self {
        self.on_long_press = Some(msg);
        self
    }

    /// Sets the background color when focused (supports `ColorToken`, `Color`, or `ColorValue::overlay`).
    #[must_use]
    pub fn focus_bg(mut self, color: impl Into<ColorValue>) -> Self {
        self.focus_bg = Some(color.into());
        self
    }

    /// Sets the text color when focused.
    #[must_use]
    pub fn focus_text_color(mut self, color: impl Into<ColorValue>) -> Self {
        self.focus_text_color = Some(color.into());
        self
    }

    /// Sets the border style when focused.
    #[must_use]
    pub fn focus_border(mut self, width: u16, color: impl Into<ColorValue>) -> Self {
        self.focus_border = Some(Border::new(width, color.into()));
        self
    }

    /// Applies focus-state background, text color, and border overrides from a `Style`.
    #[must_use]
    pub const fn focus_style(mut self, style: Style) -> Self {
        self.focus_bg = style.bg;
        self.focus_text_color = style.text_color;
        self.focus_border = style.border;
        self
    }
}

impl_styled!(Button<'a, State, Msg>, style where Msg: Copy);

impl<State, Msg: Copy> Widget<State, Msg> for Button<'_, State, Msg> {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, _available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let inherited = ctx.inherited.inherit(&self.style);
        let text_size = ctx.measure_text(self.text, inherited.font);
        Size::new(
            text_size.width.saturating_add(self.style.padding.horizontal()),
            text_size.height.saturating_add(self.style.padding.vertical()),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.disabled == Some(true) { 0 } else { 1 }
    }

    fn render<R: Renderer>(
        &mut self,
        _state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let mut draw_style = self.style;
        let base_inherited = ctx.inherited.inherit(&self.style);
        let is_focused = !base_inherited.disabled && ctx.next_focus_slot(rect);

        if is_focused {
            if let Some(bg_ov) = self.focus_bg {
                let base_bg = draw_style
                    .bg
                    .map_or_else(|| ctx.theme.color(ColorToken::Surface), |c| c.resolve(ctx.theme));
                draw_style.bg = Some(ColorValue::Custom(bg_ov.resolve_over(base_bg, ctx.theme)));
            }
            if let Some(tc_ov) = self.focus_text_color {
                let base_tc = base_inherited.resolved_text_color(ctx.theme);
                draw_style.text_color =
                    Some(ColorValue::Custom(tc_ov.resolve_over(base_tc, ctx.theme)));
            }
            if let Some(border_ov) = self.focus_border {
                let base_bc = draw_style
                    .border
                    .map_or_else(|| ctx.theme.color(ColorToken::Border), |b| b.color.resolve(ctx.theme));
                draw_style.border = Some(Border::new(
                    border_ov.width,
                    ColorValue::Custom(border_ov.color.resolve_over(base_bc, ctx.theme)),
                ));
            }
        }

        if self.pressed {
            draw_style.border = Some(Border::new(2, ColorValue::Token(ColorToken::FocusRing)));
        }

        let inherited = ctx.inherited.inherit(&draw_style);
        let content = render_box(ctx.renderer, rect, &draw_style, ctx.theme)?;
        let text_size = ctx.measure_text(self.text, inherited.font);
        let tx = content
            .left()
            .saturating_add((content.size.width.saturating_sub(text_size.width) / 2) as i32);
        let ty = content
            .top()
            .saturating_add((content.size.height.saturating_sub(text_size.height) / 2) as i32);
        let color = inherited.resolved_text_color(ctx.theme);
        ctx.draw_text(Point::new(tx, ty), self.text, inherited.font, color)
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

        match event {
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                if let Some(f) = self.on_click_state {
                    f(state);
                    ctx.changed = true;
                }
                EventResult::consumed_or_emit(self.on_click)
            }
            UiEvent::Nav(NavEvent::LongConfirm) if is_focused => {
                EventResult::consumed_or_emit(self.on_long_press)
            }
            UiEvent::Pointer(PointerEvent::PressDown(pos)) => {
                if rect.contains(pos) {
                    self.pressed = true;
                    ctx.focus.set_current(slot);
                    ctx.changed = true;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::PressUp(_) | PointerEvent::Cancel) => {
                if self.pressed {
                    self.pressed = false;
                    ctx.changed = true;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::DragStart { .. }) => {
                if self.pressed {
                    self.pressed = false;
                    ctx.changed = true;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) => {
                if rect.contains(pos) {
                    if let Some(f) = self.on_click_state {
                        f(state);
                        ctx.changed = true;
                    }
                    return EventResult::consumed_or_emit(self.on_click);
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::LongPress(pos)) => {
                if rect.contains(pos) {
                    self.pressed = false;
                    ctx.changed = true;
                    return EventResult::consumed_or_emit(self.on_long_press);
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }
}
