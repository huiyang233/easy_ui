//! `Select` floating dropdown widget (overlays above all UI without shifting layout; supports touch selection and encoder edit mode).

use crate::color::Color;
use crate::geometry::{CompactRect, Edges, Point, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Floating dropdown select widget (supports `.static_style(&'static Style)` and customizable `.placeholder()`).
pub struct Select<'a, State, Msg, S: StyleRef = Style> {
    options: &'a [&'a str],
    placeholder: &'a str,
    selected_fn: fn(&State) -> usize,
    on_change: Option<fn(usize) -> Msg>,
    on_change_state: Option<fn(&mut State, usize)>,
    expanded: bool,
    hover_idx: usize,
    last_header_rect: CompactRect,
    header_height: u16,
    row_height: u16,
    style: S,
}

impl<'a, State, Msg> Select<'a, State, Msg, Style> {
    /// Create a floating dropdown select widget (borrows the options slice with zero copies).
    #[must_use]
    pub const fn new(options: &'a [&'a str], selected_fn: fn(&State) -> usize) -> Self {
        Self {
            options,
            placeholder: "Select...",
            selected_fn,
            on_change: None,
            on_change_state: None,
            expanded: false,
            hover_idx: 0,
            last_header_rect: CompactRect::ZERO,
            header_height: 30,
            row_height: 28,
            style: Style::new()
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6)
                .padding(Edges::xy(10, 0)),
        }
    }
}

impl<'a, State, Msg, S: StyleRef> Select<'a, State, Msg, S> {
    /// Replaces the select's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Select<'a, State, Msg, &'static Style> {
        Select {
            options: self.options,
            placeholder: self.placeholder,
            selected_fn: self.selected_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            expanded: self.expanded,
            hover_idx: self.hover_idx,
            last_header_rect: self.last_header_rect,
            header_height: self.header_height,
            row_height: self.row_height,
            style,
        }
    }

    /// Sets fallback placeholder text displayed when no valid option is selected (default `"Select..."`).
    #[must_use]
    pub const fn placeholder(mut self, text: &'a str) -> Self {
        self.placeholder = text;
        self
    }

    /// Bind a strongly-typed message to emit when the selected item changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Bind a callback to mutate `&mut State` directly when the selected item changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_change_state = Some(f);
        self
    }

    /// Whether the dropdown menu is currently expanded.
    #[must_use]
    pub const fn is_expanded(&self) -> bool {
        self.expanded
    }

    /// Compute the floating menu rectangle from the last rendered header coordinates and viewport size (flips upward if near the bottom).
    fn popup_rect(&self, viewport: Size) -> Rect {
        let hdr = self.last_header_rect.to_rect();
        let count = self.options.len() as u32;
        let list_h = count
            .saturating_mul(u32::from(self.row_height))
            .saturating_add(6);
        let below_y = hdr.bottom().saturating_add(4);
        let y = if below_y.saturating_add(list_h as i32) <= viewport.height as i32 {
            below_y
        } else {
            hdr.top()
                .saturating_sub(4)
                .saturating_sub(list_h as i32)
                .max(4)
        };
        Rect::new(hdr.left(), y, hdr.size.width, list_h)
    }
}

