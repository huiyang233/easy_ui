//! `Tabs` (standalone tab bar) and `TabView` (all-in-one tabbed container with `.tab(label, widget)` chaining).

use core::marker::PhantomData;

use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, PointerEvent, UiEvent};
use crate::layout::{EditNavAction, EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{FontId, Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

#[inline]
const fn default_tab_bar_style() -> Style {
    Style::new()
        .bg_token(ColorToken::Surface)
        .border(1, ColorValue::Token(ColorToken::Border))
        .radius(6)
}

#[inline]
fn tab_bar_height(style: &Style, font: FontId, ctx_fonts: &dyn crate::render::FontProvider) -> u32 {
    let line_h = u32::from(ctx_fonts.line_height(font));
    let default_h = line_h
        .saturating_add(14)
        .saturating_add(style.padding.vertical());
    style.height.resolve(default_h).unwrap_or(default_h)
}

fn render_tab_bar_items<R: Renderer>(
    rect: Rect,
    style: &Style,
    font: FontId,
    count: usize,
    active: usize,
    label_at: impl Fn(usize) -> &'static str,
    ctx: &mut RenderCtx<'_, '_, R>,
) -> Result<(), R::Error> {
    let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
    if count == 0 || content.is_empty() {
        return Ok(());
    }
    let active = active.min(count.saturating_sub(1));
    let tab_w = (content.size.width / count as u32).max(1);
    let primary = ctx.theme.color(ColorToken::Primary);
    let muted = ctx.theme.color(ColorToken::TextMuted);

    for idx in 0..count {
        let label = label_at(idx);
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
        let ts = ctx.measure_text(label, font);
        let lx = tab_rect
            .left()
            .saturating_add((tab_rect.size.width.saturating_sub(ts.width) / 2) as i32);
        let ly = tab_rect
            .top()
            .saturating_add((tab_rect.size.height.saturating_sub(ts.height) / 2) as i32);
        ctx.draw_text(Point::new(lx, ly), label, font, fg)?;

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

/// Standalone horizontal tab bar widget (pair freely with `Router` or `LazyRouter`; supports `.static_style(&'static Style)`).
pub struct Tabs<'a, State, Msg, S: StyleRef = Style> {
    labels: &'a [&'a str],
    active_fn: fn(&State) -> usize,
    on_change: Option<fn(usize) -> Msg>,
    on_change_state: Option<fn(&mut State, usize)>,
    style: S,
}

impl<'a, State, Msg> Tabs<'a, State, Msg, Style> {
    /// Creates a standalone tabs bar widget (borrows label slices with zero copies).
    #[must_use]
    pub const fn new(labels: &'a [&'a str], active_fn: fn(&State) -> usize) -> Self {
        Self {
            labels,
            active_fn,
            on_change: None,
            on_change_state: None,
            style: default_tab_bar_style(),
        }
    }
}

impl<'a, State, Msg, S: StyleRef> Tabs<'a, State, Msg, S> {
    /// Replaces the tab bar's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Tabs<'a, State, Msg, &'static Style> {
        Tabs {
            labels: self.labels,
            active_fn: self.active_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            style,
        }
    }

    /// Binds a strongly-typed message to emit when the active tab changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Binds a callback to mutate `&mut State` directly when the active tab changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_change_state = Some(f);
        self
    }
}

