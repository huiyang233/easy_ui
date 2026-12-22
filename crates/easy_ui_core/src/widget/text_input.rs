//! Zero-allocation fixed-capacity `TextBuf<N>` buffer and `TextInput` widget (with integrated floating virtual keyboard).

use crate::geometry::{Edges, Point, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::{Border, Style, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::keyboard::{InputMode, KeyAction, TextKbPage, VirtualKeyboard};
use crate::widget::traits::Widget;

/// Zero-allocation fixed-capacity UTF-8 text buffer (suitable for `no_std` input state storage).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextBuf<const N: usize = 32> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Default for TextBuf<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> TextBuf<N> {
    /// Create an empty text buffer.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    /// Initialize from an existing string slice (safely truncates excess at UTF-8 char boundaries without panicking).
    #[must_use]
    pub fn from_str_truncated(s: &str) -> Self {
        let mut buf = Self::new();
        for ch in s.chars() {
            if !buf.push_char(ch) {
                break;
            }
        }
        buf
    }

    /// Read the current text as `&str` (zero-copy).
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.bytes
            .get(..self.len)
            .and_then(|s| core::str::from_utf8(s).ok())
            .unwrap_or("")
    }

    /// Current byte length.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether the buffer is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Append a single UTF-8 character; returns `false` without panicking if capacity is full.
    pub fn push_char(&mut self, ch: char) -> bool {
        let mut enc = [0u8; 4];
        let s = ch.encode_utf8(&mut enc);
        let needed = s.len();
        let Some(end) = self.len.checked_add(needed) else {
            return false;
        };
        if let Some(dst) = self.bytes.get_mut(self.len..end) {
            dst.copy_from_slice(s.as_bytes());
            self.len = end;
            true
        } else {
            false
        }
    }

    /// Remove the last complete UTF-8 character.
    pub fn pop_char(&mut self) -> bool {
        if self.len == 0 {
            return false;
        }
        let mut new_len = self.len.saturating_sub(1);
        while new_len > 0 {
            if let Some(&b) = self.bytes.get(new_len)
                && (b & 0xC0) != 0x80
            {
                break;
            }
            new_len = new_len.saturating_sub(1);
        }
        self.len = new_len;
        true
    }

    /// Clear all contents.
    pub fn clear(&mut self) {
        self.len = 0;
    }
}

/// Text input widget (supports full text / numeric keyboard modes, placeholder, password masking, blinking cursor, and floating virtual keyboard).
pub struct TextInput<'a, State, Msg: Copy, const N: usize = 32> {
    buf_fn: fn(&State) -> &TextBuf<N>,
    buf_mut_fn: fn(&mut State) -> &mut TextBuf<N>,
    placeholder: &'a str,
    password: bool,
    on_submit: Option<Msg>,
    on_submit_state: Option<fn(&mut State)>,
    keyboard: VirtualKeyboard,
    active: bool,
    cursor_blink_ms: u32,
    cursor_visible: bool,
    style: Style,
}

impl<'a, State, Msg: Copy, const N: usize> TextInput<'a, State, Msg, N> {
    /// Create a text input widget (defaults to full keyboard mode `InputMode::Text`).
    #[must_use]
    pub const fn new(
        buf_fn: fn(&State) -> &TextBuf<N>,
        buf_mut_fn: fn(&mut State) -> &mut TextBuf<N>,
    ) -> Self {
        Self {
            buf_fn,
            buf_mut_fn,
            placeholder: "点击输入...",
            password: false,
            on_submit: None,
            on_submit_state: None,
            keyboard: VirtualKeyboard::new(InputMode::Text),
            active: false,
            cursor_blink_ms: 0,
            cursor_visible: true,
            style: Style::new()
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6)
                .padding(Edges::xy(10, 6)),
        }
    }

    /// Set the input mode (`InputMode::Text` full keyboard or `InputMode::Numeric` numeric keypad).
    #[must_use]
    pub const fn mode(mut self, mode: InputMode) -> Self {
        self.keyboard.mode = mode;
        self
    }

    /// Set a custom height for the floating soft keyboard overlay (e.g., `116.px()` on 240x240 screens).
    #[must_use]
    pub const fn keyboard_height(mut self, height: crate::geometry::Px) -> Self {
        self.keyboard.height = Some(height.0);
        self
    }

    /// Set placeholder text shown when empty.
    #[must_use]
    pub const fn placeholder(mut self, text: &'a str) -> Self {
        self.placeholder = text;
        self
    }

    /// Enable or disable password masking (displays `*`).
    #[must_use]
    pub const fn password(mut self, enabled: bool) -> Self {
        self.password = enabled;
        self
    }

    /// Bind a strongly-typed message to emit when the keyboard Done key is pressed.
    #[must_use]
    pub const fn on_submit(mut self, msg: Msg) -> Self {
        self.on_submit = Some(msg);
        self
    }

    /// Bind a callback to mutate `&mut State` directly when the keyboard Done key is pressed.
    #[must_use]
    pub const fn on_submit_state(mut self, f: fn(&mut State)) -> Self {
        self.on_submit_state = Some(f);
        self
    }

    /// Whether the input box is currently active (virtual keyboard open).
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    fn apply_key_action(
        &mut self,
        state: &mut State,
        action: KeyAction,
        ctx: &mut EventCtx<'_>,
    ) -> Option<Msg> {
        self.cursor_blink_ms = 0;
        self.cursor_visible = true;
        ctx.changed = true;

        match action {
            KeyAction::Char(ch) => {
                if self.keyboard.mode == InputMode::Numeric && !ch.is_ascii_digit() {
                    return None;
                }
                let _ = (self.buf_mut_fn)(state).push_char(ch);
                None
            }
            KeyAction::Backspace => {
                let _ = (self.buf_mut_fn)(state).pop_char();
                None
            }
            KeyAction::Clear => {
                (self.buf_mut_fn)(state).clear();
                None
            }
            KeyAction::ToggleShift => {
                self.keyboard.page = match self.keyboard.page {
                    TextKbPage::Lower => TextKbPage::Upper,
                    TextKbPage::Upper | TextKbPage::Symbols => TextKbPage::Lower,
                };
                None
            }
            KeyAction::ToggleSymbols => {
                self.keyboard.page = match self.keyboard.page {
                    TextKbPage::Symbols => TextKbPage::Lower,
                    TextKbPage::Lower | TextKbPage::Upper => TextKbPage::Symbols,
                };
                self.keyboard.selected_idx = 0;
                None
            }
            KeyAction::Done => {
                self.active = false;
                ctx.focus.exit_edit();
                if let Some(f) = self.on_submit_state {
                    f(state);
                }
                self.on_submit
            }
        }
    }
}

