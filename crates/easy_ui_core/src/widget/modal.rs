//! `Modal` overlay dialog widget (translucent backdrop + auto-wrapped text or arbitrary child body layout + focus trapping & automatic focus restoration).

use crate::color::Color;
use crate::geometry::{Point, Px, Rect, Size};
use crate::input::{EventResult, FocusId, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, FontProvider, Renderer};
use crate::style::{FontId, InheritedStyle, Style, StyleRef, Styled};
use crate::theme::{ColorToken, Theme};
use crate::widget::label::for_each_wrapped_line;
use crate::widget::traits::{Widget, min_opt_ms};

/// Zero-cost slot holding either no custom body ([`NoModalBody`], 0 bytes) or an arbitrary
/// child widget tree ([`ModalBody<W>`]) rendered inside a [`Modal`].
pub trait ModalBodySlot<State, Msg> {
    /// Returns `true` when a custom body widget is attached (otherwise `Modal` renders wrapped `message`).
    fn has_body(&self) -> bool;

    /// Returns the number of focusable widgets inside the custom body.
    fn focus_count_body(&self, state: &State) -> usize;

    /// Measures the desired body size inside `available`.
    fn measure_body(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size;

    /// Renders the custom body inside `rect`.
    fn render_body<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;

    /// Renders top-level overlays owned by the custom body (e.g., a `Select` dropdown or virtual keyboard).
    fn render_body_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;

    /// Dispatches an input event to the custom body.
    fn handle_body_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Dispatches a priority overlay event to the custom body.
    fn handle_body_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Advances animations inside the custom body.
    fn tick_body(&mut self, dt_ms: u32) -> bool;

    /// Advances animations inside the custom body and records fine-grained dirty rects.
    fn tick_body_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool;

    /// Returns the earliest animation wakeup timer inside the custom body.
    fn next_tick_body_ms(&self) -> Option<u32>;
}

/// Zero-sized marker indicating a [`Modal`] renders its built-in wrapped `message` text (0 bytes RAM).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoModalBody;

impl<State, Msg> ModalBodySlot<State, Msg> for NoModalBody {
    #[inline]
    fn has_body(&self) -> bool {
        false
    }

    #[inline]
    fn focus_count_body(&self, _state: &State) -> usize {
        0
    }

    #[inline]
    fn measure_body(&self, _state: &State, _available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::ZERO
    }

    #[inline]
    fn render_body<R: Renderer>(
        &mut self,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    #[inline]
    fn render_body_overlay<R: Renderer>(
        &mut self,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    #[inline]
    fn handle_body_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    #[inline]
    fn handle_body_overlay_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    #[inline]
    fn tick_body(&mut self, _dt_ms: u32) -> bool {
        false
    }

    #[inline]
    fn tick_body_dirty(&mut self, _dt_ms: u32, _dirty: &mut DirtyRegion<8>) -> bool {
        false
    }

    #[inline]
    fn next_tick_body_ms(&self) -> Option<u32> {
        None
    }
}

/// Wrapper attaching any [`Widget`] (layouts, images, labels, switches, inputs, etc.) as a [`Modal`] body or custom dialog card.
#[derive(Clone, Debug)]
pub struct ModalBody<W>(pub W);

impl<State, Msg, W: Widget<State, Msg>> ModalBodySlot<State, Msg> for ModalBody<W> {
    #[inline]
    fn has_body(&self) -> bool {
        true
    }

    #[inline]
    fn focus_count_body(&self, state: &State) -> usize {
        self.0.focus_count(state)
    }

    #[inline]
    fn measure_body(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        self.0.measure(state, available, ctx)
    }

    #[inline]
    fn render_body<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.0.render(state, rect, ctx)
    }

    #[inline]
    fn render_body_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.0.render_overlay(state, rect, ctx)
    }

    #[inline]
    fn handle_body_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        self.0.handle_event(state, rect, event, ctx)
    }

    #[inline]
    fn handle_body_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        self.0.handle_overlay_event(state, rect, event, ctx)
    }

    #[inline]
    fn tick_body(&mut self, dt_ms: u32) -> bool {
        self.0.tick(dt_ms)
    }

    #[inline]
    fn tick_body_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        self.0.tick_dirty(dt_ms, dirty)
    }

    #[inline]
    fn next_tick_body_ms(&self) -> Option<u32> {
        self.0.next_tick_in_ms()
    }
}

