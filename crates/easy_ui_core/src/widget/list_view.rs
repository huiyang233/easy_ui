//! Zero-copy dynamic list widgets (e.g., Wi-Fi lists) that render only visible rows with smooth scrolling.

use core::marker::PhantomData;

use crate::geometry::{Edges, Point, Px, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx, ScrollState};
use crate::render::{Renderer, render_box};
use crate::style::{Axis, Overflow, ScrollStyled, Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::canvas::CanvasPainter;
use crate::widget::flex::draw_vertical_scrollbar;
use crate::widget::traits::Widget;

/// Zero-copy dynamic list widget.
///
/// Borrows `&[Item]` from `&State` via a function pointer without heap-allocating child widgets,
/// and renders only the rows visible within the viewport.
pub struct ListView<State, Item, Msg, S: StyleRef = Style> {
    data_fn: fn(&State) -> &[Item],
    label_fn: fn(&Item) -> &str,
    on_select: Option<fn(usize) -> Msg>,
    on_select_state: Option<fn(&mut State, usize)>,
    item_height: u16,
    item_gap: u16,
    scroll: ScrollState,
    overflow: Overflow,
    style: S,
    _marker: PhantomData<fn() -> Item>,
}

impl<State, Item, Msg> ListView<State, Item, Msg, Style> {
    /// Creates a dynamic list widget.
    ///
    /// - `data_fn`: returns `&[Item]` from `&State` (zero-copy)
    /// - `label_fn`: extracts row display text `&str` from `&Item` (zero-copy)
    #[must_use]
    pub const fn new(data_fn: fn(&State) -> &[Item], label_fn: fn(&Item) -> &str) -> Self {
        Self {
            data_fn,
            label_fn,
            on_select: None,
            on_select_state: None,
            item_height: 28,
            item_gap: 4,
            scroll: ScrollState::new(),
            overflow: Overflow::Auto(Axis::Vertical),
            style: Style::new()
                .padding(Edges::all(4))
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6),
            _marker: PhantomData,
        }
    }
}

impl<State, Item, Msg, S: StyleRef> ListView<State, Item, Msg, S> {
    /// Replaces the list view's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> ListView<State, Item, Msg, &'static Style> {
        ListView {
            data_fn: self.data_fn,
            label_fn: self.label_fn,
            on_select: self.on_select,
            on_select_state: self.on_select_state,
            item_height: self.item_height,
            item_gap: self.item_gap,
            scroll: self.scroll,
            overflow: self.overflow,
            style,
            _marker: PhantomData,
        }
    }

    /// Sets the height of each row.
    #[must_use]
    pub const fn item_height(mut self, height: Px) -> Self {
        self.item_height = height.0;
        self
    }

    /// Sets the vertical gap between rows.
    #[must_use]
    pub const fn item_gap(mut self, gap: Px) -> Self {
        self.item_gap = gap.0;
        self
    }

    /// Binds a strongly-typed message constructor invoked when a row is selected.
    #[must_use]
    pub const fn on_select(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_select = Some(f);
        self
    }

    /// Binds a callback that mutates `&mut State` directly when a row is selected.
    #[must_use]
    pub const fn on_select_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_select_state = Some(f);
        self
    }

    const fn stride(&self) -> u32 {
        (self.item_height as u32).saturating_add(self.item_gap as u32)
    }

    const fn total_content_height(&self, count: usize) -> u32 {
        if count == 0 {
            return 0;
        }
        let rows = (count as u32).saturating_mul(self.item_height as u32);
        let gaps = ((count.saturating_sub(1)) as u32).saturating_mul(self.item_gap as u32);
        rows.saturating_add(gaps)
    }
}

impl<State, Item, Msg> Styled for ListView<State, Item, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Item, Msg, S: StyleRef> ScrollStyled for ListView<State, Item, Msg, S> {
    #[inline]
    fn overflow_mut(&mut self) -> &mut Overflow {
        &mut self.overflow
    }

    #[inline]
    fn overflow_ref(&self) -> Overflow {
        self.overflow
    }
}

