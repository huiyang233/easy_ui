//! Flex (`Column` / `Row`) and `Container` (CSS `div`-like) containers with built-in `Overflow` clipping and smooth scrolling.

use crate::geometry::{Rect, Size};
use crate::input::{EventResult, PointerEvent, UiEvent};
use crate::layout::{EventCtx, FlexDirection, LayoutCtx, RenderCtx, ScrollState};
use crate::render::{Renderer, render_box};
use crate::style::{
    ContainerStyled, LayoutStyle, MainAlign, Overflow, ScrollStyled, Style, StyleRef, Styled,
    Visibility,
};
use crate::theme::ColorToken;
use crate::widget::children::{ChildList, ChildPair, EmptyChildren, MAX_CACHED_CHILDREN};
use crate::widget::traits::Widget;

/// Per-frame layout cache stored inside `Flex` to eliminate redundant `measure()` calls
/// both within a single frame (distribution + child rect pass) and across multi-band strip renders.
#[derive(Clone, Copy, Debug)]
struct FlexLayoutCache {
    frame_id: u16,
    content_size: Size,
    total_main: u32,
    start_offset: i32,
    eff_gap: u32,
    extra_per_grow: u32,
    child_sizes: [(u16, u16); MAX_CACHED_CHILDREN],
}

impl FlexLayoutCache {
    const fn empty() -> Self {
        Self {
            frame_id: 0,
            content_size: Size::ZERO,
            total_main: 0,
            start_offset: 0,
            eff_gap: 0,
            extra_per_grow: 0,
            child_sizes: [(u16::MAX, u16::MAX); MAX_CACHED_CHILDREN],
        }
    }
}

/// Flex layout container (supports `Position::Absolute` children, `.children((...))` tuples, `Overflow` scrolling, and `.static_style(&'static Style)`).
#[derive(Clone, Debug)]
pub struct Flex<Children = EmptyChildren, S: StyleRef = Style> {
    direction: FlexDirection,
    children: Children,
    scroll: ScrollState,
    style: S,
    layout: LayoutStyle,
    layout_cache: FlexLayoutCache,
}

/// Vertical Flex layout constructor.
pub struct Column;

impl Column {
    /// Creates an empty vertical layout container.
    #[must_use]
    #[allow(clippy::new_ret_no_self)]
    pub const fn new() -> Flex<EmptyChildren, Style> {
        Flex {
            direction: FlexDirection::Column,
            children: EmptyChildren,
            scroll: ScrollState::new(),
            style: Style::new(),
            layout: LayoutStyle::new(),
            layout_cache: FlexLayoutCache::empty(),
        }
    }
}

/// Horizontal Flex layout constructor.
pub struct Row;

impl Row {
    /// Creates an empty horizontal layout container.
    #[must_use]
    #[allow(clippy::new_ret_no_self)]
    pub const fn new() -> Flex<EmptyChildren, Style> {
        Flex {
            direction: FlexDirection::Row,
            children: EmptyChildren,
            scroll: ScrollState::new(),
            style: Style::new(),
            layout: LayoutStyle::new(),
            layout_cache: FlexLayoutCache::empty(),
        }
    }
}

/// Generic single-box container constructor (similar to CSS `<div>`: spacer/swatch or single-child wrapper).
pub struct Container;

impl Container {
    /// Creates an empty container (useful for solid blocks, spacers, or rounded boxes).
    #[must_use]
    pub const fn empty() -> Flex<EmptyChildren, Style> {
        Column::new()
    }

    /// Creates a container wrapping a single child widget.
    #[must_use]
    #[allow(clippy::new_ret_no_self)]
    pub fn new<W>(child: W) -> Flex<ChildPair<EmptyChildren, W>, Style> {
        Column::new().child(child)
    }
}

impl<Children, S: StyleRef> Flex<Children, S> {
    /// Replaces this container's style with a Flash-resident `&'static Style` pointer (saves ~58 B RAM on 32-bit MCUs).
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Flex<Children, &'static Style> {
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
    pub fn child<W>(self, widget: W) -> Flex<ChildPair<Children, W>, S> {
        Flex {
            direction: self.direction,
            children: ChildPair {
                head: self.children,
                tail: widget,
            },
            scroll: self.scroll,
            style: self.style,
            layout: self.layout,
            layout_cache: FlexLayoutCache::empty(),
        }
    }
}

