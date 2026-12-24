//! Android/iOS-style bottom navigation bar (`BottomNav`) and all-in-one container (`BottomNavView`).
//!
//! - Use [`BottomNav`] as a standalone bottom bar paired with `Router` or `LazyRouter` for heavy multi-page apps.
//! - Use [`BottomNavView`] for lightweight self-contained apps with `.item(label, icon, page)` chaining.

use core::marker::PhantomData;

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, PointerEvent, UiEvent};
use crate::layout::{EditNavAction, EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{FontId, Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::image::{ImageData, ImageFit, render_image_data};
use crate::widget::traits::Widget;

/// A single destination item in [`BottomNav`].
#[derive(Clone, Copy, Debug)]
pub struct BottomNavItem<'a> {
    /// Short navigation label displayed below the icon.
    pub label: &'a str,
    /// Optional icon image (recommended: `Alpha8` or `Mono` SVG mask for automatic active/inactive tinting).
    pub icon: Option<ImageData<'a>>,
    /// Whether to display a small notification badge dot on this item.
    pub badge: bool,
}

impl<'a> BottomNavItem<'a> {
    /// Creates a bottom navigation item with a label and no icon.
    #[must_use]
    pub const fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            badge: false,
        }
    }

    /// Attaches an icon image to this navigation item.
    #[must_use]
    pub const fn icon(mut self, icon: ImageData<'a>) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Enables or disables the notification badge dot.
    #[must_use]
    pub const fn badge(mut self, badge: bool) -> Self {
        self.badge = badge;
        self
    }
}

#[inline]
const fn default_bottom_bar_style() -> Style {
    Style::new().bg_token(ColorToken::Surface)
}

#[inline]
fn resolve_bottom_bar_height(
    style: &Style,
    has_icons: bool,
    font: FontId,
    fonts: &dyn crate::render::FontProvider,
) -> u32 {
    let line_h = u32::from(fonts.line_height(font));
    let default_h = if has_icons {
        line_h.saturating_add(34)
    } else {
        line_h.saturating_add(22)
    }
    .saturating_add(style.padding.vertical());
    style.height.resolve(default_h).unwrap_or(default_h)
}