impl<State, Item, Msg, S: StyleRef> Widget<State, Msg> for ListView<State, Item, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let items = (self.data_fn)(state);
        let content_h = self
            .total_content_height(items.len())
            .max(u32::from(self.item_height))
            .saturating_add(style.padding.vertical());
        Size::new(
            style.width.resolve(available.width).unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(content_h.min(available.height)),
        )
    }

    fn focus_count(&self, state: &State) -> usize {
        (self.data_fn)(state).len()
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let items = (self.data_fn)(state);
        let content = render_box(ctx.renderer, rect, self.style.as_style(), ctx.theme)?;
        let inherited = ctx.inherited.inherit(self.style.as_style());

        let total_h = self.total_content_height(items.len());
        self.scroll
            .update_bounds(total_h, content.size.height, self.overflow);

        let pushed = ctx.renderer.push_clip(content);

        if items.is_empty() {
            let text = "No items";
            let text_size = ctx.measure_text(text, inherited.font);
            let tx = content
                .left()
                .saturating_add((content.size.width.saturating_sub(text_size.width) / 2) as i32);
            let ty = content
                .top()
                .saturating_add((content.size.height.saturating_sub(text_size.height) / 2) as i32);
            ctx.draw_text(
                Point::new(tx, ty),
                text,
                inherited.font,
                ctx.theme.color(ColorToken::TextMuted),
            )?;
        } else {
            let stride = self.stride().max(1);
            let scroll_y = self.scroll.current_offset();
            let base_slot = ctx.focus_cursor;

            // Smoothly scroll the focused row into view if focus falls inside this list
            if ctx.focus.current() >= base_slot
                && ctx.focus.current() < base_slot.saturating_add(items.len())
            {
                let local_idx = ctx.focus.current().saturating_sub(base_slot);
                let item_y = (local_idx as u32).saturating_mul(stride) as i32;
                self.scroll
                    .ensure_visible(item_y, i32::from(self.item_height), content.size.height as i32);
            }

            let scrollbar_reserve = if self.scroll.max_scroll() > 0 { 6u32 } else { 0u32 };
            let row_w = content.size.width.saturating_sub(scrollbar_reserve);

            for (idx, item) in items.iter().enumerate() {
                let item_top_local = (idx as u32).saturating_mul(stride) as i32;
                let row_y = content.top().saturating_add(item_top_local).saturating_sub(scroll_y);
                let row_rect = Rect::new(content.left(), row_y, row_w, u32::from(self.item_height));

                let is_focused = ctx.next_focus_slot(row_rect);

                // Render only rows intersecting the visible content area (virtual list culling)
                if row_rect.intersect(content).is_empty() {
                    continue;
                }

                let row_bg = if is_focused {
                    ctx.theme.color(ColorToken::Primary)
                } else {
                    ctx.theme.color(ColorToken::Background)
                };
                let row_fg = if is_focused {
                    ctx.theme.color(ColorToken::OnPrimary)
                } else {
                    inherited.resolved_text_color(ctx.theme)
                };

                ctx.renderer
                    .draw_rounded_rect(row_rect, 4, Some(row_bg), None)?;

                let label = (self.label_fn)(item);
                let text_size = ctx.measure_text(label, inherited.font);
                let ty = row_rect
                    .top()
                    .saturating_add((row_rect.size.height.saturating_sub(text_size.height) / 2) as i32);
                ctx.draw_text(
                    Point::new(row_rect.left().saturating_add(8), ty),
                    label,
                    inherited.font,
                    row_fg,
                )?;
            }

            // Draw the right-side vertical scrollbar
            draw_vertical_scrollbar(
                ctx.renderer,
                content,
                total_h,
                self.scroll.current_offset(),
                self.scroll.max_scroll(),
                ctx.theme.color(ColorToken::Border),
            )?;
        }

        if pushed {
            ctx.renderer.pop_clip();
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let len = (self.data_fn)(state).len();
        let content = rect.inset(self.style.as_style().padding);
        let total_h = self.total_content_height(len);
        self.scroll
            .update_bounds(total_h, content.size.height, self.overflow);

        let base_slot = ctx.focus_cursor;
        ctx.focus_cursor = ctx.focus_cursor.saturating_add(len);

        if len == 0 {
            return EventResult::Ignored;
        }

        match event {
            UiEvent::Nav(NavEvent::Confirm) => {
                if ctx.focus.current() >= base_slot
                    && ctx.focus.current() < base_slot.saturating_add(len)
                {
                    let idx = ctx.focus.current().saturating_sub(base_slot);
                    if let Some(f) = self.on_select_state {
                        f(state, idx);
                        ctx.changed = true;
                    }
                    return EventResult::consumed_or_emit(self.on_select.map(|f| f(idx)));
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::Scroll(delta)) => {
                if self.scroll.scroll_by(delta) {
                    ctx.changed = true;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::DragStart { start, .. }) => {
                if self.scroll.max_scroll() > 0 && content.contains(start) {
                    self.scroll.begin_drag();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::DragMove { delta, .. }) => {
                if self.scroll.drag_by(delta.y) {
                    ctx.changed = true;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::DragEnd { .. } | PointerEvent::Cancel) => {
                self.scroll.end_drag();
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) => {
                if content.contains(pos) {
                    let local_y = pos
                        .y
                        .saturating_sub(content.top())
                        .saturating_add(self.scroll.current_offset());
                    if local_y >= 0 {
                        let stride = self.stride().max(1);
                        let idx = (local_y as u32 / stride) as usize;
                        if idx < len {
                            ctx.focus.set_current(base_slot.saturating_add(idx));
                            ctx.changed = true;
                            if let Some(f) = self.on_select_state {
                                f(state, idx);
                            }
                            return EventResult::consumed_or_emit(self.on_select.map(|f| f(idx)));
                        }
                    }
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.scroll.tick(dt_ms)
    }
}

/// Custom list row painter trait for drawing icons, multi-line text, progress bars, badges, etc.
pub trait ListItemPaint<Item> {
    /// Paints a single row (`painter` origin is aligned to the row's top-left corner and clipped to row bounds).
    fn paint_item<R: Renderer>(
        &self,
        item: &Item,
        index: usize,
        focused: bool,
        painter: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error>;
}

/// Zero-copy virtual list widget supporting arbitrary custom row rendering.
///
/// Unlike [`ListView`], [`CustomListView`] provides a local-coordinate [`CanvasPainter`] per visible row
/// for rich layouts such as Wi-Fi signal + SSID + lock icon, or avatar + two-line bio + status dot.
pub struct CustomListView<State, Item, Msg, P, S: StyleRef = Style> {
    data_fn: fn(&State) -> &[Item],
    item_painter: P,
    on_select: Option<fn(usize) -> Msg>,
    on_select_state: Option<fn(&mut State, usize)>,
    item_height: u16,
    item_gap: u16,
    scroll: ScrollState,
    overflow: Overflow,
    style: S,
    _marker: PhantomData<fn() -> Item>,
}

impl<State, Item, Msg, P> CustomListView<State, Item, Msg, P, Style> {
    /// Creates a custom-painted virtual list widget.
    #[must_use]
    pub const fn new(data_fn: fn(&State) -> &[Item], item_painter: P) -> Self {
        Self {
            data_fn,
            item_painter,
            on_select: None,
            on_select_state: None,
            item_height: 40,
            item_gap: 4,
            scroll: ScrollState::new(),
            overflow: Overflow::Auto(Axis::Vertical),
            style: Style::new()
                .padding(Edges::all(4))
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6),
            _marker: PhantomData,
        }
    }
}

impl<State, Item, Msg, P, S: StyleRef> CustomListView<State, Item, Msg, P, S> {
    /// Replaces the custom list view's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> CustomListView<State, Item, Msg, P, &'static Style> {
        CustomListView {
            data_fn: self.data_fn,
            item_painter: self.item_painter,
            on_select: self.on_select,
            on_select_state: self.on_select_state,
            item_height: self.item_height,
            item_gap: self.item_gap,
            scroll: self.scroll,
            overflow: self.overflow,
            style,
            _marker: PhantomData,
        }
    }

    /// Sets the height of each row.
    #[must_use]
    pub const fn item_height(mut self, height: Px) -> Self {
        self.item_height = height.0;
        self
    }

    /// Sets the vertical gap between rows.
    #[must_use]
    pub const fn item_gap(mut self, gap: Px) -> Self {
        self.item_gap = gap.0;
        self
    }

    /// Binds a strongly-typed message emitted when a row is selected.
    #[must_use]
    pub const fn on_select(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_select = Some(f);
        self
    }

    /// Binds a callback that mutates `&mut State` directly when a row is selected.
    #[must_use]
    pub const fn on_select_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_select_state = Some(f);
        self
    }

    const fn stride(&self) -> u32 {
        (self.item_height as u32).saturating_add(self.item_gap as u32)
    }

    const fn total_content_height(&self, count: usize) -> u32 {
        if count == 0 {
            return 0;
        }
        let rows = (count as u32).saturating_mul(self.item_height as u32);
        let gaps = ((count.saturating_sub(1)) as u32).saturating_mul(self.item_gap as u32);
        rows.saturating_add(gaps)
    }
}

impl<State, Item, Msg, P> Styled for CustomListView<State, Item, Msg, P, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Item, Msg, P, S: StyleRef> ScrollStyled for CustomListView<State, Item, Msg, P, S> {
    #[inline]
    fn overflow_mut(&mut self) -> &mut Overflow {
        &mut self.overflow
    }

    #[inline]
    fn overflow_ref(&self) -> Overflow {
        self.overflow
    }
}

impl<State, Item, Msg, P, S: StyleRef> Widget<State, Msg> for CustomListView<State, Item, Msg, P, S>
where
    P: ListItemPaint<Item>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let items = (self.data_fn)(state);
        let content_h = self
            .total_content_height(items.len())
            .max(u32::from(self.item_height))
            .saturating_add(style.padding.vertical());
        Size::new(
            style.width.resolve(available.width).unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(content_h.min(available.height)),
        )
    }

    fn focus_count(&self, state: &State) -> usize {
        (self.data_fn)(state).len()
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let items = (self.data_fn)(state);
        let content = render_box(ctx.renderer, rect, self.style.as_style(), ctx.theme)?;
        let inherited = ctx.inherited.inherit(self.style.as_style());

        let total_h = self.total_content_height(items.len());
        self.scroll
            .update_bounds(total_h, content.size.height, self.overflow);

        let pushed = ctx.renderer.push_clip(content);

        if items.is_empty() {
            let text = "No items";
            let text_size = ctx.measure_text(text, inherited.font);
            let tx = content
                .left()
                .saturating_add((content.size.width.saturating_sub(text_size.width) / 2) as i32);
            let ty = content
                .top()
                .saturating_add((content.size.height.saturating_sub(text_size.height) / 2) as i32);
            ctx.draw_text(
                Point::new(tx, ty),
                text,
                inherited.font,
                ctx.theme.color(ColorToken::TextMuted),
            )?;
        } else {
            let stride = self.stride().max(1);
            let scroll_y = self.scroll.current_offset();
            let base_slot = ctx.focus_cursor;

            if ctx.focus.current() >= base_slot
                && ctx.focus.current() < base_slot.saturating_add(items.len())
            {
                let local_idx = ctx.focus.current().saturating_sub(base_slot);
                let item_y = (local_idx as u32).saturating_mul(stride) as i32;
                self.scroll
                    .ensure_visible(item_y, i32::from(self.item_height), content.size.height as i32);
            }

            let scrollbar_reserve = if self.scroll.max_scroll() > 0 { 6u32 } else { 0u32 };
            let row_w = content.size.width.saturating_sub(scrollbar_reserve);

            for (idx, item) in items.iter().enumerate() {
                let item_top_local = (idx as u32).saturating_mul(stride) as i32;
                let row_y = content.top().saturating_add(item_top_local).saturating_sub(scroll_y);
                let row_rect = Rect::new(content.left(), row_y, row_w, u32::from(self.item_height));

                let is_focused = ctx.next_focus_slot(row_rect);
                if row_rect.intersect(content).is_empty() {
                    continue;
                }

                let row_pushed = ctx.renderer.push_clip(row_rect);
                let mut painter = CanvasPainter::new(
                    row_rect.origin,
                    row_rect.size,
                    ctx.theme,
                    ctx.fonts,
                    ctx.renderer,
                );
                self.item_painter.paint_item(item, idx, is_focused, &mut painter)?;
                if row_pushed {
                    ctx.renderer.pop_clip();
                }
            }

            draw_vertical_scrollbar(
                ctx.renderer,
                content,
                total_h,
                self.scroll.current_offset(),
                self.scroll.max_scroll(),
                ctx.theme.color(ColorToken::Border),
            )?;
        }

        if pushed {
            ctx.renderer.pop_clip();
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let len = (self.data_fn)(state).len();
        let content = rect.inset(self.style.as_style().padding);
        let total_h = self.total_content_height(len);
        self.scroll
            .update_bounds(total_h, content.size.height, self.overflow);

        let base_slot = ctx.focus_cursor;
        ctx.focus_cursor = ctx.focus_cursor.saturating_add(len);

        if len == 0 {
            return EventResult::Ignored;
        }

        match event {
            UiEvent::Nav(NavEvent::Confirm) => {
                if ctx.focus.current() >= base_slot
                    && ctx.focus.current() < base_slot.saturating_add(len)
                {
                    let idx = ctx.focus.current().saturating_sub(base_slot);
                    if let Some(f) = self.on_select_state {
                        f(state, idx);
                        ctx.changed = true;
                    }
                    return EventResult::consumed_or_emit(self.on_select.map(|f| f(idx)));
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::Scroll(delta)) => {
                if self.scroll.scroll_by(delta) {
                    ctx.changed = true;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::DragStart { start, .. }) => {
                if self.scroll.max_scroll() > 0 && content.contains(start) {
                    self.scroll.begin_drag();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::DragMove { delta, .. }) => {
                if self.scroll.drag_by(delta.y) {
                    ctx.changed = true;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::DragEnd { .. } | PointerEvent::Cancel) => {
                self.scroll.end_drag();
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) => {
                if content.contains(pos) {
                    let local_y = pos
                        .y
                        .saturating_sub(content.top())
                        .saturating_add(self.scroll.current_offset());
                    if local_y >= 0 {
                        let stride = self.stride().max(1);
                        let idx = (local_y as u32 / stride) as usize;
                        if idx < len {
                            ctx.focus.set_current(base_slot.saturating_add(idx));
                            ctx.changed = true;
                            if let Some(f) = self.on_select_state {
                                f(state, idx);
                            }
                            return EventResult::consumed_or_emit(self.on_select.map(|f| f(idx)));
                        }
                    }
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.scroll.tick(dt_ms)
    }
}