impl<S: StyleRef> Flex<EmptyChildren, S> {
    /// Sets a tuple of 1–12 heterogeneous child widgets (e.g., `.children((a, b, c))`, zero heap allocation).
    #[must_use]
    pub fn children<T>(self, children: T) -> Flex<T, S> {
        Flex {
            direction: self.direction,
            children,
            scroll: self.scroll,
            style: self.style,
            layout: self.layout,
            layout_cache: FlexLayoutCache::empty(),
        }
    }
}

impl<Children> Styled for Flex<Children, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<Children, S: StyleRef> ScrollStyled for Flex<Children, S> {
    #[inline]
    fn overflow_mut(&mut self) -> &mut Overflow {
        &mut self.layout.overflow
    }

    #[inline]
    fn overflow_ref(&self) -> Overflow {
        self.layout.overflow
    }
}

impl<Children, S: StyleRef> ContainerStyled for Flex<Children, S> {
    #[inline]
    fn layout_style_mut(&mut self) -> &mut LayoutStyle {
        &mut self.layout
    }

    #[inline]
    fn layout_style_ref(&self) -> &LayoutStyle {
        &self.layout
    }
}

impl<Children, S: StyleRef> Flex<Children, S> {
    fn compute_distribution_with_sizes<State, Msg>(
        &self,
        state: &State,
        content_size: Size,
        ctx: &LayoutCtx<'_>,
    ) -> (u32, i32, u32, u32, [(u16, u16); MAX_CACHED_CHILDREN])
    where
        Children: ChildList<State, Msg>,
    {
        let metrics = self
            .children
            .measure_flow(state, content_size, self.direction, ctx);
        let gap = u32::from(self.layout.gap);
        let total_gaps = if metrics.flow_count > 1 {
            gap.saturating_mul((metrics.flow_count.saturating_sub(1)) as u32)
        } else {
            0
        };
        let total_content_main = metrics.base_main.saturating_add(total_gaps);
        let available_main = match self.direction {
            FlexDirection::Column => content_size.height,
            FlexDirection::Row => content_size.width,
        };
        let free_space = available_main.saturating_sub(total_content_main);

        if let Some(extra_per_grow) = free_space.checked_div(metrics.total_grow) {
            (
                total_content_main,
                0,
                gap,
                extra_per_grow,
                metrics.child_sizes,
            )
        } else {
            let (start_offset, effective_gap) = match self.layout.main_align {
                MainAlign::Start => (0, gap),
                MainAlign::Center => ((free_space / 2) as i32, gap),
                MainAlign::End => (free_space as i32, gap),
                MainAlign::SpaceBetween => {
                    if metrics.flow_count > 1 {
                        let extra_gap =
                            free_space / (metrics.flow_count.saturating_sub(1) as u32);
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
            (
                total_content_main,
                start_offset,
                effective_gap,
                0,
                metrics.child_sizes,
            )
        }
    }

    fn compute_distribution<State, Msg>(
        &self,
        state: &State,
        content_size: Size,
        ctx: &LayoutCtx<'_>,
    ) -> (u32, i32, u32, u32)
    where
        Children: ChildList<State, Msg>,
    {
        let (total, start, gap, grow, _) =
            self.compute_distribution_with_sizes(state, content_size, ctx);
        (total, start, gap, grow)
    }
}

impl<State, Msg, Children, S: StyleRef> Widget<State, Msg> for Flex<Children, S>
where
    Children: ChildList<State, Msg>,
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
        let total_gaps = if metrics.flow_count > 1 {
            u32::from(self.layout.gap).saturating_mul((metrics.flow_count.saturating_sub(1)) as u32)
        } else {
            0
        };
        let main = metrics.base_main.saturating_add(total_gaps);
        let (raw_w, raw_h) = match self.direction {
            FlexDirection::Column => (metrics.max_cross, main),
            FlexDirection::Row => (main, metrics.max_cross),
        };
        let mut content_w = raw_w.saturating_add(style.padding.horizontal());
        let mut content_h = raw_h.saturating_add(style.padding.vertical());
        if let Some(axis) = self.layout.overflow.axis() {
            if matches!(axis, crate::style::Axis::Horizontal | crate::style::Axis::Both) {
                content_w = content_w.min(available.width);
            }
            if matches!(axis, crate::style::Axis::Vertical | crate::style::Axis::Both) {
                content_h = content_h.min(available.height);
            }
        }
        Size::new(
            style.width.resolve(available.width).unwrap_or(content_w),
            style.height.resolve(available.height).unwrap_or(content_h),
        )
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
        let prev_inherited = ctx.inherited;
        ctx.inherited = ctx.inherited.inherit(&style);

        let (total_main, start_offset, eff_gap, extra_per_grow, child_sizes) =
            if self.layout_cache.frame_id == ctx.frame_id
                && self.layout_cache.content_size == content_rect.size
            {
                (
                    self.layout_cache.total_main,
                    self.layout_cache.start_offset,
                    self.layout_cache.eff_gap,
                    self.layout_cache.extra_per_grow,
                    self.layout_cache.child_sizes,
                )
            } else {
                let layout_ctx = LayoutCtx {
                    theme: ctx.theme,
                    inherited: ctx.inherited,
                    fonts: ctx.fonts,
                };
                let (tm, so, eg, epg, sizes) =
                    self.compute_distribution_with_sizes(state, content_rect.size, &layout_ctx);
                self.layout_cache = FlexLayoutCache {
                    frame_id: ctx.frame_id,
                    content_size: content_rect.size,
                    total_main: tm,
                    start_offset: so,
                    eff_gap: eg,
                    extra_per_grow: epg,
                    child_sizes: sizes,
                };
                (tm, so, eg, epg, sizes)
            };

        let viewport_main = match self.direction {
            FlexDirection::Column => content_rect.size.height,
            FlexDirection::Row => content_rect.size.width,
        };
        self.scroll
            .update_bounds(total_main, viewport_main, self.layout.overflow);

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
            &child_sizes,
            &mut child_idx,
            ctx,
            &mut focused_span,
        )?;

        if let Some((item_start, item_len)) = focused_span {
            self.scroll
                .ensure_visible(item_start, item_len, viewport_main as i32);
        }

        if matches!(self.direction, FlexDirection::Column) {
            draw_vertical_scrollbar(
                ctx.renderer,
                content_rect,
                total_main,
                self.scroll.current_offset(),
                self.scroll.max_scroll(),
                ctx.theme.color(ColorToken::Border),
            )?;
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
        if style.visibility != Visibility::Visible {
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
        let (total_main, start_offset, eff_gap, extra_per_grow) =
            self.compute_distribution(state, content_rect.size, &layout_ctx);
        let viewport_main = match self.direction {
            FlexDirection::Column => content_rect.size.height,
            FlexDirection::Row => content_rect.size.width,
        };
        self.scroll
            .update_bounds(total_main, viewport_main, self.layout.overflow);

        // Children consume events first so dragging Slider/Canvas or scrolling an inner ListView does not scroll the outer page
        let mut cursor_main = start_offset;
        let mut res = self.children.handle_children_event(
            state,
            content_rect,
            self.direction,
            self.layout.cross_align,
            eff_gap,
            extra_per_grow,
            self.scroll.current_offset(),
            &mut cursor_main,
            event,
            ctx,
        );

        match event {
            UiEvent::Pointer(PointerEvent::DragEnd { .. } | PointerEvent::Cancel) => {
                self.scroll.end_drag();
            }
            UiEvent::Pointer(PointerEvent::Scroll(delta)) if !res.is_handled() => {
                if self.scroll.scroll_by(delta) {
                    ctx.changed = true;
                    res = EventResult::Consumed;
                }
            }
            UiEvent::Pointer(PointerEvent::DragStart { start, .. }) if !res.is_handled() => {
                if self.scroll.max_scroll() > 0 && content_rect.contains(start) {
                    self.scroll.begin_drag();
                    res = EventResult::Consumed;
                }
            }
            UiEvent::Pointer(PointerEvent::DragMove { delta, .. }) if !res.is_handled() => {
                let d = match self.direction {
                    FlexDirection::Column => delta.y,
                    FlexDirection::Row => delta.x,
                };
                if self.scroll.drag_by(d) {
                    ctx.changed = true;
                    res = EventResult::Consumed;
                }
            }
            _ => {}
        }

        ctx.inherited = prev_inherited;
        res
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        let a = self.scroll.tick(dt_ms);
        let b = self.children.tick_children(dt_ms);
        a || b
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

/// Non-generic vertical scrollbar helper shared by `Flex`, `ListView`, and `CustomListView` to avoid Flash monomorphization bloat.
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
    let thumb_h = ((u64::from(track_h) * u64::from(track_h)) / u64::from(total_h))
        .clamp(12, u64::from(track_h)) as u32;
    let max_thumb_y = track_h.saturating_sub(thumb_h);
    let thumb_y = ((u64::from(scroll_offset.max(0) as u32) * u64::from(max_thumb_y))
        / u64::from(max_scroll.max(1) as u32)) as i32;
    let bar_rect = Rect::new(
        content_rect.right().saturating_sub(bar_w as i32),
        content_rect.top().saturating_add(thumb_y),
        bar_w,
        thumb_h,
    );
    renderer.fill_rect(bar_rect, color)
}