impl<State, Msg> Styled for Tabs<'_, State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Tabs<'_, State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let h = tab_bar_height(style, inherited.font, ctx.fonts);
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(h),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.as_style().disabled == Some(true) || self.labels.is_empty() {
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
        if !inherited.disabled && !self.labels.is_empty() {
            let _ = ctx.next_focus_slot(rect);
        }

        let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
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
    ) -> EventResult<Msg> {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        if inherited.disabled || self.labels.is_empty() {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = ctx.next_focus_slot();
        let count = self.labels.len();

        let select_tab = |state: &mut State, idx: usize, ctx: &mut EventCtx<'_>| -> EventResult<Msg> {
            if let Some(f) = self.on_change_state {
                f(state, idx);
            }
            ctx.changed = true;
            EventResult::consumed_or_emit(self.on_change.map(|f| f(idx)))
        };

        match ctx.handle_edit_nav(is_focused, event) {
            EditNavAction::Handled => return EventResult::Consumed,
            EditNavAction::Adjust(delta) => {
                let cur = (self.active_fn)(state).min(count.saturating_sub(1));
                let next = (cur as i32 + i32::from(delta)).rem_euclid(count as i32) as usize;
                return select_tab(state, next, ctx);
            }
            EditNavAction::Ignored => {}
        }

        if let UiEvent::Pointer(PointerEvent::Click(pos)) = event
            && rect.contains(pos)
        {
            let content = rect.inset(style.padding);
            let rel_x = pos.x.saturating_sub(content.left()).max(0) as u32;
            let tab_w = (content.size.width / count as u32).max(1);
            let idx = (rel_x / tab_w).min(count.saturating_sub(1) as u32) as usize;
            ctx.focus.set_current(slot);
            return select_tab(state, idx, ctx);
        }
        EventResult::Ignored
    }
}

/// Empty compile-time tab list marker for [`TabView`].
pub struct EmptyTabs;

/// Compile-time linked node pairing a static tab label with its content widget.
pub struct TabEntry<Head, W> {
    head: Head,
    label: &'static str,
    widget: W,
}

/// Zero-allocation heterogeneous tab page list used by [`TabView`].
pub trait TabList<State, Msg> {
    /// Total number of registered tabs.
    fn count(&self) -> usize;
    /// Returns the label of the tab at `index`.
    fn label_at(&self, index: usize) -> &'static str;
    /// Measures the content widget at `index`.
    fn measure_at(&self, index: usize, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size;
    /// Returns the focus slot count of the content widget at `index`.
    fn focus_count_at(&self, index: usize, state: &State) -> usize;
    /// Renders the content widget at `index`.
    fn render_at<R: Renderer>(
        &mut self,
        index: usize,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;
    /// Dispatches an event to the content widget at `index`.
    fn handle_event_at(
        &mut self,
        index: usize,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;
    /// Advances animations on the content widget at `index`.
    fn tick_at(&mut self, index: usize, dt_ms: u32) -> bool;
    /// Advances animations on the content widget at `index` with fine-grained dirty reporting.
    fn tick_dirty_at(&mut self, index: usize, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool;
    /// Returns earliest wakeup delay on the tab page at `index`.
    fn next_tick_at(&self, index: usize) -> Option<u32>;
    /// Renders overlays of the content widget at `index`.
    fn render_overlay_at<R: Renderer>(
        &mut self,
        index: usize,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;
    /// Dispatches overlay events to the content widget at `index`.
    fn handle_overlay_event_at(
        &mut self,
        index: usize,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;
}

impl<State, Msg> TabList<State, Msg> for EmptyTabs {
    fn count(&self) -> usize {
        0
    }

    fn label_at(&self, _index: usize) -> &'static str {
        ""
    }

    fn measure_at(
        &self,
        _index: usize,
        _state: &State,
        _available: Size,
        _ctx: &LayoutCtx<'_>,
    ) -> Size {
        Size::ZERO
    }

    fn focus_count_at(&self, _index: usize, _state: &State) -> usize {
        0
    }

    fn render_at<R: Renderer>(
        &mut self,
        _index: usize,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    fn handle_event_at(
        &mut self,
        _index: usize,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn tick_at(&mut self, _index: usize, _dt_ms: u32) -> bool {
        false
    }

    fn tick_dirty_at(&mut self, _index: usize, _dt_ms: u32, _dirty: &mut DirtyRegion<8>) -> bool {
        false
    }

    fn next_tick_at(&self, _index: usize) -> Option<u32> {
        None
    }

    fn render_overlay_at<R: Renderer>(
        &mut self,
        _index: usize,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    fn handle_overlay_event_at(
        &mut self,
        _index: usize,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }
}

impl<State, Msg, Head, W> TabList<State, Msg> for TabEntry<Head, W>
where
    Head: TabList<State, Msg>,
    W: Widget<State, Msg>,
{
    fn count(&self) -> usize {
        self.head.count().saturating_add(1)
    }

    fn label_at(&self, index: usize) -> &'static str {
        let head_len = self.head.count();
        if index == head_len {
            self.label
        } else {
            self.head.label_at(index)
        }
    }

    fn measure_at(&self, index: usize, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.measure(state, available, ctx)
        } else {
            self.head.measure_at(index, state, available, ctx)
        }
    }

    fn focus_count_at(&self, index: usize, state: &State) -> usize {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.focus_count(state)
        } else {
            self.head.focus_count_at(index, state)
        }
    }

    fn render_at<R: Renderer>(
        &mut self,
        index: usize,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.render(state, rect, ctx)
        } else {
            self.head.render_at(index, state, rect, ctx)
        }
    }

    fn handle_event_at(
        &mut self,
        index: usize,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.handle_event(state, rect, event, ctx)
        } else {
            self.head.handle_event_at(index, state, rect, event, ctx)
        }
    }

    fn tick_at(&mut self, index: usize, dt_ms: u32) -> bool {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.tick(dt_ms)
        } else {
            self.head.tick_at(index, dt_ms)
        }
    }

    fn tick_dirty_at(&mut self, index: usize, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.tick_dirty(dt_ms, dirty)
        } else {
            self.head.tick_dirty_at(index, dt_ms, dirty)
        }
    }

    fn next_tick_at(&self, index: usize) -> Option<u32> {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.next_tick_in_ms()
        } else {
            self.head.next_tick_at(index)
        }
    }

