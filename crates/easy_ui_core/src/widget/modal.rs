//! `Modal` overlay dialog widget (translucent backdrop + centered rounded dialog + focus trapping and event interception).

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::impl_styled;
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::{FontId, Style};
use crate::theme::ColorToken;
use crate::widget::traits::Widget;

/// Conditional modal wrapper: passes through underlying content when closed; draws a translucent backdrop and intercepts all input events when open.
pub struct Modal<'a, State, Msg: Copy, Content> {
    content: Content,
    visible_fn: fn(&State) -> bool,
    title: &'a str,
    message: &'a str,
    confirm_text: &'a str,
    cancel_text: &'a str,
    on_confirm: Option<Msg>,
    on_cancel: Option<Msg>,
    backdrop_color: Option<Color>,
    backdrop_alpha: u8,
    style: Style,
}

impl<'a, State, Msg: Copy, Content> Modal<'a, State, Msg, Content> {
    /// Wrap an underlying page widget with a modal dialog.
    #[must_use]
    pub const fn new(content: Content, visible_fn: fn(&State) -> bool) -> Self {
        Self {
            content,
            visible_fn,
            title: "提示",
            message: "确认执行此操作？",
            confirm_text: "确认",
            cancel_text: "取消",
            on_confirm: None,
            on_cancel: None,
            backdrop_color: None,
            backdrop_alpha: 135,
            style: Style::new(),
        }
    }

    /// Set the dialog title.
    #[must_use]
    pub const fn title(mut self, title: &'a str) -> Self {
        self.title = title;
        self
    }

    /// Set the dialog body message.
    #[must_use]
    pub const fn message(mut self, message: &'a str) -> Self {
        self.message = message;
        self
    }

    /// Set the confirm button text.
    #[must_use]
    pub const fn confirm_text(mut self, text: &'a str) -> Self {
        self.confirm_text = text;
        self
    }

    /// Set the cancel button text.
    #[must_use]
    pub const fn cancel_text(mut self, text: &'a str) -> Self {
        self.cancel_text = text;
        self
    }

    /// Set the message emitted when the confirm button is clicked.
    #[must_use]
    pub const fn on_confirm(mut self, msg: Msg) -> Self {
        self.on_confirm = Some(msg);
        self
    }

    /// Set the message emitted when cancel, the backdrop, or the back key is pressed.
    #[must_use]
    pub const fn on_cancel(mut self, msg: Msg) -> Self {
        self.on_cancel = Some(msg);
        self
    }

    /// Customize the backdrop color and opacity (`0..=255`).
    #[must_use]
    pub const fn backdrop(mut self, color: Color, alpha: u8) -> Self {
        self.backdrop_color = Some(color);
        self.backdrop_alpha = alpha;
        self
    }

    fn dialog_layout(rect: Rect) -> (Rect, Rect, Rect) {
        let dialog_w = rect.size.width.saturating_sub(48).clamp(180, 300);
        let dialog_h = 136u32.min(rect.size.height.saturating_sub(32));
        let dx = rect
            .left()
            .saturating_add((rect.size.width.saturating_sub(dialog_w) / 2) as i32);
        let dy = rect
            .top()
            .saturating_add((rect.size.height.saturating_sub(dialog_h) / 2) as i32);
        let dialog_rect = Rect::new(dx, dy, dialog_w, dialog_h);

        let btn_h = 32u32;
        let btn_gap = 10u32;
        let btn_w = dialog_w.saturating_sub(32 + btn_gap) / 2;
        let btn_y = dialog_rect.bottom().saturating_sub(btn_h as i32 + 14);
        let cancel_rect = Rect::new(dialog_rect.left().saturating_add(16), btn_y, btn_w, btn_h);
        let confirm_rect = Rect::new(
            cancel_rect.right().saturating_add(btn_gap as i32),
            btn_y,
            btn_w,
            btn_h,
        );
        (dialog_rect, cancel_rect, confirm_rect)
    }
}