struct ModalLayout {
    dialog_rect: Rect,
    title_rect: Rect,
    body_rect: Rect,
    cancel_rect: Rect,
    confirm_rect: Rect,
}

/// Conditional modal wrapper supporting three zero-heap modes:
///
/// 1. **Standard text dialog** (`Modal::new(content, visible_fn)`): auto-wrapped title & message with Cancel / Confirm buttons (0 B body tax).
/// 2. **Rich body dialog** (`.body(widget)`): standard dialog card, title, and Cancel / Confirm buttons wrapping any arbitrary `Widget` / layout (`Column`, `Row`, `Image`, `Label`, `Switch`, `TextInput`, etc.).
/// 3. **Fully custom dialog** (`Modal::custom(content, visible_fn, dialog_widget)`): translucent backdrop + centered custom dialog widget with full focus trapping and optional `.on_cancel(Msg)` for backdrop tap or `Back`.
///
/// In all modes, `Modal` automatically saves the pre-modal focus slot / [`FocusId`] before opening
/// and restores focus to the triggering widget when closed.
pub struct Modal<'a, State, Msg: Copy, Content, S: StyleRef = Style, B = NoModalBody> {
    content: Content,
    body: B,
    visible_fn: fn(&State) -> bool,
    title: &'a str,
    message: &'a str,
    confirm_text: &'a str,
    cancel_text: &'a str,
    on_confirm: Option<Msg>,
    on_cancel: Option<Msg>,
    backdrop_color: Option<Color>,
    backdrop_alpha: u8,
    dialog_width: Option<u16>,
    custom_chrome: bool,
    default_focus_confirm: bool,
    was_open: bool,
    saved_focus: u16,
    saved_focus_id: Option<FocusId>,
    style: S,
}

impl<'a, State, Msg: Copy, Content> Modal<'a, State, Msg, Content, Style, NoModalBody> {
    /// Wraps an underlying page widget with a standard modal dialog (auto-wrapped `title` & `message`,
    /// or attach any layout/widget via `.body(widget)`).
    #[must_use]
    pub const fn new(content: Content, visible_fn: fn(&State) -> bool) -> Self {
        Self {
            content,
            body: NoModalBody,
            visible_fn,
            title: "Notice",
            message: "Confirm action?",
            confirm_text: "OK",
            cancel_text: "Cancel",
            on_confirm: None,
            on_cancel: None,
            backdrop_color: None,
            backdrop_alpha: 135,
            dialog_width: None,
            custom_chrome: false,
            default_focus_confirm: false,
            was_open: false,
            saved_focus: 0,
            saved_focus_id: None,
            style: Style::new(),
        }
    }

    /// Wraps an underlying page widget with a fully custom centered dialog widget over a translucent backdrop.
    ///
    /// No built-in title or Cancel/Confirm buttons are rendered; `dialog_widget` owns the entire card
    /// layout and interactions. Bind `.on_cancel(Msg)` if tapping outside the dialog or pressing `Back`
    /// should dismiss it.
    #[must_use]
    pub const fn custom<W>(
        content: Content,
        visible_fn: fn(&State) -> bool,
        dialog_widget: W,
    ) -> Modal<'a, State, Msg, Content, Style, ModalBody<W>> {
        Modal {
            content,
            body: ModalBody(dialog_widget),
            visible_fn,
            title: "",
            message: "",
            confirm_text: "OK",
            cancel_text: "Cancel",
            on_confirm: None,
            on_cancel: None,
            backdrop_color: None,
            backdrop_alpha: 135,
            dialog_width: None,
            custom_chrome: true,
            default_focus_confirm: false,
            was_open: false,
            saved_focus: 0,
            saved_focus_id: None,
            style: Style::new(),
        }
    }
}