    fn render_overlay_at<R: Renderer>(
        &mut self,
        index: usize,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.render_overlay(state, rect, ctx)
        } else {
            self.head.render_overlay_at(index, state, rect, ctx)
        }
    }

    fn handle_overlay_event_at(
        &mut self,
        index: usize,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let head_len = self.head.count();
        if index == head_len {
            self.widget.handle_overlay_event(state, rect, event, ctx)
        } else {
            self.head
                .handle_overlay_event_at(index, state, rect, event, ctx)
        }
    }
}

/// All-in-one tabbed container pairing each tab label directly with its content widget (supports `.static_style(&'static Style)`).
///
/// Use `TabView` for lightweight self-contained tabbed panels, or use standalone [`Tabs`]
/// paired with `Router` / `LazyRouter` when you need custom layout placement or lazy RAM reuse.
pub struct TabView<State, Msg, Pages = EmptyTabs, S: StyleRef = Style> {
    active_fn: fn(&State) -> usize,
    on_change: Option<fn(usize) -> Msg>,
    on_change_state: Option<fn(&mut State, usize)>,
    bar_style: Style,
    gap: u16,
    pages: Pages,
    last_active: u8,
    style: S,
    _marker: PhantomData<(State, Msg)>,
}

impl<State, Msg> TabView<State, Msg, EmptyTabs, Style> {
    /// Creates an empty `TabView`; append tabs via `.tab("Label", widget)`.
    #[must_use]
    pub const fn new(active_fn: fn(&State) -> usize) -> Self {
        Self {
            active_fn,
            on_change: None,
            on_change_state: None,
            bar_style: default_tab_bar_style(),
            gap: 8,
            pages: EmptyTabs,
            last_active: 0,
            style: Style::new(),
            _marker: PhantomData,
        }
    }
}