impl<State, Msg> Styled for Select<'_, State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Select<'_, State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        // Always occupy only the fixed header height; the expanded list floats on top without pushing siblings down
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style
                .height
                .resolve(available.height)
                .unwrap_or(u32::from(self.header_height)),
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
        let inherited = ctx.inherited.inherit(self.style.as_style());
        let header_h = u32::from(self.header_height);
        let header_rect = Rect::new(rect.left(), rect.top(), rect.size.width, header_h);
        self.last_header_rect = CompactRect::from_rect(header_rect);

        if !inherited.disabled {
            let _ = ctx.next_focus_slot(header_rect);
        }

        let content = render_box(ctx.renderer, header_rect, self.style.as_style(), ctx.theme)?;
        let selected_idx = (self.selected_fn)(state);
        let label = self.options.get(selected_idx).copied().unwrap_or(self.placeholder);

        let ts = ctx.measure_text(label, inherited.font);
        let ty = content
            .top()
            .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
        ctx.draw_text(
            Point::new(content.left(), ty),
            label,
            inherited.font,
            inherited.resolved_text_color(ctx.theme),
        )?;

        // Draw expand/collapse chevron on the right
        let ax = content.right().saturating_sub(8);
        let ay = content
            .top()
            .saturating_add((content.size.height / 2) as i32);
        let arrow_color = ctx.theme.color(ColorToken::TextMuted);
        if self.expanded {
            ctx.renderer
                .draw_line(Point::new(ax - 4, ay + 2), Point::new(ax, ay - 2), 2, arrow_color)?;
            ctx.renderer
                .draw_line(Point::new(ax, ay - 2), Point::new(ax + 4, ay + 2), 2, arrow_color)?;
        } else {
            ctx.renderer
                .draw_line(Point::new(ax - 4, ay - 2), Point::new(ax, ay + 2), 2, arrow_color)?;
            ctx.renderer
                .draw_line(Point::new(ax, ay + 2), Point::new(ax + 4, ay - 2), 2, arrow_color)?;
        }
        Ok(())
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        _rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if !self.expanded || self.options.is_empty() || self.last_header_rect.is_empty() {
            return Ok(());
        }

        let inherited = ctx.inherited.inherit(self.style.as_style());
        let popup = self.popup_rect(ctx.renderer.viewport());

        // Soft drop shadow + floating card background
        let shadow = popup.translate(0, 2);
        ctx.renderer.draw_rounded_rect(
            shadow,
            7,
            Some(Color::blend(
                ctx.theme.color(ColorToken::Background),
                ctx.theme.color(ColorToken::Text),
                28,
            )),
            None,
        )?;
        ctx.renderer.draw_rounded_rect(
            popup,
            6,
            Some(ctx.theme.color(ColorToken::Surface)),
            Some((1, ctx.theme.color(ColorToken::Primary))),
        )?;

        let selected_idx = (self.selected_fn)(state);
        for (idx, &opt) in self.options.iter().enumerate() {
            let ry = popup
                .top()
                .saturating_add(3)
                .saturating_add((idx as u32).saturating_mul(u32::from(self.row_height)) as i32);
            let row_rect = Rect::new(
                popup.left().saturating_add(3),
                ry,
                popup.size.width.saturating_sub(6),
                u32::from(self.row_height).saturating_sub(2),
            );

            let is_hover = idx == self.hover_idx;
            let is_sel = idx == selected_idx;

            if is_hover {
                ctx.renderer.draw_rounded_rect(
                    row_rect,
                    4,
                    Some(ctx.theme.color(ColorToken::Primary)),
                    None,
                )?;
            } else if is_sel {
                let tint = Color::blend(
                    ctx.theme.color(ColorToken::Surface),
                    ctx.theme.color(ColorToken::Primary),
                    32,
                );
                ctx.renderer.draw_rounded_rect(row_rect, 4, Some(tint), None)?;
            }

            let fg = if is_hover {
                ctx.theme.color(ColorToken::OnPrimary)
            } else {
                inherited.resolved_text_color(ctx.theme)
            };
            let ots = ctx.measure_text(opt, inherited.font);
            let oty = row_rect
                .top()
                .saturating_add((row_rect.size.height.saturating_sub(ots.height) / 2) as i32);
            ctx.draw_text(
                Point::new(row_rect.left().saturating_add(8), oty),
                opt,
                inherited.font,
                fg,
            )?;
        }
        Ok(())
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        root_rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if !self.expanded {
            return EventResult::Ignored;
        }

        let len = self.options.len();
        if len == 0 {
            self.expanded = false;
            ctx.focus.exit_edit();
            ctx.changed = true;
            return EventResult::Consumed;
        }

        match event {
            // Encoder edit mode: rotate to move highlight, press Confirm to select and close, press Back to cancel
            UiEvent::Nav(NavEvent::Adjust(delta)) => {
                let next =
                    (self.hover_idx as i32 + i32::from(delta)).rem_euclid(len as i32) as usize;
                self.hover_idx = next;
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Nav(NavEvent::Confirm) => {
                let chosen = self.hover_idx.min(len.saturating_sub(1));
                self.expanded = false;
                ctx.focus.exit_edit();
                if let Some(f) = self.on_change_state {
                    f(state, chosen);
                }
                ctx.changed = true;
                EventResult::consumed_or_emit(self.on_change.map(|f| f(chosen)))
            }
            UiEvent::Nav(NavEvent::Back) => {
                self.expanded = false;
                ctx.focus.exit_edit();
                ctx.changed = true;
                EventResult::Consumed
            }
            // Touch: clicking an overlay item selects and closes; clicking outside closes and blocks pass-through clicks
            UiEvent::Pointer(PointerEvent::Click(pos)) => {
                let popup = self.popup_rect(root_rect.size);
                if popup.contains(pos) {
                    let rel_y = pos.y.saturating_sub(popup.top().saturating_add(3)).max(0) as u32;
                    let idx = (rel_y / u32::from(self.row_height).max(1)) as usize;
                    self.expanded = false;
                    ctx.focus.exit_edit();
                    ctx.changed = true;
                    if idx < len {
                        if let Some(f) = self.on_change_state {
                            f(state, idx);
                        }
                        return EventResult::consumed_or_emit(self.on_change.map(|f| f(idx)));
                    }
                    return EventResult::Consumed;
                }
                self.expanded = false;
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
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let inherited = ctx.inherited.inherit(self.style.as_style());
        if inherited.disabled {
            return EventResult::Ignored;
        }
        let header_h = u32::from(self.header_height);
        let header_rect = Rect::new(rect.left(), rect.top(), rect.size.width, header_h);
        let (header_slot, header_focused) = ctx.next_focus_slot();

        if self.expanded {
            return EventResult::Ignored;
        }

        match event {
            UiEvent::Nav(NavEvent::Confirm) if header_focused => {
                self.expanded = true;
                self.hover_idx = (self.selected_fn)(state);
                ctx.focus.enter_edit();
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) if header_rect.contains(pos) => {
                self.expanded = true;
                self.hover_idx = (self.selected_fn)(state);
                ctx.focus.set_current(header_slot);
                ctx.focus.enter_edit();
                ctx.changed = true;
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }
}