impl<'a, State, Msg: Copy, Content, S: StyleRef, B> Modal<'a, State, Msg, Content, S, B> {
    /// Replaces this modal wrapper's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> Modal<'a, State, Msg, Content, &'static Style, B> {
        Modal {
            content: self.content,
            body: self.body,
            visible_fn: self.visible_fn,
            title: self.title,
            message: self.message,
            confirm_text: self.confirm_text,
            cancel_text: self.cancel_text,
            on_confirm: self.on_confirm,
            on_cancel: self.on_cancel,
            backdrop_color: self.backdrop_color,
            backdrop_alpha: self.backdrop_alpha,
            dialog_width: self.dialog_width,
            custom_chrome: self.custom_chrome,
            default_focus_confirm: self.default_focus_confirm,
            was_open: self.was_open,
            saved_focus: self.saved_focus,
            saved_focus_id: self.saved_focus_id,
            style,
        }
    }

    /// Attaches any child widget or layout (`Column`, `Row`, `Image`, `Label`, `Switch`, `TextInput`, etc.)
    /// as the dialog body while keeping the standard card frame, title, and Cancel/Confirm buttons.
    #[must_use]
    pub fn body<W>(self, widget: W) -> Modal<'a, State, Msg, Content, S, ModalBody<W>> {
        Modal {
            content: self.content,
            body: ModalBody(widget),
            visible_fn: self.visible_fn,
            title: self.title,
            message: self.message,
            confirm_text: self.confirm_text,
            cancel_text: self.cancel_text,
            on_confirm: self.on_confirm,
            on_cancel: self.on_cancel,
            backdrop_color: self.backdrop_color,
            backdrop_alpha: self.backdrop_alpha,
            dialog_width: self.dialog_width,
            custom_chrome: false,
            default_focus_confirm: self.default_focus_confirm,
            was_open: self.was_open,
            saved_focus: self.saved_focus,
            saved_focus_id: self.saved_focus_id,
            style: self.style,
        }
    }

    /// Sets the dialog title (auto-wraps within the dialog card; pass `""` to omit the title area).
    #[must_use]
    pub const fn title(mut self, title: &'a str) -> Self {
        self.title = title;
        self
    }

    /// Sets the dialog body message (auto-wraps within the dialog card when no custom `.body(...)` is attached).
    #[must_use]
    pub const fn message(mut self, message: &'a str) -> Self {
        self.message = message;
        self
    }

    /// Sets the confirm button text.
    #[must_use]
    pub const fn confirm_text(mut self, text: &'a str) -> Self {
        self.confirm_text = text;
        self
    }

    /// Sets the cancel button text.
    #[must_use]
    pub const fn cancel_text(mut self, text: &'a str) -> Self {
        self.cancel_text = text;
        self
    }

    /// Sets the message emitted when the confirm button is activated.
    #[must_use]
    pub const fn on_confirm(mut self, msg: Msg) -> Self {
        self.on_confirm = Some(msg);
        self
    }

    /// Sets the message emitted when cancel, the backdrop, or the back key is pressed.
    #[must_use]
    pub const fn on_cancel(mut self, msg: Msg) -> Self {
        self.on_cancel = Some(msg);
        self
    }

    /// Customizes the backdrop color and opacity (`0..=255`).
    #[must_use]
    pub const fn backdrop(mut self, color: Color, alpha: u8) -> Self {
        self.backdrop_color = Some(color);
        self.backdrop_alpha = alpha;
        self
    }

    /// Sets a preferred dialog card width (clamped to the available viewport).
    #[must_use]
    pub const fn dialog_width(mut self, width: Px) -> Self {
        self.dialog_width = Some(width.0);
        self
    }

    /// Controls whether initial focus lands on the Confirm button (`true`) instead of the first body widget / Cancel button (`false`, default).
    #[must_use]
    pub const fn default_focus_confirm(mut self, prefer_confirm: bool) -> Self {
        self.default_focus_confirm = prefer_confirm;
        self
    }
}

