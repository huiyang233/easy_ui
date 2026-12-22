//! `Tabs` tab bar widget (bottom highlight indicator + direct touch click + encoder edit-mode switching).

use crate::geometry::{Point, Rect, Size};
use crate::impl_styled;
use crate::input::{NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::Style;
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Horizontal tab bar widget.
pub struct Tabs<'a, State, Msg> {
    labels: &'a [&'a str],
    active_fn: fn(&State) -> usize,
    on_change: Option<fn(usize) -> Msg>,
    on_change_state: Option<fn(&mut State, usize)>,
    style: Style,
}

impl<'a, State, Msg> Tabs<'a, State, Msg> {
    /// Create a tabs widget (borrows label slices with zero copies).
    #[must_use]
    pub const fn new(labels: &'a [&'a str], active_fn: fn(&State) -> usize) -> Self {
        Self {
            labels,
            active_fn,
            on_change: None,
            on_change_state: None,
            style: Style::new()
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6),
        }
    }

    /// Bind a strongly-typed message to emit when the active tab changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Bind a callback to mutate `&mut State` directly when the active tab changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_change_state = Some(f);
        self
    }
}

impl_styled!(Tabs<'a, State, Msg>, style);

impl<State, Msg> Widget<State, Msg> for Tabs<'_, State, Msg> {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let inherited = ctx.inherited.inherit(&self.style);
        let line_h = u32::from(ctx.fonts.line_height(inherited.font));
        let default_h = line_h
            .saturating_add(14)
            .saturating_add(self.style.padding.vertical());
        Size::new(
            self.style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            self.style.height.resolve(available.height).unwrap_or(default_h),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.disabled == Some(true) || self.labels.is_empty() {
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
        let inherited = ctx.inherited.inherit(&self.style);
        if !inherited.disabled && !self.labels.is_empty() {
            let _ = ctx.next_focus_slot(rect);
        }

        let content = render_box(ctx.renderer, rect, &self.style, ctx.theme)?;
        let count = self.labels.len();
        if count == 0 || content.is_empty() {
            return Ok(());
        }

        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        let tab_w = (content.size.width / count as u32).max(1);
        let primary = ctx.theme.color(ColorToken::Primary);
        let muted = ctx.theme.color(ColorToken::TextMuted);

        for (idx, &label) in self.labels.iter().enumerate() {
            let tx_left = content
                .left()
                .saturating_add((idx as u32).saturating_mul(tab_w) as i32);
            let w = if idx + 1 == count {
                content.right().saturating_sub(tx_left).max(0) as u32
            } else {
                tab_w
            };
            let tab_rect = Rect::new(tx_left, content.top(), w, content.size.height);

            let is_active = idx == active;
            let fg = if is_active { primary } else { muted };
            let ts = ctx.measure_text(label, inherited.font);
            let lx = tab_rect
                .left()
                .saturating_add((tab_rect.size.width.saturating_sub(ts.width) / 2) as i32);
            let ly = tab_rect
                .top()
                .saturating_add((tab_rect.size.height.saturating_sub(ts.height) / 2) as i32);
            ctx.draw_text(Point::new(lx, ly), label, inherited.font, fg)?;

            if is_active {
                let ind_w = tab_rect.size.width.saturating_sub(12).max(8);
                let ind_x = tab_rect
                    .left()
                    .saturating_add((tab_rect.size.width.saturating_sub(ind_w) / 2) as i32);
                let ind_y = tab_rect.bottom().saturating_sub(3);
                ctx.renderer
                    .draw_rounded_rect(Rect::new(ind_x, ind_y, ind_w, 3), 1, Some(primary), None)?;
            }
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> Option<Msg> {
        let inherited = ctx.inherited.inherit(&self.style);
        if inherited.disabled || self.labels.is_empty() {
            return None;
        }
        let (slot, is_focused) = ctx.next_focus_slot();
        let count = self.labels.len();

        let select_tab = |state: &mut State, idx: usize, ctx: &mut EventCtx<'_>| -> Option<Msg> {
            if let Some(f) = self.on_change_state {
                f(state, idx);
            }
            ctx.changed = true;
            self.on_change.map(|f| f(idx))
        };

        match event {
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                if ctx.focus.is_editing() {
                    ctx.focus.exit_edit();
                } else {
                    ctx.focus.enter_edit();
                }
                ctx.changed = true;
                None
            }
            UiEvent::Nav(NavEvent::Back) if is_focused && ctx.focus.is_editing() => {
                ctx.focus.exit_edit();
                ctx.changed = true;
                None
            }
            UiEvent::Nav(NavEvent::Adjust(delta)) if is_focused && delta != 0 => {
                let cur = (self.active_fn)(state).min(count.saturating_sub(1));
                let next = (cur as i32 + i32::from(delta)).rem_euclid(count as i32) as usize;
                select_tab(state, next, ctx)
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) if rect.contains(pos) => {
                let content = rect.inset(self.style.padding);
                let rel_x = pos.x.saturating_sub(content.left()).max(0) as u32;
                let tab_w = (content.size.width / count as u32).max(1);
                let idx = (rel_x / tab_w).min(count.saturating_sub(1) as u32) as usize;
                ctx.focus.set_current(slot);
                select_tab(state, idx, ctx)
            }
            _ => None,
        }
    }
}