impl<State, Msg, Pages, S: StyleRef> TabView<State, Msg, Pages, S> {
    /// Replaces this `TabView`'s outer style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> TabView<State, Msg, Pages, &'static Style> {
        TabView {
            active_fn: self.active_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            bar_style: self.bar_style,
            gap: self.gap,
            pages: self.pages,
            last_active: self.last_active,
            style,
            _marker: PhantomData,
        }
    }

    /// Appends a `(label, content_widget)` tab entry (zero-allocation static composition).
    #[must_use]
    pub fn tab<W>(
        self,
        label: &'static str,
        widget: W,
    ) -> TabView<State, Msg, TabEntry<Pages, W>, S> {
        TabView {
            active_fn: self.active_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            bar_style: self.bar_style,
            gap: self.gap,
            pages: TabEntry {
                head: self.pages,
                label,
                widget,
            },
            last_active: self.last_active,
            style: self.style,
            _marker: PhantomData,
        }
    }

    /// Binds a message callback emitted when the active tab changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Binds a direct `&mut State` callback invoked when the active tab changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_change_state = Some(f);
        self
    }

    /// Sets vertical spacing (px) between the tab bar and the active content panel.
    #[must_use]
    pub const fn gap(mut self, gap: u16) -> Self {
        self.gap = gap;
        self
    }

    /// Customizes the top tab bar box style.
    #[must_use]
    pub const fn bar_style(mut self, style: Style) -> Self {
        self.bar_style = style;
        self
    }

    fn split_rects(
        &self,
        rect: Rect,
        font: FontId,
        fonts: &dyn crate::render::FontProvider,
    ) -> (Rect, Rect) {
        let inner = rect.inset(self.style.as_style().padding);
        let bar_h = tab_bar_height(&self.bar_style, font, fonts).min(inner.size.height);
        let bar_rect = Rect::new(inner.left(), inner.top(), inner.size.width, bar_h);
        let offset_y = bar_h.saturating_add(u32::from(self.gap));
        let content_h = inner.size.height.saturating_sub(offset_y);
        let content_rect = Rect::new(
            inner.left(),
            inner.top().saturating_add(offset_y as i32),
            inner.size.width,
            content_h,
        );
        (bar_rect, content_rect)
    }
}