fn render_bottom_nav_items<'a, R: Renderer>(
    rect: Rect,
    style: &Style,
    font: FontId,
    count: usize,
    active: usize,
    item_at: impl Fn(usize) -> BottomNavItem<'a>,
    ctx: &mut RenderCtx<'_, '_, R>,
) -> Result<(), R::Error> {
    let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
    if count == 0 || content.is_empty() {
        return Ok(());
    }

    // Subtle 1px top separator line along the bottom bar
    let border_col = ctx.theme.color(ColorToken::Border);
    ctx.renderer.fill_rect(
        Rect::new(rect.left(), rect.top(), rect.size.width, 1),
        border_col,
    )?;

    let active = active.min(count.saturating_sub(1));
    let item_w = (content.size.width / count as u32).max(1);
    let primary = ctx.theme.color(ColorToken::Primary);
    let muted = ctx.theme.color(ColorToken::TextMuted);
    let danger = Color::rgb(239, 68, 68);
    let pill_bg = Color::rgba(primary.r, primary.g, primary.b, 36);
    let empty_style = Style::new();

    for idx in 0..count {
        let item = item_at(idx);
        let ix_left = content
            .left()
            .saturating_add((idx as u32).saturating_mul(item_w) as i32);
        let w = if idx + 1 == count {
            content.right().saturating_sub(ix_left).max(0) as u32
        } else {
            item_w
        };
        let cell = Rect::new(ix_left, content.top(), w, content.size.height);
        let is_active = idx == active;
        let fg = if is_active { primary } else { muted };
        let ts = ctx.measure_text(item.label, font);

        if let Some(icon) = item.icon {
            let icon_h = u32::from(icon.height).min(20);
            let icon_w = u32::from(icon.width).min(20);
            let total_h = icon_h.saturating_add(4).saturating_add(ts.height);
            let top_y = cell
                .top()
                .saturating_add((cell.size.height.saturating_sub(total_h) / 2) as i32);

            let pill_w = icon_w.saturating_add(24).min(cell.size.width.saturating_sub(8));
            let pill_h = icon_h.saturating_add(6);
            let pill_x = cell
                .left()
                .saturating_add((cell.size.width.saturating_sub(pill_w) / 2) as i32);
            let pill_y = top_y.saturating_sub(3);

            if is_active && pill_w > 0 && pill_h > 0 {
                ctx.renderer.draw_rounded_rect(
                    Rect::new(pill_x, pill_y, pill_w, pill_h),
                    (pill_h / 2) as u16,
                    Some(pill_bg),
                    None,
                )?;
            }

            let icon_x = cell
                .left()
                .saturating_add((cell.size.width.saturating_sub(icon_w) / 2) as i32);
            let icon_rect = Rect::new(icon_x, top_y, icon_w, icon_h);
            render_image_data(
                icon,
                ImageFit::Contain,
                Some(ColorValue::Custom(fg)),
                &empty_style,
                icon_rect,
                ctx,
            )?;

            if item.badge {
                let bx = icon_rect.right().saturating_add(2);
                let by = icon_rect.top().saturating_add(2);
                ctx.renderer
                    .draw_circle(Point::new(bx, by), 3, Some(danger), None)?;
            }

            let lx = cell
                .left()
                .saturating_add((cell.size.width.saturating_sub(ts.width) / 2) as i32);
            let ly = top_y.saturating_add(icon_h as i32).saturating_add(4);
            ctx.draw_text(Point::new(lx, ly), item.label, font, fg)?;
        } else {
            // Text-only bottom nav item with active pill indicator
            let pill_w = ts
                .width
                .saturating_add(20)
                .min(cell.size.width.saturating_sub(8));
            let pill_h = ts.height.saturating_add(8);
            let pill_x = cell
                .left()
                .saturating_add((cell.size.width.saturating_sub(pill_w) / 2) as i32);
            let pill_y = cell
                .top()
                .saturating_add((cell.size.height.saturating_sub(pill_h) / 2) as i32);

            if is_active && pill_w > 0 && pill_h > 0 {
                ctx.renderer.draw_rounded_rect(
                    Rect::new(pill_x, pill_y, pill_w, pill_h),
                    (pill_h / 2) as u16,
                    Some(pill_bg),
                    None,
                )?;
            }

            let lx = cell
                .left()
                .saturating_add((cell.size.width.saturating_sub(ts.width) / 2) as i32);
            let ly = cell
                .top()
                .saturating_add((cell.size.height.saturating_sub(ts.height) / 2) as i32);
            ctx.draw_text(Point::new(lx, ly), item.label, font, fg)?;

            if item.badge {
                let bx = lx.saturating_add(ts.width as i32).saturating_add(4);
                let by = ly.saturating_add(2);
                ctx.renderer
                    .draw_circle(Point::new(bx, by), 3, Some(danger), None)?;
            }
        }
    }
    Ok(())
}

/// Standalone Android/iOS-style bottom navigation bar (pair freely with `Router` or `LazyRouter`; supports `.static_style(&'static Style)`).
pub struct BottomNav<'a, State, Msg, S: StyleRef = Style> {
    items: &'a [BottomNavItem<'a>],
    active_fn: fn(&State) -> usize,
    on_change: Option<fn(usize) -> Msg>,
    on_change_state: Option<fn(&mut State, usize)>,
    style: S,
}

impl<'a, State, Msg> BottomNav<'a, State, Msg, Style> {
    /// Creates a standalone bottom navigation bar borrowing a slice of [`BottomNavItem`].
    #[must_use]
    pub const fn new(items: &'a [BottomNavItem<'a>], active_fn: fn(&State) -> usize) -> Self {
        Self {
            items,
            active_fn,
            on_change: None,
            on_change_state: None,
            style: default_bottom_bar_style(),
        }
    }
}

impl<'a, State, Msg, S: StyleRef> BottomNav<'a, State, Msg, S> {
    /// Replaces the bottom bar's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> BottomNav<'a, State, Msg, &'static Style> {
        BottomNav {
            items: self.items,
            active_fn: self.active_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            style,
        }
    }

    /// Binds a strongly-typed message emitted when the active destination changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Binds a direct `&mut State` callback invoked when the active destination changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_change_state = Some(f);
        self
    }
}

