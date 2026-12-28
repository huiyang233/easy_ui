//! Flex (`Column` / `Row`) and `Container` (CSS `div`-like) containers with zero-cost optional `Overflow` scrolling,
//! exact-capacity layout caching, and non-generic outlined layout math for minimal Flash and RAM footprint.

use crate::geometry::{Rect, Size};
use crate::input::{EventResult, PointerEvent, UiEvent};
use crate::layout::{EventCtx, FlexDirection, LayoutCtx, NoScroll, RenderCtx, ScrollSlot, ScrollState};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{
    Axis, ContainerStyled, LayoutStyle, MainAlign, Overflow, ScrollStyled, Style, StyleRef, Styled,
    Visibility,
};
use crate::theme::ColorToken;
use crate::widget::children::{
    ChildList, ChildPair, ChildSizeCache, EmptyChildren, EmptyLayoutCache, FlexCacheSlot,
    FlowMetrics,
};
use crate::widget::traits::{Widget, min_opt_ms};

/// Flex layout container (supports `Position::Absolute` children, `.children((...))` tuples,
/// zero-cost optional `Overflow` scrolling, exact-capacity layout cache, and `.static_style(&'static Style)`).
#[derive(Clone, Debug)]
pub struct Flex<
    Children: ChildSizeCache = EmptyChildren,
    S: StyleRef = Style,
    Sc: ScrollSlot = NoScroll,
> {
    direction: FlexDirection,
    children: Children,
    scroll: Sc,
    style: S,
    layout: LayoutStyle,
    layout_cache: Children::LayoutCache,
}

/// Vertical Flex layout constructor.
pub struct Column;

impl Column {
    /// Creates an empty vertical layout container (0 B scroll tax, 0 B cache tax).
    #[must_use]
    #[allow(clippy::new_ret_no_self)]
    pub const fn new() -> Flex<EmptyChildren, Style, NoScroll> {
        Flex {
            direction: FlexDirection::Column,
            children: EmptyChildren,
            scroll: NoScroll,
            style: Style::new(),
            layout: LayoutStyle::new(),
            layout_cache: EmptyLayoutCache,
        }
    }
}

/// Horizontal Flex layout constructor.
pub struct Row;

impl Row {
    /// Creates an empty horizontal layout container (0 B scroll tax, 0 B cache tax).
    #[must_use]
    #[allow(clippy::new_ret_no_self)]
    pub const fn new() -> Flex<EmptyChildren, Style, NoScroll> {
        Flex {
            direction: FlexDirection::Row,
            children: EmptyChildren,
            scroll: NoScroll,
            style: Style::new(),
            layout: LayoutStyle::new(),
            layout_cache: EmptyLayoutCache,
        }
    }
}

/// Generic single-box container constructor (similar to CSS `<div>`: spacer/swatch or single-child wrapper).
pub struct Container;

impl Container {
    /// Creates an empty container (useful for solid blocks, spacers, or rounded boxes; 0 B scroll/cache tax).
    #[must_use]
    pub const fn empty() -> Flex<EmptyChildren, Style, NoScroll> {
        Column::new()
    }

    /// Creates a container wrapping a single child widget.
    #[must_use]
    #[allow(clippy::new_ret_no_self)]
    pub fn new<W>(child: W) -> Flex<ChildPair<EmptyChildren, W>, Style, NoScroll> {
        Column::new().child(child)
    }
}