impl_styled!(Modal<'a, State, Msg, Content>, style where Msg: Copy);

impl<State, Msg, Content> Widget<State, Msg> for Modal<'_, State, Msg, Content>
where
    Msg: Copy,
    Content: Widget<State, Msg>,
{
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        self.content.measure(state, available, ctx)
    }

    fn focus_count(&self, state: &State) -> usize {
        if (self.visible_fn)(state) {
            2 // Lock focus strictly to the Cancel and Confirm buttons while the modal is open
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
            return self.content.render(state, rect, ctx);
        }

        // Render underlying content first without consuming modal focus slots
        let saved_cursor = ctx.focus_cursor;
        ctx.focus_cursor = usize::MAX / 2;
        self.content.render(state, rect, ctx)?;
        ctx.focus_cursor = saved_cursor;

        // Draw fullscreen translucent backdrop
        let backdrop_c = self
            .backdrop_color
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Text));
        for y in rect.top()..rect.bottom() {
            for x in rect.left()..rect.right() {
                ctx.renderer
                    .blend_pixel(Point::new(x, y), backdrop_c, self.backdrop_alpha)?;
            }
        }

        // Draw centered dialog card
        let (dialog_rect, cancel_rect, confirm_rect) = Self::dialog_layout(rect);
        ctx.renderer.draw_rounded_rect(
            dialog_rect,
            10,
            Some(ctx.theme.color(ColorToken::Surface)),
            Some((1, ctx.theme.color(ColorToken::Border))),
        )?;

        // Title and message body
        ctx.draw_text(
            Point::new(
                dialog_rect.left().saturating_add(16),
                dialog_rect.top().saturating_add(16),
            ),
            self.title,
            FontId::MEDIUM,
            ctx.theme.color(ColorToken::Text),
        )?;
        ctx.draw_text(
            Point::new(
                dialog_rect.left().saturating_add(16),
                dialog_rect.top().saturating_add(50),
            ),
            self.message,
            FontId::SMALL,
            ctx.theme.color(ColorToken::TextMuted),
        )?;

        // Cancel button (slot 0)
        let cancel_focused = ctx.next_focus_slot(cancel_rect);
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
            cancel_rect,
            6,
            Some(cancel_bg),
            Some((1, ctx.theme.color(ColorToken::Border))),
        )?;
        let cts = ctx.measure_text(self.cancel_text, FontId::SMALL);
        ctx.draw_text(
            Point::new(
                cancel_rect
                    .left()
                    .saturating_add((cancel_rect.size.width.saturating_sub(cts.width) / 2) as i32),
                cancel_rect
                    .top()
                    .saturating_add((cancel_rect.size.height.saturating_sub(cts.height) / 2) as i32),
            ),
            self.cancel_text,
            FontId::SMALL,
            ctx.theme.color(ColorToken::Text),
        )?;

        // Confirm button (slot 1)
        let confirm_focused = ctx.next_focus_slot(confirm_rect);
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
            .draw_rounded_rect(confirm_rect, 6, Some(confirm_bg), None)?;
        let ots = ctx.measure_text(self.confirm_text, FontId::SMALL);
        ctx.draw_text(
            Point::new(
                confirm_rect
                    .left()
                    .saturating_add((confirm_rect.size.width.saturating_sub(ots.width) / 2) as i32),
                confirm_rect
                    .top()
                    .saturating_add((confirm_rect.size.height.saturating_sub(ots.height) / 2) as i32),
            ),
            self.confirm_text,
            FontId::SMALL,
            ctx.theme.color(ColorToken::OnPrimary),
        )
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if !(self.visible_fn)(state) {
            return self.content.handle_event(state, rect, event, ctx);
        }

        let (dialog_rect, cancel_rect, confirm_rect) = Self::dialog_layout(rect);
        let (cancel_slot, cancel_focused) = ctx.next_focus_slot();
        let (confirm_slot, confirm_focused) = ctx.next_focus_slot();

        match event {
            UiEvent::Nav(NavEvent::Back) => EventResult::consumed_or_emit(self.on_cancel),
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
                if confirm_rect.contains(pos) {
                    ctx.focus.set_current(confirm_slot);
                    EventResult::consumed_or_emit(self.on_confirm)
                } else if cancel_rect.contains(pos) || !dialog_rect.contains(pos) {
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
        self.content.tick(dt_ms)
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if !(self.visible_fn)(state) {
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
            EventResult::Ignored
        } else {
            self.content.handle_overlay_event(state, rect, event, ctx)
        }
    }
}
