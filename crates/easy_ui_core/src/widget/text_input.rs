//! Zero-allocation fixed-capacity `TextBuf<N>` buffer (with zero-`core::fmt` numeric formatters)
//! and `TextInput` widget (with integrated floating virtual keyboard and `.static_style(&'static Style)`).

use crate::geometry::{CompactRect, Edges, Point, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{Border, Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::keyboard::{InputMode, KeyAction, KeyboardLabels, TextKbPage, VirtualKeyboard};
use crate::widget::traits::Widget;

/// Zero-allocation fixed-capacity UTF-8 text buffer (suitable for `no_std` input state and zero-`core::fmt` formatting).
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
        let _ = buf.push_str(s);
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

    /// Remaining byte capacity.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        N.saturating_sub(self.len)
    }

    /// Whether the buffer is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    fn push_ascii_byte(&mut self, b: u8) -> bool {
        if let Some(slot) = self.bytes.get_mut(self.len) {
            *slot = b;
            self.len = self.len.saturating_add(1);
            true
        } else {
            false
        }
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

    /// Append a UTF-8 string slice (safely truncating at UTF-8 boundaries if capacity is exceeded).
    /// Returns `true` if the entire string fit without truncation.
    pub fn push_str(&mut self, s: &str) -> bool {
        let bytes = s.as_bytes();
        if let Some(end) = self.len.checked_add(bytes.len())
            && let Some(dst) = self.bytes.get_mut(self.len..end)
        {
            dst.copy_from_slice(bytes);
            self.len = end;
            return true;
        }
        for ch in s.chars() {
            if !self.push_char(ch) {
                return false;
            }
        }
        true
    }

    /// Append an unsigned 32-bit decimal integer with zero `core::fmt` Flash overhead.
    pub fn push_u32(&mut self, val: u32) -> bool {
        self.push_u32_padded(val, 1, b'0')
    }

    /// Append an unsigned 32-bit decimal integer left-padded to `min_width` with ASCII byte `pad` (e.g., `push_u32_padded(5, 2, b'0')` -> `"05"`).
    pub fn push_u32_padded(&mut self, mut val: u32, min_width: usize, pad: u8) -> bool {
        let pad_byte = if pad.is_ascii() { pad } else { b' ' };
        let mut digits = [0u8; 10];
        let mut dlen = 0usize;
        if val == 0 {
            digits[0] = b'0';
            dlen = 1;
        } else {
            while val > 0 && dlen < digits.len() {
                if let Some(slot) = digits.get_mut(dlen) {
                    *slot = b'0' + (val % 10) as u8;
                    dlen = dlen.saturating_add(1);
                }
                val /= 10;
            }
        }
        let mut ok = true;
        let pad_count = min_width.saturating_sub(dlen);
        for _ in 0..pad_count {
            ok &= self.push_ascii_byte(pad_byte);
        }
        while dlen > 0 {
            dlen = dlen.saturating_sub(1);
            if let Some(&b) = digits.get(dlen) {
                ok &= self.push_ascii_byte(b);
            }
        }
        ok
    }

    /// Append a signed 32-bit decimal integer with zero `core::fmt` Flash overhead.
    pub fn push_i32(&mut self, val: i32) -> bool {
        let mut ok = true;
        if val < 0 {
            ok &= self.push_ascii_byte(b'-');
        }
        ok &= self.push_u32(val.unsigned_abs());
        ok
    }

    /// Append a fixed-point decimal number with zero floats and zero `core::fmt` overhead.
    ///
    /// Example: `push_fixed(254, 1)` writes `"25.4"`, `push_fixed(-5, 2)` writes `"-0.05"`.
    pub fn push_fixed(&mut self, scaled: i32, decimals: u8) -> bool {
        if decimals == 0 {
            return self.push_i32(scaled);
        }
        let dec = decimals.min(9);
        let mut scale = 1u32;
        for _ in 0..dec {
            scale = scale.saturating_mul(10);
        }
        let mut ok = true;
        if scaled < 0 {
            ok &= self.push_ascii_byte(b'-');
        }
        let mag = scaled.unsigned_abs();
        let whole = mag / scale;
        let frac = mag % scale;
        ok &= self.push_u32(whole);
        ok &= self.push_ascii_byte(b'.');
        ok &= self.push_u32_padded(frac, usize::from(dec), b'0');
        ok
    }

    /// Append a 32-bit hexadecimal integer (no `"0x"` prefix) with zero `core::fmt` overhead.
    pub fn push_hex_u32(&mut self, mut val: u32, uppercase: bool) -> bool {
        let alpha_base = if uppercase { b'A' } else { b'a' };
        let mut digits = [0u8; 8];
        let mut dlen = 0usize;
        if val == 0 {
            digits[0] = b'0';
            dlen = 1;
        } else {
            while val > 0 && dlen < digits.len() {
                let nib = (val & 0x0F) as u8;
                let ch = if nib < 10 {
                    b'0' + nib
                } else {
                    alpha_base + (nib - 10)
                };
                if let Some(slot) = digits.get_mut(dlen) {
                    *slot = ch;
                    dlen = dlen.saturating_add(1);
                }
                val >>= 4;
            }
        }
        let mut ok = true;
        while dlen > 0 {
            dlen = dlen.saturating_sub(1);
            if let Some(&b) = digits.get(dlen) {
                ok &= self.push_ascii_byte(b);
            }
        }
        ok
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

impl<const N: usize> core::fmt::Write for TextBuf<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let _ = self.push_str(s);
        Ok(())
    }
}

