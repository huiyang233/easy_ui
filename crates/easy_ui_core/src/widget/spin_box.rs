//! Industrial numeric stepper `SpinBox` (`[-]  value [unit]  [+]`) with touch repeat,
//! rotary encoder edit mode, fixed-point decimals, and zero `core::fmt` overhead.

use crate::geometry::{Edges, Point, Rect, Size};
use crate::input::{EventResult, PointerEvent, UiEvent};
use crate::layout::{EditNavAction, EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::text_input::TextBuf;
use crate::widget::traits::Widget;

/// Industrial numeric stepper widget (`[-]  value [unit]  [+]`), zero heap, zero `core::fmt`.
///
/// Supports touch clicks, long-press auto-repeat on `-`/`+`, optional fixed-point decimal display
/// (e.g., `235` with `.decimals(1)` renders as `"23.5"`), unit suffix (e.g., `" C"`, `" %"`),
/// and rotary encoder edit mode (`Confirm` -> `Adjust` -> `Back`/`Confirm`).
pub struct SpinBox<'a, State, Msg, S: StyleRef = Style> {
    value_fn: fn(&State) -> i32,
    min: i32,
    max: i32,
    step: i32,
    decimals: u8,
    unit: Option<&'a str>,
    on_change: Option<fn(i32) -> Msg>,
    on_change_state: Option<fn(&mut State, i32)>,
    style: S,
}

impl<'a, State, Msg> SpinBox<'a, State, Msg, Style> {
    /// Creates a numeric spin box with value range `[min, max]` and default step `1`.
    #[must_use]
    pub const fn new(value_fn: fn(&State) -> i32, min: i32, max: i32) -> Self {
        Self {
            value_fn,
            min,
            max,
            step: 1,
            decimals: 0,
            unit: None,
            on_change: None,
            on_change_state: None,
            style: Style::new()
                .padding(Edges::all(2))
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6),
        }
    }
}

impl<'a, State, Msg, S: StyleRef> SpinBox<'a, State, Msg, S> {
    /// Replaces the spin box's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> SpinBox<'a, State, Msg, &'static Style> {
        SpinBox {
            value_fn: self.value_fn,
            min: self.min,
            max: self.max,
            step: self.step,
            decimals: self.decimals,
            unit: self.unit,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            style,
        }
    }

    /// Sets the step increment per button tap or encoder detent (clamped to `>= 1`).
    #[must_use]
    pub const fn step(mut self, step: i32) -> Self {
        self.step = if step <= 0 { 1 } else { step };
        self
    }

    /// Sets fixed-point decimal places (e.g., `decimals(1)` formats `235` as `"23.5"` with zero floats).
    #[must_use]
    pub const fn decimals(mut self, decimals: u8) -> Self {
        self.decimals = decimals;
        self
    }

    /// Sets an optional unit suffix appended to the formatted number (e.g., `" V"`, `" C"`, `"%"`).
    #[must_use]
    pub const fn unit(mut self, unit: &'a str) -> Self {
        self.unit = Some(unit);
        self
    }

    /// Binds a strongly-typed message constructor emitted when the value changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(i32) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Binds a callback that mutates `&mut State` directly when the value changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, i32)) -> Self {
        self.on_change_state = Some(f);
        self
    }

    #[inline]
    fn button_rects(content: Rect) -> (Rect, Rect, Rect) {
        let btn_w = content.size.height.clamp(20, 36).min(content.size.width / 3);
        let minus = Rect::new(content.left(), content.top(), btn_w, content.size.height);
        let plus = Rect::new(
            content.right().saturating_sub(btn_w as i32),
            content.top(),
            btn_w,
            content.size.height,
        );
        let mid_w = content.size.width.saturating_sub(btn_w.saturating_mul(2));
        let mid = Rect::new(
            content.left().saturating_add(btn_w as i32),
            content.top(),
            mid_w,
            content.size.height,
        );
        (minus, mid, plus)
    }

    fn format_value(&self, val: i32) -> TextBuf<24> {
        let mut buf = TextBuf::<24>::new();
        if self.decimals > 0 {
            let _ = buf.push_fixed(val, self.decimals);
        } else {
            let _ = buf.push_i32(val);
        }
        if let Some(u) = self.unit {
            let _ = buf.push_str(u);
        }
        buf
    }

    fn apply_step(&self, state: &mut State, delta: i32, ctx: &mut EventCtx<'_>) -> EventResult<Msg> {
        let cur = (self.value_fn)(state);
        let next = cur
            .saturating_add(delta.saturating_mul(self.step))
            .clamp(self.min, self.max);
        if next == cur {
            return EventResult::Consumed;
        }
        if let Some(f) = self.on_change_state {
            f(state, next);
            ctx.changed = true;
        }
        EventResult::consumed_or_emit(self.on_change.map(|f| f(next)))
    }
}