impl<State, Msg: Copy, const N: usize> Styled for TextInput<'_, State, Msg, N> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg: Copy, const N: usize> Widget<State, Msg> for TextInput<'_, State, Msg, N> {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let inherited = ctx.inherited.inherit(&self.style);
        let line_h = u32::from(ctx.fonts.line_height(inherited.font));
        let default_h = line_h
            .saturating_add(self.style.padding.vertical())
            .max(32);
        Size::new(
            self.style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            self.style.height.resolve(available.height).unwrap_or(default_h),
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

        let mut draw_style = self.style;
        if self.active {
            draw_style.border = Some(Border::new(2, ColorValue::Token(ColorToken::Primary)));
        }

        let content = render_box(ctx.renderer, rect, &draw_style, ctx.theme)?;
        let pushed = ctx.renderer.push_clip(content);

        let buf = (self.buf_fn)(state);
        let text_color = if buf.is_empty() {
            ctx.theme.color(ColorToken::TextMuted)
        } else {
            inherited.resolved_text_color(ctx.theme)
        };

        let mask_bytes = [b'*'; N];
        let display_str = if buf.is_empty() {
            self.placeholder
        } else if self.password {
            let char_count = buf.as_str().chars().count().min(N);
            mask_bytes
                .get(..char_count)
                .and_then(|s| core::str::from_utf8(s).ok())
                .unwrap_or("")
        } else {
            buf.as_str()
        };

        let ts = ctx.measure_text(display_str, inherited.font);
        let ty = content
            .top()
            .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
        ctx.draw_text(Point::new(content.left(), ty), display_str, inherited.font, text_color)?;

        // Draw blinking vertical cursor when active
        if self.active && self.cursor_visible {
            let cursor_x = if buf.is_empty() {
                content.left()
            } else {
                content.left().saturating_add(ts.width as i32).saturating_add(1)
            };
            let cursor_h = ts.height.max(14);
            let cursor_y = content
                .top()
                .saturating_add((content.size.height.saturating_sub(cursor_h) / 2) as i32);
            ctx.renderer.fill_rect(
                Rect::new(cursor_x, cursor_y, 2, cursor_h),
                ctx.theme.color(ColorToken::Primary),
            )?;
        }

        if pushed {
            ctx.renderer.pop_clip();
        }
        Ok(())
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        _state: &State,
        _rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if !self.active {
            return Ok(());
        }
        self.keyboard.render(ctx)
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        root_rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if !self.active {
            return EventResult::Ignored;
        }

        match event {
            // Encoder: rotate to select a key on the virtual keyboard, press Confirm to input it, press Back to close
            UiEvent::Nav(NavEvent::Adjust(delta)) => {
                self.keyboard.move_selection(delta);
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Nav(NavEvent::Confirm) => {
                if let Some(action) = self.keyboard.selected_action() {
                    let msg = self.apply_key_action(state, action, ctx);
                    return EventResult::consumed_or_emit(msg);
                }
                EventResult::Consumed
            }
            UiEvent::Nav(NavEvent::Back) => {
                self.active = false;
                ctx.focus.exit_edit();
                ctx.changed = true;
                EventResult::Consumed
            }
            // Touch: tap virtual keyboard keys to input; tap outside the keyboard to dismiss it
            UiEvent::Pointer(PointerEvent::Click(pos)) => {
                if let Some((idx, action)) = self.keyboard.hit_test(root_rect.size, pos) {
                    self.keyboard.selected_idx = idx;
                    let msg = self.apply_key_action(state, action, ctx);
                    return EventResult::consumed_or_emit(msg);
                }
                self.active = false;
                ctx.focus.exit_edit();
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::PressDown(_) | PointerEvent::PressUp(_)) => {
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }

    fn handle_event(
        &mut self,
        _state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let inherited = ctx.inherited.inherit(&self.style);
        if inherited.disabled {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = ctx.next_focus_slot();

        if self.active {
            return EventResult::Ignored;
        }

        match event {
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                self.active = true;
                self.cursor_blink_ms = 0;
                self.cursor_visible = true;
                ctx.focus.enter_edit();
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) if rect.contains(pos) => {
                self.active = true;
                self.cursor_blink_ms = 0;
                self.cursor_visible = true;
                ctx.focus.set_current(slot);
                ctx.focus.enter_edit();
                ctx.changed = true;
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        if !self.active {
            return false;
        }
        self.cursor_blink_ms = self.cursor_blink_ms.saturating_add(dt_ms);
        if self.cursor_blink_ms >= 500 {
            self.cursor_blink_ms = self.cursor_blink_ms.saturating_sub(500);
            self.cursor_visible = !self.cursor_visible;
            true
        } else {
            false
        }
    }
}
