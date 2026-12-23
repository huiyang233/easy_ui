//! Focusable button widget supporting click, long-press, unified `VisualOverride` / `StateStyles`,
//! Flash-resident `&'static Style` (`Button::new_static`), direct state mutation, and box-model rendering.

use crate::geometry::{Edges, Point, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::{
    Background, Border, InheritedStyle, StateStyles, Style, StyleRef, Styled, VisualOverride,
};
use crate::theme::{ColorToken, ColorValue, Theme};
use crate::widget::traits::Widget;

fn apply_visual_override(
    draw_style: &mut Style,
    base_inherited: InheritedStyle,
    theme: &Theme,
    ov: VisualOverride,
) {
    if let Some(bg_ov) = ov.bg {
        let base_bg = draw_style
            .bg
            .map_or_else(|| theme.color(ColorToken::Surface), |b| b.resolve_primary_color(theme));
        draw_style.bg = Some(Background::Solid(ColorValue::Custom(
            bg_ov.resolve_over(base_bg, theme),
        )));
    }
    if let Some(tc_ov) = ov.text_color {
        let base_tc = base_inherited.resolved_text_color(theme);
        draw_style.text_color = Some(ColorValue::Custom(tc_ov.resolve_over(base_tc, theme)));
    }
    if let Some(border_ov) = ov.border {
        let base_bc = draw_style
            .border
            .map_or_else(|| theme.color(ColorToken::Border), |b| b.color.resolve(theme));
        draw_style.border = Some(Border::with_sides(
            u16::from(border_ov.width),
            ColorValue::Custom(border_ov.color.resolve_over(base_bc, theme)),
            border_ov.sides,
        ));
    }
}

/// Interactive button widget supporting `on_click(Msg)`, `on_click_state(|s: &mut State| ...)`,
/// Flash-resident `StateStyles`, and optional `&'static Style` (`Button::new_static`).
#[derive(Clone, Debug)]
pub struct Button<'a, State, Msg: Copy, S: StyleRef = Style> {
    text: &'a str,
    on_click: Option<Msg>,
    on_click_state: Option<fn(&mut State)>,
    on_long_press: Option<Msg>,
    pressed: bool,
    style: S,
    focus_override: VisualOverride,
    state_styles: Option<&'static StateStyles>,
}

impl<'a, State, Msg: Copy> Button<'a, State, Msg, Style> {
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
            focus_override: VisualOverride::new(),
            state_styles: None,
        }
    }
}

impl<'a, State, Msg: Copy> Button<'a, State, Msg, &'static Style> {
    /// Creates a button backed by a Flash-resident `&'static Style` pointer (saves ~56 B RAM per button on 32-bit MCUs).
    #[must_use]
    pub const fn new_static(text: &'a str, style: &'static Style) -> Self {
        Self {
            text,
            on_click: None,
            on_click_state: None,
            on_long_press: None,
            pressed: false,
            style,
            focus_override: VisualOverride::new(),
            state_styles: None,
        }
    }
}

impl<'a, State, Msg: Copy, S: StyleRef> Button<'a, State, Msg, S> {
    /// Replaces the button's style with a Flash-resident `&'static Style` pointer (saves ~58 B RAM on 32-bit MCUs).
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> Button<'a, State, Msg, &'static Style> {
        Button {
            text: self.text,
            on_click: self.on_click,
            on_click_state: self.on_click_state,
            on_long_press: self.on_long_press,
            pressed: self.pressed,
            style,
            focus_override: self.focus_override,
            state_styles: self.state_styles,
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
        self.focus_override.bg = Some(color.into());
        self
    }

    /// Sets the text color when focused.
    #[must_use]
    pub fn focus_text_color(mut self, color: impl Into<ColorValue>) -> Self {
        self.focus_override.text_color = Some(color.into());
        self
    }

    /// Sets the border style when focused.
    #[must_use]
    pub fn focus_border(mut self, width: u16, color: impl Into<ColorValue>) -> Self {
        self.focus_override.border = Some(Border::new(width, color.into()));
        self
    }

    /// Applies focus-state background, text color, and border overrides from a [`Style`].
    #[must_use]
    pub const fn focus_style(mut self, style: Style) -> Self {
        self.focus_override = VisualOverride::from_style(style);
        self
    }

    /// Attaches a Flash-resident [`StateStyles`] bundle for focused, pressed, and disabled overrides.
    #[must_use]
    pub const fn state_styles(mut self, styles: &'static StateStyles) -> Self {
        self.state_styles = Some(styles);
        self
    }
}

impl<State, Msg: Copy> Styled for Button<'_, State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg: Copy, S: StyleRef> Widget<State, Msg> for Button<'_, State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, _available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let text_size = ctx.measure_text(self.text, inherited.font);
        Size::new(
            text_size.width.saturating_add(style.padding.horizontal()),
            text_size.height.saturating_add(style.padding.vertical()),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.as_style().disabled == Some(true) {
            0
        } else {
            1
        }
    }

    fn render<R: Renderer>(
        &mut self,
        _state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let base_style = *self.style.as_style();
        let mut draw_style = base_style;
        let base_inherited = ctx.inherited.inherit(&base_style);
        let is_focused = !base_inherited.disabled && ctx.next_focus_slot(rect);

        if base_inherited.disabled {
            if let Some(states) = self.state_styles {
                apply_visual_override(&mut draw_style, base_inherited, ctx.theme, states.disabled);
            }
        } else {
            if is_focused {
                if let Some(states) = self.state_styles {
                    apply_visual_override(
                        &mut draw_style,
                        base_inherited,
                        ctx.theme,
                        states.focused,
                    );
                }
                if !self.focus_override.is_empty() {
                    apply_visual_override(
                        &mut draw_style,
                        base_inherited,
                        ctx.theme,
                        self.focus_override,
                    );
                }
            }

            if self.pressed {
                if let Some(states) = self.state_styles
                    && !states.pressed.is_empty()
                {
                    apply_visual_override(
                        &mut draw_style,
                        base_inherited,
                        ctx.theme,
                        states.pressed,
                    );
                } else {
                    draw_style.border =
                        Some(Border::new(2, ColorValue::Token(ColorToken::FocusRing)));
                }
            }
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
        let inherited = ctx.inherited.inherit(self.style.as_style());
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