/// Text input widget (supports full text / numeric keyboard modes, placeholder, password masking,
/// blinking cursor with localized dirty rect, floating virtual keyboard, and `.static_style(&'static Style)`).
pub struct TextInput<'a, State, Msg: Copy, const N: usize = 32, S: StyleRef = Style> {
    buf_fn: fn(&State) -> &TextBuf<N>,
    buf_mut_fn: fn(&mut State) -> &mut TextBuf<N>,
    placeholder: &'a str,
    password: bool,
    on_submit: Option<Msg>,
    on_submit_state: Option<fn(&mut State)>,
    keyboard: VirtualKeyboard,
    last_rect: CompactRect,
    active: bool,
    cursor_blink_ms: u16,
    cursor_visible: bool,
    style: S,
}

impl<'a, State, Msg: Copy, const N: usize> TextInput<'a, State, Msg, N, Style> {
    /// Create a text input widget (defaults to full keyboard mode `InputMode::Text` and ASCII-safe labels).
    #[must_use]
    pub const fn new(
        buf_fn: fn(&State) -> &TextBuf<N>,
        buf_mut_fn: fn(&mut State) -> &mut TextBuf<N>,
    ) -> Self {
        Self {
            buf_fn,
            buf_mut_fn,
            placeholder: "Tap to input...",
            password: false,
            on_submit: None,
            on_submit_state: None,
            keyboard: VirtualKeyboard::new(InputMode::Text),
            last_rect: CompactRect::ZERO,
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
}

impl<'a, State, Msg: Copy, const N: usize, S: StyleRef> TextInput<'a, State, Msg, N, S> {
    /// Replaces this input's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> TextInput<'a, State, Msg, N, &'static Style> {
        TextInput {
            buf_fn: self.buf_fn,
            buf_mut_fn: self.buf_mut_fn,
            placeholder: self.placeholder,
            password: self.password,
            on_submit: self.on_submit,
            on_submit_state: self.on_submit_state,
            keyboard: self.keyboard,
            last_rect: self.last_rect,
            active: self.active,
            cursor_blink_ms: self.cursor_blink_ms,
            cursor_visible: self.cursor_visible,
            style,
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

    /// Set custom Flash-resident special key labels for the floating keyboard (e.g., `&KeyboardLabels::ZH`).
    #[must_use]
    pub const fn keyboard_labels(mut self, labels: &'static KeyboardLabels) -> Self {
        self.keyboard.labels = Some(labels);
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

impl<State, Msg: Copy, const N: usize> Styled for TextInput<'_, State, Msg, N, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg: Copy, const N: usize, S: StyleRef> Widget<State, Msg>
    for TextInput<'_, State, Msg, N, S>
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let line_h = u32::from(ctx.fonts.line_height(inherited.font));
        let default_h = line_h
            .saturating_add(style.padding.vertical())
            .max(32);
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(default_h),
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
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        if !inherited.disabled {
            let _ = ctx.next_focus_slot(rect);
        }
        self.last_rect = CompactRect::from_rect(rect);

        if rect.intersect(ctx.renderer.raster_clip()).is_empty() {
            return Ok(());
        }

        let mut draw_style = *style;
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
        ctx.draw_text(
            Point::new(content.left(), ty),
            display_str,
            inherited.font,
            text_color,
        )?;

        // Draw blinking vertical cursor when active
        if self.active && self.cursor_visible {
            let cursor_x = if buf.is_empty() {
                content.left()
            } else {
                content
                    .left()
                    .saturating_add(ts.width as i32)
                    .saturating_add(1)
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
                self.keyboard.pressed_idx = None;
                ctx.focus.exit_edit();
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::PressDown(pos)) => {
                self.keyboard.show_selection = false;
                if let Some((idx, _)) = self.keyboard.hit_test(root_rect.size, pos) {
                    self.keyboard.pressed_idx = Some(idx);
                    ctx.changed = true;
                }
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::PressUp(_) | PointerEvent::Cancel) => {
                if self.keyboard.pressed_idx.is_some() {
                    self.keyboard.pressed_idx = None;
                    ctx.changed = true;
                }
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) => {
                self.keyboard.pressed_idx = None;
                self.keyboard.show_selection = false;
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
        let inherited = ctx.inherited.inherit(self.style.as_style());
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
        let next = u32::from(self.cursor_blink_ms).saturating_add(dt_ms);
        if next >= 500 {
            self.cursor_blink_ms = (next % 500) as u16;
            self.cursor_visible = !self.cursor_visible;
            true
        } else {
            self.cursor_blink_ms = next as u16;
            false
        }
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        if self.tick(dt_ms) {
            if self.last_rect.is_empty() {
                dirty.mark_full();
            } else {
                dirty.mark_rect(self.last_rect.to_rect());
            }
            true
        } else {
            false
        }
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        if self.active {
            Some(500u32.saturating_sub(u32::from(self.cursor_blink_ms)).max(1))
        } else {
            None
        }
    }
}