impl<State, Msg> Styled for BottomNav<'_, State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for BottomNav<'_, State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let has_icons = self.items.iter().any(|i| i.icon.is_some());
        let h = resolve_bottom_bar_height(style, has_icons, inherited.font, ctx.fonts);
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(h),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.as_style().disabled == Some(true) || self.items.is_empty() {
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
        if !inherited.disabled && !self.items.is_empty() {
            let _ = ctx.next_focus_slot(rect);
        }
        let count = self.items.len();
        let active = if count == 0 {
            0
        } else {
            (self.active_fn)(state).min(count.saturating_sub(1))
        };
        render_bottom_nav_items(
            rect,
            style,
            inherited.font,
            count,
            active,
            |i| self.items.get(i).copied().unwrap_or(BottomNavItem::new("")),
            ctx,
        )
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
        if inherited.disabled || self.items.is_empty() {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = ctx.next_focus_slot();
        let count = self.items.len();

        let select_item = |state: &mut State, idx: usize, ctx: &mut EventCtx<'_>| -> EventResult<Msg> {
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
                return select_item(state, next, ctx);
            }
            EditNavAction::Ignored => {}
        }

        if let UiEvent::Pointer(PointerEvent::Click(pos)) = event
            && rect.contains(pos)
        {
            let content = rect.inset(style.padding);
            let rel_x = pos.x.saturating_sub(content.left()).max(0) as u32;
            let item_w = (content.size.width / count as u32).max(1);
            let idx = (rel_x / item_w).min(count.saturating_sub(1) as u32) as usize;
            ctx.focus.set_current(slot);
            return select_item(state, idx, ctx);
        }
        EventResult::Ignored
    }
}

/// Empty compile-time destination list marker for [`BottomNavView`].
pub struct EmptyNavPages;

/// Compile-time linked node pairing a [`BottomNavItem`] with its content widget.
pub struct BottomNavEntry<Head, W> {
    head: Head,
    item: BottomNavItem<'static>,
    widget: W,
}