impl<State, Msg: Copy, Content, S: StyleRef, B: ModalBodySlot<State, Msg>>
    Modal<'_, State, Msg, Content, S, B>
{
    fn measure_wrapped_height(
        fonts: &dyn FontProvider,
        font: FontId,
        text: &str,
        max_w: u32,
        line_spacing: u32,
    ) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let line_h = u32::from(fonts.line_height(font)).max(8);
        let mut lines = 0u32;
        for_each_wrapped_line(fonts, font, text, max_w, |_| {
            lines = lines.saturating_add(1);
        });
        let lines = lines.max(1);
        lines
            .saturating_mul(line_h)
            .saturating_add(lines.saturating_sub(1).saturating_mul(line_spacing))
    }

    fn compute_layout(
        &self,
        state: &State,
        rect: Rect,
        theme: &Theme,
        inherited: InheritedStyle,
        fonts: &dyn FontProvider,
    ) -> ModalLayout {
        let max_dialog_w = rect
            .size
            .width
            .saturating_sub(32)
            .max(120)
            .min(rect.size.width);
        let max_dialog_h = rect
            .size
            .height
            .saturating_sub(24)
            .max(80)
            .min(rect.size.height);
        let layout_ctx = LayoutCtx {
            theme,
            inherited,
            fonts,
        };

        if self.custom_chrome {
            let avail_w = self
                .dialog_width
                .map_or(max_dialog_w, |w| u32::from(w).min(max_dialog_w));
            let measured =
                self.body
                    .measure_body(state, Size::new(avail_w, max_dialog_h), &layout_ctx);
            let min_w = 120u32.min(max_dialog_w);
            let min_h = 48u32.min(max_dialog_h);
            let dialog_w = self
                .dialog_width
                .map_or(measured.width.clamp(min_w, max_dialog_w), |w| {
                    u32::from(w).clamp(min_w, max_dialog_w)
                });
            let dialog_h = measured.height.clamp(min_h, max_dialog_h);
            let dx = rect
                .left()
                .saturating_add((rect.size.width.saturating_sub(dialog_w) / 2) as i32);
            let dy = rect
                .top()
                .saturating_add((rect.size.height.saturating_sub(dialog_h) / 2) as i32);
            let dialog_rect = Rect::new(dx, dy, dialog_w, dialog_h);
            return ModalLayout {
                dialog_rect,
                title_rect: Rect::ZERO,
                body_rect: dialog_rect,
                cancel_rect: Rect::ZERO,
                confirm_rect: Rect::ZERO,
            };
        }

        const PAD_X: u32 = 16;
        const PAD_TOP: u32 = 16;
        const PAD_BOTTOM: u32 = 14;
        const SECTION_GAP: u32 = 10;
        const BTN_H: u32 = 32;
        const BTN_GAP: u32 = 10;

        let min_w = 180u32.min(max_dialog_w);
        let default_max_w = 340u32.min(max_dialog_w);
        let default_w = rect
            .size
            .width
            .saturating_sub(48)
            .clamp(min_w, default_max_w.max(min_w));
        let dialog_w = self.dialog_width.map_or(default_w, |w| {
            u32::from(w).clamp(140u32.min(max_dialog_w), max_dialog_w)
        });
        let inner_w = dialog_w.saturating_sub(PAD_X.saturating_mul(2)).max(1);

        let title_h = Self::measure_wrapped_height(fonts, FontId::MEDIUM, self.title, inner_w, 2);
        let title_block = if title_h > 0 {
            title_h.saturating_add(SECTION_GAP)
        } else {
            0
        };
        let btn_area_h = BTN_H.saturating_add(PAD_BOTTOM);
        let chrome_h = PAD_TOP
            .saturating_add(title_block)
            .saturating_add(SECTION_GAP)
            .saturating_add(btn_area_h);
        let max_body_h = max_dialog_h.saturating_sub(chrome_h).max(20);

        let raw_body_h = if self.body.has_body() {
            self.body
                .measure_body(state, Size::new(inner_w, max_body_h), &layout_ctx)
                .height
        } else {
            Self::measure_wrapped_height(fonts, FontId::SMALL, self.message, inner_w, 4)
        };
        let min_body_h = 20u32.min(max_body_h);
        let body_h = raw_body_h.clamp(min_body_h, max_body_h);

        let min_dialog_h = 120u32.min(max_dialog_h);
        let dialog_h = chrome_h
            .saturating_add(body_h)
            .clamp(min_dialog_h, max_dialog_h);

        let dx = rect
            .left()
            .saturating_add((rect.size.width.saturating_sub(dialog_w) / 2) as i32);
        let dy = rect
            .top()
            .saturating_add((rect.size.height.saturating_sub(dialog_h) / 2) as i32);
        let dialog_rect = Rect::new(dx, dy, dialog_w, dialog_h);

        let title_rect = Rect::new(
            dx.saturating_add(PAD_X as i32),
            dy.saturating_add(PAD_TOP as i32),
            inner_w,
            title_h,
        );

        let btn_w = inner_w.saturating_sub(BTN_GAP) / 2;
        let btn_y = dialog_rect
            .bottom()
            .saturating_sub((BTN_H.saturating_add(PAD_BOTTOM)) as i32);
        let cancel_rect = Rect::new(dx.saturating_add(PAD_X as i32), btn_y, btn_w, BTN_H);
        let confirm_rect = Rect::new(
            cancel_rect.right().saturating_add(BTN_GAP as i32),
            btn_y,
            inner_w.saturating_sub(btn_w.saturating_add(BTN_GAP)),
            BTN_H,
        );

        let body_top = dy.saturating_add((PAD_TOP.saturating_add(title_block)) as i32);
        let body_avail_h = btn_y
            .saturating_sub(SECTION_GAP as i32)
            .saturating_sub(body_top)
            .max(0) as u32;
        let body_rect = Rect::new(dx.saturating_add(PAD_X as i32), body_top, inner_w, body_avail_h);

        ModalLayout {
            dialog_rect,
            title_rect,
            body_rect,
            cancel_rect,
            confirm_rect,
        }
    }

    fn apply_open_focus(
        &mut self,
        state: &State,
        base_slot: usize,
        focus: &mut crate::input::FocusManager,
    ) {
        if !self.was_open {
            self.was_open = true;
            focus.exit_edit();
            if focus.pending_focus_id().is_none() {
                let body_fc = self.body.focus_count_body(state);
                let initial_slot = if self.custom_chrome {
                    base_slot
                } else if self.default_focus_confirm {
                    base_slot.saturating_add(body_fc).saturating_add(1)
                } else {
                    base_slot
                };
                focus.set_current(initial_slot);
            }
        }
    }

    fn apply_close_focus(&mut self, focus: &mut crate::input::FocusManager) {
        if self.was_open {
            self.was_open = false;
            focus.exit_edit();
            if focus.pending_focus_id().is_none() {
                if let Some(id) = self.saved_focus_id {
                    focus.request_focus_id(id);
                } else {
                    focus.set_current(usize::from(self.saved_focus));
                }
            }
        }
    }

    fn record_closed_focus(&mut self, focus: &crate::input::FocusManager) {
        self.saved_focus = focus.current().min(usize::from(u16::MAX)) as u16;
        self.saved_focus_id = focus.active_focus_id();
    }
}