impl<Children: ChildSizeCache, S: StyleRef, Sc: ScrollSlot> Flex<Children, S, Sc> {
    /// Replaces this container's style with a Flash-resident `&'static Style` pointer (saves ~58 B RAM on 32-bit MCUs).
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Flex<Children, &'static Style, Sc> {
        Flex {
            direction: self.direction,
            children: self.children,
            scroll: self.scroll,
            style,
            layout: self.layout,
            layout_cache: self.layout_cache,
        }
    }

    /// Appends a strongly-typed child widget (compile-time static composition, zero heap allocation).
    #[must_use]
    pub fn child<W>(self, widget: W) -> Flex<ChildPair<Children, W>, S, Sc> {
        Flex {
            direction: self.direction,
            children: ChildPair {
                head: self.children,
                tail: widget,
            },
            scroll: self.scroll,
            style: self.style,
            layout: self.layout,
            layout_cache: <ChildPair<Children, W> as ChildSizeCache>::LayoutCache::empty(),
        }
    }

    /// Configures the overflow and scrolling policy, allocating [`ScrollState`] only for containers that opt in.
    #[must_use]
    pub fn overflow(mut self, overflow: Overflow) -> Flex<Children, S, ScrollState> {
        self.layout.overflow = overflow;
        Flex {
            direction: self.direction,
            children: self.children,
            scroll: ScrollState::new(),
            style: self.style,
            layout: self.layout,
            layout_cache: self.layout_cache,
        }
    }

    /// Convenience toggle: enables or disables vertical scrolling (allocating [`ScrollState`] only when called).
    #[must_use]
    pub fn scrollable(self, enabled: bool) -> Flex<Children, S, ScrollState> {
        let ov = if enabled {
            Overflow::Auto(Axis::Vertical)
        } else {
            Overflow::Hidden
        };
        self.overflow(ov)
    }
}

impl<S: StyleRef, Sc: ScrollSlot> Flex<EmptyChildren, S, Sc> {
    /// Sets a tuple of 1–12 heterogeneous child widgets (e.g., `.children((a, b, c))`, zero heap allocation).
    #[must_use]
    pub fn children<T: ChildSizeCache>(self, children: T) -> Flex<T, S, Sc> {
        Flex {
            direction: self.direction,
            children,
            scroll: self.scroll,
            style: self.style,
            layout: self.layout,
            layout_cache: T::LayoutCache::empty(),
        }
    }
}

impl<Children: ChildSizeCache, Sc: ScrollSlot> Styled for Flex<Children, Style, Sc> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<Children: ChildSizeCache, S: StyleRef> ScrollStyled for Flex<Children, S, ScrollState> {
    #[inline]
    fn overflow_mut(&mut self) -> &mut Overflow {
        &mut self.layout.overflow
    }

    #[inline]
    fn overflow_ref(&self) -> Overflow {
        self.layout.overflow
    }
}

impl<Children: ChildSizeCache, S: StyleRef, Sc: ScrollSlot> ContainerStyled
    for Flex<Children, S, Sc>
{
    #[inline]
    fn layout_style_mut(&mut self) -> &mut LayoutStyle {
        &mut self.layout
    }

    #[inline]
    fn layout_style_ref(&self) -> &LayoutStyle {
        &self.layout
    }
}

// ============================================================================
// Non-generic outlined Flex layout helpers (1 copy in Flash across all Flex types!)
// ============================================================================

/// Computes `(total_content_main, start_offset, eff_gap, extra_per_grow)` from measured flow metrics.
#[inline(never)]
fn distribute_flex_metrics(
    metrics: &FlowMetrics,
    gap_u16: u16,
    main_align: MainAlign,
    direction: FlexDirection,
    content_size: Size,
) -> (u32, i32, u32, u32) {
    let gap = u32::from(gap_u16);
    let total_gaps = if metrics.flow_count > 1 {
        gap.saturating_mul((metrics.flow_count.saturating_sub(1)) as u32)
    } else {
        0
    };
    let total_content_main = metrics.base_main.saturating_add(total_gaps);
    let available_main = match direction {
        FlexDirection::Column => content_size.height,
        FlexDirection::Row => content_size.width,
    };
    let free_space = available_main.saturating_sub(total_content_main);

    if let Some(extra_per_grow) = free_space.checked_div(metrics.total_grow) {
        (total_content_main, 0, gap, extra_per_grow)
    } else {
        let (start_offset, effective_gap) = match main_align {
            MainAlign::Start => (0, gap),
            MainAlign::Center => (
                (available_main as i32).saturating_sub(total_content_main as i32) / 2,
                gap,
            ),
            MainAlign::End => (free_space as i32, gap),
            MainAlign::SpaceBetween => {
                if metrics.flow_count > 1 {
                    let extra_gap = free_space / (metrics.flow_count.saturating_sub(1) as u32);
                    (0, gap.saturating_add(extra_gap))
                } else {
                    (0, gap)
                }
            }
            MainAlign::SpaceAround => {
                if metrics.flow_count > 0 {
                    let per_item = free_space / (metrics.flow_count as u32);
                    ((per_item / 2) as i32, gap.saturating_add(per_item))
                } else {
                    (0, gap)
                }
            }
            MainAlign::SpaceEvenly => {
                if metrics.flow_count > 0 {
                    let slot = free_space / (metrics.flow_count.saturating_add(1) as u32);
                    (slot as i32, gap.saturating_add(slot))
                } else {
                    (0, gap)
                }
            }
        };
        (total_content_main, start_offset, effective_gap, 0)
    }
}