/// Zero-allocation heterogeneous destination page list used by [`BottomNavView`].
pub trait BottomNavList<State, Msg> {
    /// Total number of registered destinations.
    fn count(&self) -> usize;
    /// Whether any destination includes an icon.
    fn has_icons(&self) -> bool;
    /// Returns the [`BottomNavItem`] metadata at `index`.
    fn item_at(&self, index: usize) -> BottomNavItem<'static>;
    /// Measures the destination widget at `index`.
    fn measure_at(&self, index: usize, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size;
    /// Returns the focus slot count of the destination widget at `index`.
    fn focus_count_at(&self, index: usize, state: &State) -> usize;
    /// Renders the destination widget at `index`.
    fn render_at<R: Renderer>(
        &mut self,
        index: usize,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;
    /// Dispatches an event to the destination widget at `index`.
    fn handle_event_at(
        &mut self,
        index: usize,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;
    /// Advances animations on the destination widget at `index`.
    fn tick_at(&mut self, index: usize, dt_ms: u32) -> bool;
    /// Advances animations on the destination widget at `index` with fine-grained dirty reporting.
    fn tick_dirty_at(&mut self, index: usize, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool;
    /// Returns earliest wakeup delay on the destination page at `index`.
    fn next_tick_at(&self, index: usize) -> Option<u32>;
    /// Renders overlays of the destination widget at `index`.
    fn render_overlay_at<R: Renderer>(
        &mut self,
        index: usize,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;
    /// Dispatches overlay events to the destination widget at `index`.
    fn handle_overlay_event_at(
        &mut self,
        index: usize,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;
}

impl<State, Msg> BottomNavList<State, Msg> for EmptyNavPages {
    fn count(&self) -> usize {
        0
    }

    fn has_icons(&self) -> bool {
        false
    }

    fn item_at(&self, _index: usize) -> BottomNavItem<'static> {
        BottomNavItem::new("")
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

impl<State, Msg, Head, W> BottomNavList<State, Msg> for BottomNavEntry<Head, W>
where
    Head: BottomNavList<State, Msg>,
    W: Widget<State, Msg>,
{
    fn count(&self) -> usize {
        self.head.count().saturating_add(1)
    }

    fn has_icons(&self) -> bool {
        self.item.icon.is_some() || self.head.has_icons()
    }

    fn item_at(&self, index: usize) -> BottomNavItem<'static> {
        let head_len = self.head.count();
        if index == head_len {
            self.item
        } else {
            self.head.item_at(index)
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

/// All-in-one bottom navigation container pairing each destination with its content page (supports `.static_style(&'static Style)`).
///
/// The active content fills the top region while the bottom navigation bar is pinned at the bottom.
/// For large multi-page apps needing `LazyRouter` RAM reuse, pair standalone [`BottomNav`] with `LazyRouter`.
pub struct BottomNavView<State, Msg, Pages = EmptyNavPages, S: StyleRef = Style> {
    active_fn: fn(&State) -> usize,
    on_change: Option<fn(usize) -> Msg>,
    on_change_state: Option<fn(&mut State, usize)>,
    bar_style: Style,
    pages: Pages,
    last_active: u8,
    pending_bar_focus: bool,
    style: S,
    _marker: PhantomData<(State, Msg)>,
}

impl<State, Msg> BottomNavView<State, Msg, EmptyNavPages, Style> {
    /// Creates an empty `BottomNavView`; append destinations via `.item(...)`.
    #[must_use]
    pub const fn new(active_fn: fn(&State) -> usize) -> Self {
        Self {
            active_fn,
            on_change: None,
            on_change_state: None,
            bar_style: default_bottom_bar_style(),
            pages: EmptyNavPages,
            last_active: 0,
            pending_bar_focus: false,
            style: Style::new(),
            _marker: PhantomData,
        }
    }
}

impl<State, Msg, Pages, S: StyleRef> BottomNavView<State, Msg, Pages, S> {
    /// Replaces this `BottomNavView`'s outer style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> BottomNavView<State, Msg, Pages, &'static Style> {
        BottomNavView {
            active_fn: self.active_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            bar_style: self.bar_style,
            pages: self.pages,
            last_active: self.last_active,
            pending_bar_focus: self.pending_bar_focus,
            style,
            _marker: PhantomData,
        }
    }

    /// Appends a destination with label, optional icon, and content widget.
    #[must_use]
    pub fn item<W>(
        self,
        label: &'static str,
        icon: Option<ImageData<'static>>,
        widget: W,
    ) -> BottomNavView<State, Msg, BottomNavEntry<Pages, W>, S> {
        BottomNavView {
            active_fn: self.active_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            bar_style: self.bar_style,
            pages: BottomNavEntry {
                head: self.pages,
                item: BottomNavItem {
                    label,
                    icon,
                    badge: false,
                },
                widget,
            },
            last_active: self.last_active,
            pending_bar_focus: self.pending_bar_focus,
            style: self.style,
            _marker: PhantomData,
        }
    }

    /// Appends a destination with custom [`BottomNavItem`] metadata (e.g., with `.badge(true)`) and content widget.
    #[must_use]
    pub fn entry<W>(
        self,
        item: BottomNavItem<'static>,
        widget: W,
    ) -> BottomNavView<State, Msg, BottomNavEntry<Pages, W>, S> {
        BottomNavView {
            active_fn: self.active_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            bar_style: self.bar_style,
            pages: BottomNavEntry {
                head: self.pages,
                item,
                widget,
            },
            last_active: self.last_active,
            pending_bar_focus: self.pending_bar_focus,
            style: self.style,
            _marker: PhantomData,
        }
    }

    /// Binds a message callback emitted when the active destination changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Binds a direct `&mut State` callback invoked when the active destination changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_change_state = Some(f);
        self
    }

    /// Customizes the bottom bar style (background, padding, explicit height, etc.).
    #[must_use]
    pub const fn bar_style(mut self, style: Style) -> Self {
        self.bar_style = style;
        self
    }

    fn split_rects(
        &self,
        rect: Rect,
        has_icons: bool,
        font: FontId,
        fonts: &dyn crate::render::FontProvider,
    ) -> (Rect, Rect) {
        let inner = rect.inset(self.style.as_style().padding);
        let bar_h = resolve_bottom_bar_height(&self.bar_style, has_icons, font, fonts)
            .min(inner.size.height);
        let content_h = inner.size.height.saturating_sub(bar_h);
        let content_rect = Rect::new(inner.left(), inner.top(), inner.size.width, content_h);
        let bar_rect = Rect::new(
            inner.left(),
            inner.top().saturating_add(content_h as i32),
            inner.size.width,
            bar_h,
        );
        (content_rect, bar_rect)
    }
}

impl<State, Msg, Pages> Styled for BottomNavView<State, Msg, Pages, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, Pages, S: StyleRef> Widget<State, Msg> for BottomNavView<State, Msg, Pages, S>
where
    Pages: BottomNavList<State, Msg>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style
                .height
                .resolve(available.height)
                .unwrap_or(available.height),
        )
    }

    fn focus_count(&self, state: &State) -> usize {
        let count = self.pages.count();
        if self.style.as_style().disabled == Some(true) || count == 0 {
            return 0;
        }
        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        self.pages.focus_count_at(active, state).saturating_add(1)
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
        let has_icons = self.pages.has_icons();
        let (content_rect, bar_rect) = self.split_rects(rect, has_icons, bar_font, ctx.fonts);
        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        self.last_active = active.min(usize::from(u8::MAX)) as u8;

        // Re-anchor focus onto the bottom bar BEFORE rendering the newly switched page so
        // variable page focus counts never cause focus to drift into page content or stall edit mode.
        if self.pending_bar_focus && !inherited.disabled {
            self.pending_bar_focus = false;
            let content_slots = if content_rect.is_empty() {
                0
            } else {
                self.pages.focus_count_at(active, state)
            };
            ctx.focus
                .set_current(ctx.focus_cursor.saturating_add(content_slots));
        }

        if !content_rect.is_empty() {
            let saved = ctx.inherited;
            ctx.inherited = inherited;
            let res = self.pages.render_at(active, state, content_rect, ctx);
            ctx.inherited = saved;
            res?;
        }

        if !inherited.disabled {
            let _ = ctx.next_focus_slot(bar_rect);
        }
        render_bottom_nav_items(
            bar_rect,
            &self.bar_style,
            bar_font,
            count,
            active,
            |i| self.pages.item_at(i),
            ctx,
        )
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
        let has_icons = self.pages.has_icons();
        let (content_rect, bar_rect) = self.split_rects(rect, has_icons, bar_font, ctx.fonts);
        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        self.last_active = active.min(usize::from(u8::MAX)) as u8;

        // If the previous interaction switched destinations (e.g. fast encoder spins before render),
        // immediately re-anchor focus to the updated `bar_slot` before dispatching to page content.
        if self.pending_bar_focus {
            self.pending_bar_focus = false;
            let content_slots = if content_rect.is_empty() {
                0
            } else {
                self.pages.focus_count_at(active, state)
            };
            ctx.focus
                .set_current(ctx.focus_cursor.saturating_add(content_slots));
        }

        // 1. Dispatch to active page content (matches render focus slot order: content first, bottom bar last)
        let mut res = EventResult::Ignored;
        if !content_rect.is_empty() {
            let saved = ctx.inherited;
            ctx.inherited = inherited;
            res = self
                .pages
                .handle_event_at(active, state, content_rect, event, ctx);
            ctx.inherited = saved;
        }

        // 2. Claim bottom bar focus slot and handle bottom bar interactions
        let (bar_slot, bar_focused) = ctx.next_focus_slot();
        if res.is_handled() {
            return res;
        }

        match ctx.handle_edit_nav(bar_focused, event) {
            EditNavAction::Handled => return EventResult::Consumed,
            EditNavAction::Adjust(delta) => {
                let cur = (self.active_fn)(state).min(count.saturating_sub(1));
                let next = (cur as i32 + i32::from(delta)).rem_euclid(count as i32) as usize;
                self.pending_bar_focus = true;
                if let Some(f) = self.on_change_state {
                    f(state, next);
                }
                ctx.changed = true;
                return EventResult::consumed_or_emit(self.on_change.map(|f| f(next)));
            }
            EditNavAction::Ignored => {}
        }

        if let UiEvent::Pointer(PointerEvent::Click(pos)) = event
            && bar_rect.contains(pos)
        {
            let inner = bar_rect.inset(self.bar_style.padding);
            let rel_x = pos.x.saturating_sub(inner.left()).max(0) as u32;
            let item_w = (inner.size.width / count as u32).max(1);
            let idx = (rel_x / item_w).min(count.saturating_sub(1) as u32) as usize;
            ctx.focus.set_current(bar_slot);
            self.pending_bar_focus = true;
            if let Some(f) = self.on_change_state {
                f(state, idx);
            }
            ctx.changed = true;
            return EventResult::consumed_or_emit(self.on_change.map(|f| f(idx)));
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
        let (content_rect, _) = self.split_rects(rect, self.pages.has_icons(), bar_font, ctx.fonts);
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
        let (content_rect, _) = self.split_rects(rect, self.pages.has_icons(), bar_font, ctx.fonts);
        let active = (self.active_fn)(state).min(count.saturating_sub(1));
        self.pages
            .handle_overlay_event_at(active, state, content_rect, event, ctx)
    }
}