impl<'a, State, Msg> Styled for SpinBox<'a, State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<'a, State, Msg, S: StyleRef> Widget<State, Msg> for SpinBox<'a, State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let w = style
            .width
            .resolve(available.width)
            .unwrap_or(available.width.min(140));
        let h = style.height.resolve(available.height).unwrap_or(32);
        Size::new(w, h)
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
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let is_focused = if !inherited.disabled {
            ctx.next_focus_slot(rect)
        } else {
            false
        };

        let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
        let (minus_rect, mid_rect, plus_rect) = Self::button_rects(content);
        let val = (self.value_fn)(state).clamp(self.min, self.max);
        let is_editing = is_focused && ctx.focus.is_editing();

        let btn_bg = ctx.theme.color(ColorToken::Background);
        let text_col = if inherited.disabled {
            ctx.theme.color(ColorToken::TextMuted)
        } else {
            inherited.resolved_text_color(ctx.theme)
        };
        let muted = ctx.theme.color(ColorToken::TextMuted);
        let primary = ctx.theme.color(ColorToken::Primary);

        // Minus button
        ctx.renderer
            .draw_rounded_rect(minus_rect, 4, Some(btn_bg), None)?;
        let minus_sz = ctx.measure_text("-", inherited.font);
        let mx = minus_rect
            .left()
            .saturating_add((minus_rect.size.width.saturating_sub(minus_sz.width) / 2) as i32);
        let my = minus_rect
            .top()
            .saturating_add((minus_rect.size.height.saturating_sub(minus_sz.height) / 2) as i32);
        ctx.draw_text(
            Point::new(mx, my),
            "-",
            inherited.font,
            if val > self.min && !inherited.disabled {
                text_col
            } else {
                muted
            },
        )?;

        // Plus button
        ctx.renderer
            .draw_rounded_rect(plus_rect, 4, Some(btn_bg), None)?;
        let plus_sz = ctx.measure_text("+", inherited.font);
        let px = plus_rect
            .left()
            .saturating_add((plus_rect.size.width.saturating_sub(plus_sz.width) / 2) as i32);
        let py = plus_rect
            .top()
            .saturating_add((plus_rect.size.height.saturating_sub(plus_sz.height) / 2) as i32);
        ctx.draw_text(
            Point::new(px, py),
            "+",
            inherited.font,
            if val < self.max && !inherited.disabled {
                text_col
            } else {
                muted
            },
        )?;

        // Center value
        let buf = self.format_value(val);
        let text = buf.as_str();
        let val_sz = ctx.measure_text(text, inherited.font);
        let vx = mid_rect
            .left()
            .saturating_add((mid_rect.size.width.saturating_sub(val_sz.width) / 2) as i32);
        let vy = mid_rect
            .top()
            .saturating_add((mid_rect.size.height.saturating_sub(val_sz.height) / 2) as i32);
        let pushed = ctx.renderer.push_clip(mid_rect);
        let draw_res = ctx.draw_text(
            Point::new(vx, vy),
            text,
            inherited.font,
            if is_editing { primary } else { text_col },
        );
        if pushed {
            ctx.renderer.pop_clip();
        }
        draw_res
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        if inherited.disabled {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = ctx.next_focus_slot();

        match ctx.handle_edit_nav(is_focused, event) {
            EditNavAction::Handled => return EventResult::Consumed,
            EditNavAction::Adjust(delta) => {
                return self.apply_step(state, i32::from(delta), ctx);
            }
            EditNavAction::Ignored => {}
        }

        let content = rect.inset(style.padding);
        let (minus_rect, _mid, plus_rect) = Self::button_rects(content);

        match event {
            UiEvent::Pointer(PointerEvent::Click(pos) | PointerEvent::LongPressRepeat(pos)) => {
                if minus_rect.contains(pos) {
                    ctx.focus.set_current(slot);
                    ctx.changed = true;
                    return self.apply_step(state, -1, ctx);
                }
                if plus_rect.contains(pos) {
                    ctx.focus.set_current(slot);
                    ctx.changed = true;
                    return self.apply_step(state, 1, ctx);
                }
                if rect.contains(pos) {
                    ctx.focus.set_current(slot);
                    ctx.changed = true;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::Scroll(delta)) if is_focused && delta != 0 => {
                let dir = if delta > 0 { 1 } else { -1 };
                self.apply_step(state, dir, ctx)
            }
            _ => EventResult::Ignored,
        }
    }
}