impl<State, Msg: Copy, Content, B> Styled for Modal<'_, State, Msg, Content, Style, B> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, Content, S, B> Widget<State, Msg> for Modal<'_, State, Msg, Content, S, B>
where
    Msg: Copy,
    Content: Widget<State, Msg>,
    S: StyleRef,
    B: ModalBodySlot<State, Msg>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        self.content.measure(state, available, ctx)
    }

    fn focus_count(&self, state: &State) -> usize {
        if (self.visible_fn)(state) {
            if self.custom_chrome {
                self.body.focus_count_body(state)
            } else {
                self.body.focus_count_body(state).saturating_add(2)
            }
        } else {
            self.content.focus_count(state)
        }
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let open = (self.visible_fn)(state);
        if !open {
            if !ctx.is_subsequent_band {
                self.apply_close_focus(ctx.focus);
            }
            let res = self.content.render(state, rect, ctx);
            if !ctx.is_subsequent_band {
                self.record_closed_focus(ctx.focus);
            }
            return res;
        }

        let base_slot = ctx.focus_cursor;
        if !ctx.is_subsequent_band {
            self.apply_open_focus(state, base_slot, ctx.focus);
        }

        // Render underlying content first without consuming modal focus slots
        ctx.focus_cursor = usize::MAX / 2;
        self.content.render(state, rect, ctx)?;
        ctx.focus_cursor = base_slot;

        // Draw fullscreen translucent backdrop via accelerated `fill_rect_alpha` (SWAR RGB565 / DMA2D M2M_BLEND)
        let backdrop_c = self
            .backdrop_color
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Text));
        let backdrop_rgba = Color::rgba(backdrop_c.r, backdrop_c.g, backdrop_c.b, self.backdrop_alpha);
        ctx.renderer.fill_rect_alpha(rect, backdrop_rgba)?;

        let layout = self.compute_layout(state, rect, ctx.theme, ctx.inherited, ctx.fonts);

        if self.custom_chrome {
            let pushed = ctx.renderer.push_clip(layout.dialog_rect);
            let res = self.body.render_body(state, layout.body_rect, ctx);
            if pushed {
                ctx.renderer.pop_clip();
            }
            return res;
        }

        // Draw centered dialog card
        ctx.renderer.draw_rounded_rect(
            layout.dialog_rect,
            10,
            Some(ctx.theme.color(ColorToken::Surface)),
            Some((1, ctx.theme.color(ColorToken::Border))),
        )?;

        let dialog_clipped = ctx.renderer.push_clip(layout.dialog_rect);
        let render_inner = (|| -> Result<(), R::Error> {
            // Wrapped title
            if !self.title.is_empty() && !layout.title_rect.is_empty() {
                let title_color = ctx.theme.color(ColorToken::Text);
                let title_step_y =
                    i32::from(ctx.fonts.line_height(FontId::MEDIUM)).max(8).saturating_add(2);
                let mut y = layout.title_rect.top();
                let mut err: Option<R::Error> = None;
                for_each_wrapped_line(
                    ctx.fonts,
                    FontId::MEDIUM,
                    self.title,
                    layout.title_rect.size.width,
                    |line| {
                        if err.is_some() {
                            return;
                        }
                        if let Err(e) = ctx.draw_text(
                            Point::new(layout.title_rect.left(), y),
                            line,
                            FontId::MEDIUM,
                            title_color,
                        ) {
                            err = Some(e);
                        }
                        y = y.saturating_add(title_step_y);
                    },
                );
                if let Some(e) = err {
                    return Err(e);
                }
            }

            // Custom body widget OR auto-wrapped message
            if !layout.body_rect.is_empty() {
                let body_clipped = ctx.renderer.push_clip(layout.body_rect);
                let body_res = if self.body.has_body() {
                    self.body.render_body(state, layout.body_rect, ctx)
                } else {
                    let msg_color = ctx.theme.color(ColorToken::TextMuted);
                    let msg_step_y =
                        i32::from(ctx.fonts.line_height(FontId::SMALL)).max(8).saturating_add(4);
                    let mut y = layout.body_rect.top();
                    let mut err: Option<R::Error> = None;
                    for_each_wrapped_line(
                        ctx.fonts,
                        FontId::SMALL,
                        self.message,
                        layout.body_rect.size.width,
                        |line| {
                            if err.is_some() {
                                return;
                            }
                            if let Err(e) = ctx.draw_text(
                                Point::new(layout.body_rect.left(), y),
                                line,
                                FontId::SMALL,
                                msg_color,
                            ) {
                                err = Some(e);
                            }
                            y = y.saturating_add(msg_step_y);
                        },
                    );
                    if let Some(e) = err { Err(e) } else { Ok(()) }
                };
                if body_clipped {
                    ctx.renderer.pop_clip();
                }
                body_res?;
            }

            // Cancel button
            let cancel_focused = ctx.next_focus_slot(layout.cancel_rect);
            let cancel_bg = if cancel_focused {
                Color::blend(
                    ctx.theme.color(ColorToken::Background),
                    ctx.theme.color(ColorToken::Primary),
                    40,
                )
            } else {
                ctx.theme.color(ColorToken::Background)
            };
            ctx.renderer.draw_rounded_rect(
                layout.cancel_rect,
                6,
                Some(cancel_bg),
                Some((1, ctx.theme.color(ColorToken::Border))),
            )?;
            let cts = ctx.measure_text(self.cancel_text, FontId::SMALL);
            ctx.draw_text(
                Point::new(
                    layout.cancel_rect.left().saturating_add(
                        (layout.cancel_rect.size.width.saturating_sub(cts.width) / 2) as i32,
                    ),
                    layout.cancel_rect.top().saturating_add(
                        (layout.cancel_rect.size.height.saturating_sub(cts.height) / 2) as i32,
                    ),
                ),
                self.cancel_text,
                FontId::SMALL,
                ctx.theme.color(ColorToken::Text),
            )?;

            // Confirm button
            let confirm_focused = ctx.next_focus_slot(layout.confirm_rect);
            let confirm_bg = if confirm_focused {
                Color::blend(
                    ctx.theme.color(ColorToken::Primary),
                    ctx.theme.color(ColorToken::OnPrimary),
                    45,
                )
            } else {
                ctx.theme.color(ColorToken::Primary)
            };
            ctx.renderer
                .draw_rounded_rect(layout.confirm_rect, 6, Some(confirm_bg), None)?;
            let ots = ctx.measure_text(self.confirm_text, FontId::SMALL);
            ctx.draw_text(
                Point::new(
                    layout.confirm_rect.left().saturating_add(
                        (layout.confirm_rect.size.width.saturating_sub(ots.width) / 2) as i32,
                    ),
                    layout.confirm_rect.top().saturating_add(
                        (layout.confirm_rect.size.height.saturating_sub(ots.height) / 2) as i32,
                    ),
                ),
                self.confirm_text,
                FontId::SMALL,
                ctx.theme.color(ColorToken::OnPrimary),
            )
        })();
        if dialog_clipped {
            ctx.renderer.pop_clip();
        }
        render_inner
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if !(self.visible_fn)(state) {
            self.apply_close_focus(ctx.focus);
            let res = self.content.handle_event(state, rect, event, ctx);
            self.record_closed_focus(ctx.focus);
            return res;
        }

        let base_slot = ctx.focus_cursor;
        self.apply_open_focus(state, base_slot, ctx.focus);
        let layout = self.compute_layout(state, rect, ctx.theme, ctx.inherited, ctx.fonts);

        if self.custom_chrome {
            let res = self
                .body
                .handle_body_event(state, layout.body_rect, event, ctx);
            if res.is_handled() {
                return res;
            }
            return match event {
                UiEvent::Nav(NavEvent::Back | NavEvent::LongConfirm) => {
                    if ctx.focus.is_editing() {
                        ctx.focus.exit_edit();
                        ctx.changed = true;
                        EventResult::Consumed
                    } else {
                        EventResult::consumed_or_emit(self.on_cancel)
                    }
                }
                UiEvent::Pointer(PointerEvent::Click(pos)) if !layout.dialog_rect.contains(pos) => {
                    EventResult::consumed_or_emit(self.on_cancel)
                }
                _ => EventResult::Consumed,
            };
        }

        // Standard chrome: dispatch to optional custom body first (matching render focus slot order)
        let body_fc = self.body.focus_count_body(state);
        if self.body.has_body() && !layout.body_rect.is_empty() {
            let body_res = self
                .body
                .handle_body_event(state, layout.body_rect, event, ctx);
            if body_res.is_handled() {
                ctx.focus_cursor = base_slot.saturating_add(body_fc).saturating_add(2);
                return body_res;
            }
        }

        let (cancel_slot, cancel_focused) = ctx.next_focus_slot();
        let (confirm_slot, confirm_focused) = ctx.next_focus_slot();

        match event {
            UiEvent::Nav(NavEvent::Back | NavEvent::LongConfirm) => {
                if ctx.focus.is_editing() {
                    ctx.focus.exit_edit();
                    ctx.changed = true;
                    EventResult::Consumed
                } else {
                    EventResult::consumed_or_emit(self.on_cancel)
                }
            }
            UiEvent::Nav(NavEvent::Confirm) => {
                if confirm_focused {
                    EventResult::consumed_or_emit(self.on_confirm)
                } else if cancel_focused {
                    EventResult::consumed_or_emit(self.on_cancel)
                } else {
                    EventResult::Consumed
                }
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) => {
                if layout.confirm_rect.contains(pos) {
                    ctx.focus.set_current(confirm_slot);
                    EventResult::consumed_or_emit(self.on_confirm)
                } else if layout.cancel_rect.contains(pos) || !layout.dialog_rect.contains(pos) {
                    ctx.focus.set_current(cancel_slot);
                    EventResult::consumed_or_emit(self.on_cancel)
                } else {
                    EventResult::Consumed
                }
            }
            _ => EventResult::Consumed,
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        let content_dirty = self.content.tick(dt_ms);
        let body_dirty = if self.was_open {
            self.body.tick_body(dt_ms)
        } else {
            false
        };
        content_dirty || body_dirty
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let content_dirty = self.content.tick_dirty(dt_ms, dirty);
        let body_dirty = if self.was_open {
            self.body.tick_body_dirty(dt_ms, dirty)
        } else {
            false
        };
        content_dirty || body_dirty
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        let content_next = self.content.next_tick_in_ms();
        if self.was_open {
            min_opt_ms(content_next, self.body.next_tick_body_ms())
        } else {
            content_next
        }
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if (self.visible_fn)(state) {
            if self.body.has_body() {
                let layout = self.compute_layout(state, rect, ctx.theme, ctx.inherited, ctx.fonts);
                self.body.render_body_overlay(state, layout.body_rect, ctx)?;
            }
        } else {
            self.content.render_overlay(state, rect, ctx)?;
        }
        Ok(())
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if (self.visible_fn)(state) {
            if self.body.has_body() {
                let layout = self.compute_layout(state, rect, ctx.theme, ctx.inherited, ctx.fonts);
                self.body
                    .handle_body_overlay_event(state, layout.body_rect, event, ctx)
            } else {
                EventResult::Ignored
            }
        } else {
            self.content.handle_overlay_event(state, rect, event, ctx)
        }
    }
}