/// Computes the final measured outer size of a `Flex` container from child flow metrics.
#[inline(never)]
fn resolve_flex_measure_size(
    style: &Style,
    layout: LayoutStyle,
    direction: FlexDirection,
    available: Size,
    metrics: &FlowMetrics,
) -> Size {
    let total_gaps = if metrics.flow_count > 1 {
        u32::from(layout.gap).saturating_mul((metrics.flow_count.saturating_sub(1)) as u32)
    } else {
        0
    };
    let main = metrics.base_main.saturating_add(total_gaps);
    let (raw_w, raw_h) = match direction {
        FlexDirection::Column => (metrics.max_cross, main),
        FlexDirection::Row => (main, metrics.max_cross),
    };
    let mut content_w = raw_w.saturating_add(style.padding.horizontal());
    let mut content_h = raw_h.saturating_add(style.padding.vertical());
    if let Some(axis) = layout.overflow.axis() {
        if axis.allows_horizontal() {
            content_w = content_w.min(available.width);
        }
        if axis.allows_vertical() {
            content_h = content_h.min(available.height);
        }
    }
    Size::new(
        style.width.resolve(available.width).unwrap_or(content_w),
        style.height.resolve(available.height).unwrap_or(content_h),
    )
}

/// Non-generic Flex pointer scroll/drag event handler (called only on scrollable containers).
#[inline(never)]
fn handle_scroll_pointer_event<Sc: ScrollSlot>(
    scroll: &mut Sc,
    direction: FlexDirection,
    content_rect: Rect,
    event: UiEvent,
    already_handled: bool,
    changed: &mut bool,
) -> bool {
    match event {
        UiEvent::Pointer(PointerEvent::DragEnd { .. } | PointerEvent::Cancel) => {
            scroll.end_drag();
            false
        }
        UiEvent::Pointer(PointerEvent::Scroll(delta)) if !already_handled => {
            if scroll.scroll_by(delta) {
                *changed = true;
                true
            } else {
                false
            }
        }
        UiEvent::Pointer(PointerEvent::DragStart { start, .. }) if !already_handled => {
            if scroll.max_scroll() > 0 && content_rect.contains(start) {
                scroll.begin_drag();
                true
            } else {
                false
            }
        }
        UiEvent::Pointer(PointerEvent::DragMove { delta, .. }) if !already_handled => {
            let d = match direction {
                FlexDirection::Column => delta.y,
                FlexDirection::Row => delta.x,
            };
            if scroll.drag_by(d) {
                *changed = true;
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

impl<State, Msg, Children, S, Sc> Widget<State, Msg> for Flex<Children, S, Sc>
where
    Children: ChildList<State, Msg>,
    S: StyleRef,
    Sc: ScrollSlot,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        if style.visibility == Visibility::Gone {
            return Size::ZERO;
        }
        let child_ctx = ctx.child(style);
        let inner_avail = Size::new(
            available.width.saturating_sub(style.padding.horizontal()),
            available.height.saturating_sub(style.padding.vertical()),
        );
        let metrics = self
            .children
            .measure_flow(state, inner_avail, self.direction, &child_ctx);
        resolve_flex_measure_size(style, self.layout, self.direction, available, &metrics)
    }

    fn focus_count(&self, state: &State) -> usize {
        if self.style.as_style().visibility != Visibility::Visible {
            return 0;
        }
        self.children.focus_count(state)
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = *self.style.as_style();
        if style.visibility != Visibility::Visible {
            return Ok(());
        }
        // Off-band culling for subsequent bands: keep `focus_cursor` synchronized for lower bands
        if ctx.is_subsequent_band && rect.intersect(ctx.renderer.raster_clip()).is_empty() {
            ctx.focus_cursor = ctx.focus_cursor.saturating_add(self.focus_count(state));
            return Ok(());
        }

        let content_rect = render_box(ctx.renderer, rect, &style, ctx.theme)?;
        if self.children.child_len() == 0 {
            return Ok(());
        }

        let prev_inherited = ctx.inherited;
        ctx.inherited = ctx.inherited.inherit(&style);

        let (total_main, start_offset, eff_gap, extra_per_grow) =
            if let Some((tm, so, eg, epg, _)) =
                self.layout_cache.get(ctx.frame_id, content_rect.size)
            {
                (tm, so, eg, epg)
            } else {
                let layout_ctx = LayoutCtx {
                    theme: ctx.theme,
                    inherited: ctx.inherited,
                    fonts: ctx.fonts,
                };
                let metrics = self.children.measure_flow(
                    state,
                    content_rect.size,
                    self.direction,
                    &layout_ctx,
                );
                let (tm, so, eg, epg) = distribute_flex_metrics(
                    &metrics,
                    self.layout.gap,
                    self.layout.main_align,
                    self.direction,
                    content_rect.size,
                );
                self.layout_cache.store(
                    ctx.frame_id,
                    content_rect.size,
                    tm,
                    so,
                    eg,
                    epg,
                    &metrics.child_sizes,
                );
                (tm, so, eg, epg)
            };

        let viewport_main = match self.direction {
            FlexDirection::Column => content_rect.size.height,
            FlexDirection::Row => content_rect.size.width,
        };
        self.scroll.update_bounds_for_direction(
            total_main,
            viewport_main,
            self.layout.overflow,
            self.direction,
        );

        let pushed = ctx.renderer.push_clip(content_rect);
        let mut cursor_main = start_offset;
        let mut child_idx = 0usize;
        let mut focused_span = None;
        self.children.render_children(
            state,
            content_rect,
            self.direction,
            self.layout.cross_align,
            eff_gap,
            extra_per_grow,
            self.scroll.current_offset(),
            &mut cursor_main,
            self.layout_cache.sizes(),
            &mut child_idx,
            ctx,
            &mut focused_span,
        )?;

        if let Some((item_start, item_len)) = focused_span {
            self.scroll
                .ensure_visible(item_start, item_len, viewport_main as i32);
        }

        if self.scroll.max_scroll() > 0 {
            let bar_color = ctx.theme.color(ColorToken::Border);
            match self.direction {
                FlexDirection::Column => draw_vertical_scrollbar(
                    ctx.renderer,
                    content_rect,
                    total_main,
                    self.scroll.current_offset(),
                    self.scroll.max_scroll(),
                    bar_color,
                )?,
                FlexDirection::Row => draw_horizontal_scrollbar(
                    ctx.renderer,
                    content_rect,
                    total_main,
                    self.scroll.current_offset(),
                    self.scroll.max_scroll(),
                    bar_color,
                )?,
            }
        }

        if pushed {
            ctx.renderer.pop_clip();
        }
        ctx.inherited = prev_inherited;
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let style = *self.style.as_style();
        if style.visibility != Visibility::Visible || self.children.child_len() == 0 {
            return EventResult::Ignored;
        }
        let content_rect = rect.inset(style.padding);
        let prev_inherited = ctx.inherited;
        ctx.inherited = ctx.inherited.inherit(&style);

        let layout_ctx = LayoutCtx {
            theme: ctx.theme,
            inherited: ctx.inherited,
            fonts: ctx.fonts,
        };
        let metrics =
            self.children
                .measure_flow(state, content_rect.size, self.direction, &layout_ctx);
        let (total_main, start_offset, eff_gap, extra_per_grow) = distribute_flex_metrics(
            &metrics,
            self.layout.gap,
            self.layout.main_align,
            self.direction,
            content_rect.size,
        );
        let viewport_main = match self.direction {
            FlexDirection::Column => content_rect.size.height,
            FlexDirection::Row => content_rect.size.width,
        };
        self.scroll.update_bounds_for_direction(
            total_main,
            viewport_main,
            self.layout.overflow,
            self.direction,
        );

        // Children consume events first and reuse `metrics.child_sizes` (avoiding double `measure` per event!)
        let mut cursor_main = start_offset;
        let mut child_idx = 0usize;
        let mut res = self.children.handle_children_event(
            state,
            content_rect,
            self.direction,
            self.layout.cross_align,
            eff_gap,
            extra_per_grow,
            self.scroll.current_offset(),
            &mut cursor_main,
            &metrics.child_sizes,
            &mut child_idx,
            event,
            ctx,
        );

        if handle_scroll_pointer_event(
            &mut self.scroll,
            self.direction,
            content_rect,
            event,
            res.is_handled(),
            &mut ctx.changed,
        ) {
            res = EventResult::Consumed;
        }

        ctx.inherited = prev_inherited;
        res
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        let a = self.scroll.tick(dt_ms);
        let b = self.children.tick_children(dt_ms);
        a || b
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let scrolled = self.scroll.tick(dt_ms);
        if scrolled {
            dirty.mark_full();
        }
        let child_moved = self.children.tick_children_dirty(dt_ms, dirty);
        scrolled || child_moved
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        min_opt_ms(
            self.scroll.next_tick_in_ms(),
            self.children.next_tick_children_ms(),
        )
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.children.render_children_overlay(state, rect, ctx)
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        self.children
            .handle_children_overlay_event(state, rect, event, ctx)
    }
}

/// Non-generic vertical scrollbar helper (pure 32-bit math) shared by `Flex`, `ListView`, and `CustomListView`.
#[inline(never)]
pub(crate) fn draw_vertical_scrollbar<R: Renderer>(
    renderer: &mut R,
    content_rect: Rect,
    total_h: u32,
    scroll_offset: i32,
    max_scroll: i32,
    color: crate::color::Color,
) -> Result<(), R::Error> {
    if max_scroll <= 0 || total_h == 0 || content_rect.size.width < 6 {
        return Ok(());
    }
    let bar_w = 3u32;
    let track_h = content_rect.size.height;
    let thumb_h = (track_h.saturating_mul(track_h) / total_h).clamp(12, track_h);
    let max_thumb_y = track_h.saturating_sub(thumb_h);
    let scroll_u = scroll_offset.max(0) as u32;
    let max_u = max_scroll.max(1) as u32;
    let thumb_y = (scroll_u.saturating_mul(max_thumb_y) / max_u) as i32;
    let bar_rect = Rect::new(
        content_rect.right().saturating_sub(bar_w as i32),
        content_rect.top().saturating_add(thumb_y),
        bar_w,
        thumb_h,
    );
    renderer.fill_rect(bar_rect, color)
}

/// Non-generic horizontal scrollbar helper (pure 32-bit math) for horizontally scrolling `Row` containers.
#[inline(never)]
pub(crate) fn draw_horizontal_scrollbar<R: Renderer>(
    renderer: &mut R,
    content_rect: Rect,
    total_w: u32,
    scroll_offset: i32,
    max_scroll: i32,
    color: crate::color::Color,
) -> Result<(), R::Error> {
    if max_scroll <= 0 || total_w == 0 || content_rect.size.height < 6 {
        return Ok(());
    }
    let bar_h = 3u32;
    let track_w = content_rect.size.width;
    let thumb_w = (track_w.saturating_mul(track_w) / total_w).clamp(12, track_w);
    let max_thumb_x = track_w.saturating_sub(thumb_w);
    let scroll_u = scroll_offset.max(0) as u32;
    let max_u = max_scroll.max(1) as u32;
    let thumb_x = (scroll_u.saturating_mul(max_thumb_x) / max_u) as i32;
    let bar_rect = Rect::new(
        content_rect.left().saturating_add(thumb_x),
        content_rect.bottom().saturating_sub(bar_h as i32),
        thumb_w,
        bar_h,
    );
    renderer.fill_rect(bar_rect, color)
}