impl<State, Msg, Pages> Styled for TabView<State, Msg, Pages, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, Pages, S: StyleRef> Widget<State, Msg> for TabView<State, Msg, Pages, S>
where
    Pages: TabList<State, Msg>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let bar_h = tab_bar_height(&self.bar_style, inherited.font, ctx.fonts);
        let count = self.pages.count();
        let active = if count == 0 {
            0
        } else {
            (self.active_fn)(state).min(count.saturating_sub(1))
        };
        let inner_w = available.width.saturating_sub(style.padding.horizontal());
        let inner_h = available
            .height
            .saturating_sub(style.padding.vertical())
            .saturating_sub(bar_h)
            .saturating_sub(u32::from(self.gap));
        let content_sz = self
            .pages
            .measure_at(active, state, Size::new(inner_w, inner_h), ctx);
        let natural_h = bar_h
            .saturating_add(u32::from(self.gap))
            .saturating_add(content_sz.height)
            .saturating_add(style.padding.vertical());
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(natural_h),
        )
    }

    fn focus_count(&self, state: &State) -> usize {
        let count = self.pages.count();
        if self.style.as_style().disabled == Some(true) || count == 0 {
            return 0;
        }
        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        1usize.saturating_add(self.pages.focus_count_at(active, state))
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = *self.style.as_style();
        let _ = render_box(ctx.renderer, rect, &style, ctx.theme)?;
        let count = self.pages.count();
        if count == 0 {
            return Ok(());
        }
        let inherited = ctx.inherited.inherit(&style);
        let bar_font = inherited.inherit(&self.bar_style).font;
        let (bar_rect, content_rect) = self.split_rects(rect, bar_font, ctx.fonts);
        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        self.last_active = active.min(usize::from(u8::MAX)) as u8;

        if !inherited.disabled {
            let _ = ctx.next_focus_slot(bar_rect);
        }
        render_tab_bar_items(
            bar_rect,
            &self.bar_style,
            bar_font,
            count,
            active,
            |i| self.pages.label_at(i),
            ctx,
        )?;

        if !content_rect.is_empty() {
            let saved = ctx.inherited;
            ctx.inherited = inherited;
            let res = self.pages.render_at(active, state, content_rect, ctx);
            ctx.inherited = saved;
            res?;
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
        let count = self.pages.count();
        let inherited = ctx.inherited.inherit(self.style.as_style());
        if inherited.disabled || count == 0 {
            return EventResult::Ignored;
        }
        let bar_font = inherited.inherit(&self.bar_style).font;
        let (bar_rect, content_rect) = self.split_rects(rect, bar_font, ctx.fonts);
        let (bar_slot, bar_focused) = ctx.next_focus_slot();

        let select_tab = |state: &mut State, idx: usize, ctx: &mut EventCtx<'_>| -> EventResult<Msg> {
            if let Some(f) = self.on_change_state {
                f(state, idx);
            }
            ctx.changed = true;
            EventResult::consumed_or_emit(self.on_change.map(|f| f(idx)))
        };

        match ctx.handle_edit_nav(bar_focused, event) {
            EditNavAction::Handled => return EventResult::Consumed,
            EditNavAction::Adjust(delta) => {
                let cur = (self.active_fn)(state).min(count.saturating_sub(1));
                let next = (cur as i32 + i32::from(delta)).rem_euclid(count as i32) as usize;
                return select_tab(state, next, ctx);
            }
            EditNavAction::Ignored => {}
        }

        if let UiEvent::Pointer(PointerEvent::Click(pos)) = event
            && bar_rect.contains(pos)
        {
            let inner = bar_rect.inset(self.bar_style.padding);
            let rel_x = pos.x.saturating_sub(inner.left()).max(0) as u32;
            let tab_w = (inner.size.width / count as u32).max(1);
            let idx = (rel_x / tab_w).min(count.saturating_sub(1) as u32) as usize;
            ctx.focus.set_current(bar_slot);
            return select_tab(state, idx, ctx);
        }

        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        if !content_rect.is_empty() {
            let saved = ctx.inherited;
            ctx.inherited = inherited;
            let res = self
                .pages
                .handle_event_at(active, state, content_rect, event, ctx);
            ctx.inherited = saved;
            return res;
        }
        EventResult::Ignored
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        let count = self.pages.count();
        if count == 0 {
            return false;
        }
        let idx = usize::from(self.last_active).min(count.saturating_sub(1));
        self.pages.tick_at(idx, dt_ms)
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let count = self.pages.count();
        if count == 0 {
            return false;
        }
        let idx = usize::from(self.last_active).min(count.saturating_sub(1));
        self.pages.tick_dirty_at(idx, dt_ms, dirty)
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        let count = self.pages.count();
        if count == 0 {
            return None;
        }
        let idx = usize::from(self.last_active).min(count.saturating_sub(1));
        self.pages.next_tick_at(idx)
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let count = self.pages.count();
        if count == 0 {
            return Ok(());
        }
        let inherited = ctx.inherited.inherit(self.style.as_style());
        let bar_font = inherited.inherit(&self.bar_style).font;
        let (_, content_rect) = self.split_rects(rect, bar_font, ctx.fonts);
        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        self.pages.render_overlay_at(active, state, content_rect, ctx)
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let count = self.pages.count();
        if count == 0 {
            return EventResult::Ignored;
        }
        let inherited = ctx.inherited.inherit(self.style.as_style());
        let bar_font = inherited.inherit(&self.bar_style).font;
        let (_, content_rect) = self.split_rects(rect, bar_font, ctx.fonts);
        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        self.pages
            .handle_overlay_event_at(active, state, content_rect, event, ctx)
    }
}
