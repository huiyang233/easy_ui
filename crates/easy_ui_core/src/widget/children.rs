//! Zero-allocation static heterogeneous child list (supports chained `.child(...)` and tuple `.children((a, b, c))`)
//! with non-generic outlined layout math (minimal Flash footprint) and exact-capacity per-container size caching (minimal RAM).

use crate::geometry::{Length, Point, Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, FlexDirection, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer};
use crate::style::{Anchor, CrossAlign, Position, Style, Visibility};
use crate::widget::traits::{Widget, min_opt_ms};

/// Marker type for an empty child list.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmptyChildren;

/// Compile-time static heterogeneous linked-list node for child widgets.
#[derive(Clone, Debug)]
pub struct ChildPair<Head, Tail> {
    /// Preceding child chain.
    pub head: Head,
    /// Newly appended child widget.
    pub tail: Tail,
}

/// Maximum number of direct Flex children whose measured sizes are cached per frame.
pub(crate) const MAX_CACHED_CHILDREN: usize = 12;

/// Exact-sized `(width, height)` array storage matched to a `ChildList`'s child count.
pub trait SizeCacheStorage: Copy + core::fmt::Debug {
    /// Storage for one additional child (used by `ChildPair<Head, Tail>`).
    type Next: SizeCacheStorage;

    /// Creates an uncached (`(u16::MAX, u16::MAX)`) array.
    fn empty() -> Self;

    /// Views the cached sizes as a slice.
    fn as_slice(&self) -> &[(u16, u16)];

    /// Mutably views the cached sizes as a slice.
    fn as_mut_slice(&mut self) -> &mut [(u16, u16)];
}

impl SizeCacheStorage for () {
    type Next = [(u16, u16); 1];

    #[inline]
    fn empty() -> Self {}

    #[inline]
    fn as_slice(&self) -> &[(u16, u16)] {
        &[]
    }

    #[inline]
    fn as_mut_slice(&mut self) -> &mut [(u16, u16)] {
        &mut []
    }
}

macro_rules! impl_size_cache_array {
    ($n:literal => $next:literal) => {
        impl SizeCacheStorage for [(u16, u16); $n] {
            type Next = [(u16, u16); $next];

            #[inline]
            fn empty() -> Self {
                [(u16::MAX, u16::MAX); $n]
            }

            #[inline]
            fn as_slice(&self) -> &[(u16, u16)] {
                self
            }

            #[inline]
            fn as_mut_slice(&mut self) -> &mut [(u16, u16)] {
                self
            }
        }
    };
}

impl_size_cache_array!(1 => 2);
impl_size_cache_array!(2 => 3);
impl_size_cache_array!(3 => 4);
impl_size_cache_array!(4 => 5);
impl_size_cache_array!(5 => 6);
impl_size_cache_array!(6 => 7);
impl_size_cache_array!(7 => 8);
impl_size_cache_array!(8 => 9);
impl_size_cache_array!(9 => 10);
impl_size_cache_array!(10 => 11);
impl_size_cache_array!(11 => 12);
impl_size_cache_array!(12 => 12);

/// Zero-sized per-frame layout cache for empty containers (`EmptyChildren`: 0 bytes RAM).
#[derive(Clone, Copy, Debug, Default)]
pub struct EmptyLayoutCache;

/// Compact per-frame Flex layout cache storing exact-capacity child sizes (`16 + 4*N` bytes).
#[derive(Clone, Copy, Debug)]
pub struct CompactLayoutCache<S: SizeCacheStorage> {
    frame_id: u16,
    content_w: u16,
    content_h: u16,
    start_offset: i16,
    eff_gap: u16,
    extra_per_grow: u16,
    total_main: u32,
    child_sizes: S,
}

/// Cached Flex distribution tuple: `(total_main, start_offset, eff_gap, extra_per_grow, child_sizes)`.
pub type CachedFlexLayout<'a> = (u32, i32, u32, u32, &'a [(u16, u16)]);

/// Slot abstraction for a `Flex` container's layout cache (0 bytes for empty containers, exact `N` slots for N children).
pub trait FlexCacheSlot: Copy + core::fmt::Debug {
    /// Creates an empty/invalidated cache slot.
    fn empty() -> Self;

    /// Looks up cached Flex distribution values and child sizes if valid for `(frame_id, content_size)`.
    fn get(&self, frame_id: u16, content_size: Size) -> Option<CachedFlexLayout<'_>>;

    /// Stores computed Flex distribution values and child sizes for `(frame_id, content_size)`.
    #[allow(clippy::too_many_arguments)]
    fn store(
        &mut self,
        frame_id: u16,
        content_size: Size,
        total_main: u32,
        start_offset: i32,
        eff_gap: u32,
        extra_per_grow: u32,
        sizes: &[(u16, u16)],
    );

    /// Returns a slice view of the stored child sizes.
    fn sizes(&self) -> &[(u16, u16)];
}

impl FlexCacheSlot for EmptyLayoutCache {
    #[inline]
    fn empty() -> Self {
        Self
    }

    #[inline]
    fn get(&self, _frame_id: u16, _content_size: Size) -> Option<CachedFlexLayout<'_>> {
        Some((0, 0, 0, 0, &[]))
    }

    #[inline]
    fn store(
        &mut self,
        _frame_id: u16,
        _content_size: Size,
        _total_main: u32,
        _start_offset: i32,
        _eff_gap: u32,
        _extra_per_grow: u32,
        _sizes: &[(u16, u16)],
    ) {
    }

    #[inline]
    fn sizes(&self) -> &[(u16, u16)] {
        &[]
    }
}

impl<S: SizeCacheStorage> FlexCacheSlot for CompactLayoutCache<S> {
    #[inline]
    fn empty() -> Self {
        Self {
            frame_id: 0,
            content_w: 0,
            content_h: 0,
            start_offset: 0,
            eff_gap: 0,
            extra_per_grow: 0,
            total_main: 0,
            child_sizes: S::empty(),
        }
    }

    #[inline]
    fn get(&self, frame_id: u16, content_size: Size) -> Option<CachedFlexLayout<'_>> {
        if self.frame_id == frame_id
            && u32::from(self.content_w) == content_size.width
            && u32::from(self.content_h) == content_size.height
        {
            Some((
                self.total_main,
                i32::from(self.start_offset),
                u32::from(self.eff_gap),
                u32::from(self.extra_per_grow),
                self.child_sizes.as_slice(),
            ))
        } else {
            None
        }
    }

    #[inline]
    fn store(
        &mut self,
        frame_id: u16,
        content_size: Size,
        total_main: u32,
        start_offset: i32,
        eff_gap: u32,
        extra_per_grow: u32,
        sizes: &[(u16, u16)],
    ) {
        if content_size.width <= u32::from(u16::MAX)
            && content_size.height <= u32::from(u16::MAX)
            && start_offset >= i32::from(i16::MIN)
            && start_offset <= i32::from(i16::MAX)
            && eff_gap <= u32::from(u16::MAX)
            && extra_per_grow <= u32::from(u16::MAX)
        {
            self.frame_id = frame_id;
            self.content_w = content_size.width as u16;
            self.content_h = content_size.height as u16;
            self.start_offset = start_offset as i16;
            self.eff_gap = eff_gap as u16;
            self.extra_per_grow = extra_per_grow as u16;
            self.total_main = total_main;
            let dst = self.child_sizes.as_mut_slice();
            let n = dst.len().min(sizes.len());
            for i in 0..n {
                if let (Some(d), Some(&s)) = (dst.get_mut(i), sizes.get(i)) {
                    *d = s;
                }
            }
        } else {
            self.frame_id = 0;
        }
    }

    #[inline]
    fn sizes(&self) -> &[(u16, u16)] {
        self.child_sizes.as_slice()
    }
}

/// Associates a static child list type with its exact-sized per-frame layout cache.
pub trait ChildSizeCache {
    /// Exact-capacity child size array (`()` for `EmptyChildren`, `[(u16, u16); N]` for N children).
    type SizeArray: SizeCacheStorage;
    /// Exact-capacity layout cache slot (`EmptyLayoutCache` for `EmptyChildren`).
    type LayoutCache: FlexCacheSlot;
}

impl ChildSizeCache for EmptyChildren {
    type SizeArray = ();
    type LayoutCache = EmptyLayoutCache;
}

impl<Head: ChildSizeCache, Tail> ChildSizeCache for ChildPair<Head, Tail> {
    type SizeArray = <Head::SizeArray as SizeCacheStorage>::Next;
    type LayoutCache = CompactLayoutCache<Self::SizeArray>;
}

/// Aggregated Flex main-axis measurement results (also caches up to 12 direct child sizes on the stack during layout).
#[derive(Clone, Copy, Debug)]
pub struct FlowMetrics {
    /// Number of flow-layout children.
    pub flow_count: usize,
    /// Sum of base main-axis sizes of all flow children (excluding gaps).
    pub base_main: u32,
    /// Maximum cross-axis size across all flow children.
    pub max_cross: u32,
    /// Sum of `flex_grow` weights across all flow children.
    pub total_grow: u32,
    /// Total direct children visited (flow + absolute).
    pub(crate) child_count: usize,
    /// Cached measured `(width, height)` for each direct child (`(u16::MAX, u16::MAX)` = uncached).
    pub(crate) child_sizes: [(u16, u16); MAX_CACHED_CHILDREN],
}

impl Default for FlowMetrics {
    fn default() -> Self {
        Self {
            flow_count: 0,
            base_main: 0,
            max_cross: 0,
            total_grow: 0,
            child_count: 0,
            child_sizes: [(u16::MAX, u16::MAX); MAX_CACHED_CHILDREN],
        }
    }
}

/// Operations on static child widget lists (shared by `Flex`, `Stack`, and `Grid`).
pub trait ChildList<State, Msg>: ChildSizeCache {
    /// Number of direct children in this list.
    fn child_len(&self) -> usize;

    /// Aggregates layout metrics across flow children.
    fn measure_flow(
        &self,
        state: &State,
        available: Size,
        dir: FlexDirection,
        ctx: &LayoutCtx<'_>,
    ) -> FlowMetrics;

    /// Measures maximum bounding size across all layered children (used by `Stack`).
    fn measure_stack(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size;

    /// Measures maximum cell width/height across visible children (used by `Grid`).
    fn measure_grid_cells(
        &self,
        state: &State,
        cell_avail: Size,
        ctx: &LayoutCtx<'_>,
    ) -> (usize, u32, u32);

    /// Sums focusable slot counts across all children.
    fn focus_count(&self, state: &State) -> usize;

    /// Renders all children in Flex flow; records focused child `(start, len)` span for auto-scroll.
    #[allow(clippy::too_many_arguments)]
    fn render_children<R: Renderer>(
        &mut self,
        state: &State,
        content_rect: Rect,
        dir: FlexDirection,
        cross_align: CrossAlign,
        gap: u32,
        extra_per_grow: u32,
        scroll_offset: i32,
        cursor_main: &mut i32,
        child_sizes: &[(u16, u16)],
        child_idx: &mut usize,
        ctx: &mut RenderCtx<'_, '_, R>,
        focused_span: &mut Option<(i32, i32)>,
    ) -> Result<(), R::Error>;

    /// Renders all children layered over `content_rect` (used by `Stack`).
    fn render_children_stack<R: Renderer>(
        &mut self,
        state: &State,
        content_rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;

    /// Renders all children placed into fixed-column grid cells (used by `Grid`).
    #[allow(clippy::too_many_arguments)]
    fn render_children_grid<R: Renderer>(
        &mut self,
        state: &State,
        content_rect: Rect,
        cols: usize,
        cell_w: u32,
        cell_h: u32,
        col_gap: u32,
        row_gap: u32,
        cell_idx: &mut usize,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;

    /// Dispatches an input event to all Flex children (reusing cached child sizes when provided).
    #[allow(clippy::too_many_arguments)]
    fn handle_children_event(
        &mut self,
        state: &mut State,
        content_rect: Rect,
        dir: FlexDirection,
        cross_align: CrossAlign,
        gap: u32,
        extra_per_grow: u32,
        scroll_offset: i32,
        cursor_main: &mut i32,
        child_sizes: &[(u16, u16)],
        child_idx: &mut usize,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Dispatches an input event to stacked children (top-most layer receives pointer hits first).
    fn handle_children_stack_event(
        &mut self,
        state: &mut State,
        content_rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Dispatches an input event to grid children.
    #[allow(clippy::too_many_arguments)]
    fn handle_children_grid_event(
        &mut self,
        state: &mut State,
        content_rect: Rect,
        cols: usize,
        cell_w: u32,
        cell_h: u32,
        col_gap: u32,
        row_gap: u32,
        cell_idx: &mut usize,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Advances animations across all children.
    fn tick_children(&mut self, dt_ms: u32) -> bool;

    /// Advances animations across all children and records fine-grained dirty rects.
    fn tick_children_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool;

    /// Returns the earliest wakeup timer across all children (`None` if all idle).
    fn next_tick_children_ms(&self) -> Option<u32>;

    /// Second-pass top-layer overlay rendering forwarded to all children.
    fn render_children_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;

    /// Priority overlay event interception forwarded to all children.
    fn handle_children_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;
}

impl<State, Msg> ChildList<State, Msg> for EmptyChildren {
    fn child_len(&self) -> usize {
        0
    }

    fn measure_flow(
        &self,
        _state: &State,
        _available: Size,
        _dir: FlexDirection,
        _ctx: &LayoutCtx<'_>,
    ) -> FlowMetrics {
        FlowMetrics::default()
    }

    fn measure_stack(&self, _state: &State, _available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::ZERO
    }

    fn measure_grid_cells(
        &self,
        _state: &State,
        _cell_avail: Size,
        _ctx: &LayoutCtx<'_>,
    ) -> (usize, u32, u32) {
        (0, 0, 0)
    }

    fn focus_count(&self, _state: &State) -> usize {
        0
    }

    fn render_children<R: Renderer>(
        &mut self,
        _state: &State,
        _content_rect: Rect,
        _dir: FlexDirection,
        _cross_align: CrossAlign,
        _gap: u32,
        _extra_per_grow: u32,
        _scroll_offset: i32,
        _cursor_main: &mut i32,
        _child_sizes: &[(u16, u16)],
        _child_idx: &mut usize,
        _ctx: &mut RenderCtx<'_, '_, R>,
        _focused_span: &mut Option<(i32, i32)>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    fn render_children_stack<R: Renderer>(
        &mut self,
        _state: &State,
        _content_rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    fn render_children_grid<R: Renderer>(
        &mut self,
        _state: &State,
        _content_rect: Rect,
        _cols: usize,
        _cell_w: u32,
        _cell_h: u32,
        _col_gap: u32,
        _row_gap: u32,
        _cell_idx: &mut usize,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    fn handle_children_event(
        &mut self,
        _state: &mut State,
        _content_rect: Rect,
        _dir: FlexDirection,
        _cross_align: CrossAlign,
        _gap: u32,
        _extra_per_grow: u32,
        _scroll_offset: i32,
        _cursor_main: &mut i32,
        _child_sizes: &[(u16, u16)],
        _child_idx: &mut usize,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn handle_children_stack_event(
        &mut self,
        _state: &mut State,
        _content_rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn handle_children_grid_event(
        &mut self,
        _state: &mut State,
        _content_rect: Rect,
        _cols: usize,
        _cell_w: u32,
        _cell_h: u32,
        _col_gap: u32,
        _row_gap: u32,
        _cell_idx: &mut usize,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn tick_children(&mut self, _dt_ms: u32) -> bool {
        false
    }

    fn tick_children_dirty(&mut self, _dt_ms: u32, _dirty: &mut DirtyRegion<8>) -> bool {
        false
    }

    fn next_tick_children_ms(&self) -> Option<u32> {
        None
    }

    fn render_children_overlay<R: Renderer>(
        &mut self,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    fn handle_children_overlay_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }
}

// ============================================================================
// Non-generic outlined layout helpers (1 copy in Flash across the whole binary!)
// ============================================================================

#[inline]
fn lookup_cached_size(child_sizes: &[(u16, u16)], slot: usize) -> Option<Size> {
    child_sizes.get(slot).and_then(|&(w, h)| {
        if w != u16::MAX && h != u16::MAX {
            Some(Size::new(u32::from(w), u32::from(h)))
        } else {
            None
        }
    })
}

/// Non-generic outlined flow metrics accumulation (eliminates per-widget monomorphization bloat).
#[inline(never)]
fn accumulate_flow_metrics_inner(
    style: &Style,
    child_size: Size,
    available: Size,
    dir: FlexDirection,
    slot: usize,
    metrics: &mut FlowMetrics,
) {
    if let Some(cell) = metrics.child_sizes.get_mut(slot)
        && child_size.width < u32::from(u16::MAX)
        && child_size.height < u32::from(u16::MAX)
    {
        *cell = (child_size.width as u16, child_size.height as u16);
    }
    let use_zero_basis = style.flex_basis_zero && style.flex_grow > 0;
    let w = style
        .width
        .resolve(available.width)
        .unwrap_or(child_size.width);
    let h = style
        .height
        .resolve(available.height)
        .unwrap_or(child_size.height);
    metrics.flow_count = metrics.flow_count.saturating_add(1);
    metrics.total_grow = metrics.total_grow.saturating_add(u32::from(style.flex_grow));
    match dir {
        FlexDirection::Column => {
            let main = if use_zero_basis && matches!(style.height, Length::Auto) {
                0
            } else {
                h
            };
            metrics.base_main = metrics.base_main.saturating_add(main);
            metrics.max_cross = metrics.max_cross.max(w);
        }
        FlexDirection::Row => {
            let main = if use_zero_basis && matches!(style.width, Length::Auto) {
                0
            } else {
                w
            };
            metrics.base_main = metrics.base_main.saturating_add(main);
            metrics.max_cross = metrics.max_cross.max(h);
        }
    }
}

/// Non-generic outlined anchored rectangle placement (shared by `Flex` absolute children and `Stack`).
#[inline(never)]
pub(crate) fn compute_anchored_rect(
    style: &Style,
    measured: Size,
    content_rect: Rect,
    anchor: Anchor,
    x: i16,
    y: i16,
) -> Rect {
    let w = style
        .width
        .resolve(content_rect.size.width)
        .unwrap_or(measured.width);
    let h = style
        .height
        .resolve(content_rect.size.height)
        .unwrap_or(measured.height);
    let rem_w = content_rect.size.width.saturating_sub(w) as i32;
    let rem_h = content_rect.size.height.saturating_sub(h) as i32;
    let (ax, ay) = match anchor {
        Anchor::TopLeft => (0, 0),
        Anchor::TopCenter => (rem_w / 2, 0),
        Anchor::TopRight => (rem_w, 0),
        Anchor::CenterLeft => (0, rem_h / 2),
        Anchor::Center => (rem_w / 2, rem_h / 2),
        Anchor::CenterRight => (rem_w, rem_h / 2),
        Anchor::BottomLeft => (0, rem_h),
        Anchor::BottomCenter => (rem_w / 2, rem_h),
        Anchor::BottomRight => (rem_w, rem_h),
    };
    let origin = content_rect
        .origin
        .offset(ax.saturating_add(i32::from(x)), ay.saturating_add(i32::from(y)));
    Rect::from_origin_size(origin, Size::new(w, h))
}

/// Non-generic outlined child rect calculation (collapses 15–25 generic copies into 1 Flash function!).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn compute_child_rect_inner(
    style: &Style,
    measured: Size,
    content_rect: Rect,
    dir: FlexDirection,
    cross_align: CrossAlign,
    gap: u32,
    extra_per_grow: u32,
    scroll_offset: i32,
    cursor_main: &mut i32,
) -> (Rect, Option<(i32, i32)>) {
    match style.position {
        Position::Absolute { anchor, x, y } => {
            let rect = compute_anchored_rect(style, measured, content_rect, anchor, x, y);
            (rect, None)
        }
        Position::Flow => {
            let eff_cross = style.align_self.unwrap_or(cross_align);
            let grow_extra = u32::from(style.flex_grow).saturating_mul(extra_per_grow);
            let use_zero_basis = style.flex_basis_zero && style.flex_grow > 0;

            let (w, h, main_len) = match dir {
                FlexDirection::Column => {
                    let base_h = if use_zero_basis && matches!(style.height, Length::Auto) {
                        0
                    } else {
                        style
                            .height
                            .resolve(content_rect.size.height)
                            .unwrap_or(measured.height)
                    };
                    let final_h = if style.flex_grow > 0 {
                        base_h.saturating_add(grow_extra)
                    } else {
                        base_h
                    };
                    let final_w = match eff_cross {
                        CrossAlign::Stretch => style
                            .width
                            .resolve(content_rect.size.width)
                            .unwrap_or(content_rect.size.width),
                        _ => style
                            .width
                            .resolve(content_rect.size.width)
                            .unwrap_or(measured.width),
                    };
                    (final_w, final_h, final_h)
                }
                FlexDirection::Row => {
                    let base_w = if use_zero_basis && matches!(style.width, Length::Auto) {
                        0
                    } else {
                        style
                            .width
                            .resolve(content_rect.size.width)
                            .unwrap_or(measured.width)
                    };
                    let final_w = if style.flex_grow > 0 {
                        base_w.saturating_add(grow_extra)
                    } else {
                        base_w
                    };
                    let final_h = match eff_cross {
                        CrossAlign::Stretch => style
                            .height
                            .resolve(content_rect.size.height)
                            .unwrap_or(content_rect.size.height),
                        _ => style
                            .height
                            .resolve(content_rect.size.height)
                            .unwrap_or(measured.height),
                    };
                    (final_w, final_h, final_w)
                }
            };

            let item_start = *cursor_main;
            let origin = match dir {
                FlexDirection::Column => {
                    let cross_offset = match eff_cross {
                        CrossAlign::Start | CrossAlign::Stretch => 0,
                        CrossAlign::Center => {
                            (content_rect.size.width as i32).saturating_sub(w as i32) / 2
                        }
                        CrossAlign::End => content_rect.size.width.saturating_sub(w) as i32,
                    };
                    Point::new(
                        content_rect.left().saturating_add(cross_offset),
                        content_rect
                            .top()
                            .saturating_add(item_start)
                            .saturating_sub(scroll_offset),
                    )
                }
                FlexDirection::Row => {
                    let cross_offset = match eff_cross {
                        CrossAlign::Start | CrossAlign::Stretch => 0,
                        CrossAlign::Center => {
                            (content_rect.size.height as i32).saturating_sub(h as i32) / 2
                        }
                        CrossAlign::End => content_rect.size.height.saturating_sub(h) as i32,
                    };
                    Point::new(
                        content_rect
                            .left()
                            .saturating_add(item_start)
                            .saturating_sub(scroll_offset),
                        content_rect.top().saturating_add(cross_offset),
                    )
                }
            };

            *cursor_main = cursor_main
                .saturating_add(main_len as i32)
                .saturating_add(gap as i32);

            (
                Rect::from_origin_size(origin, Size::new(w, h)),
                Some((item_start, main_len as i32)),
            )
        }
    }
}

/// Non-generic outlined stack child rect calculation.
#[inline(never)]
fn compute_stack_child_rect_inner(style: &Style, measured: Size, content_rect: Rect) -> Rect {
    match style.position {
        Position::Absolute { anchor, x, y } => {
            compute_anchored_rect(style, measured, content_rect, anchor, x, y)
        }
        Position::Flow => {
            let w = style
                .width
                .resolve(content_rect.size.width)
                .unwrap_or(content_rect.size.width);
            let h = style
                .height
                .resolve(content_rect.size.height)
                .unwrap_or(content_rect.size.height);
            Rect::from_origin_size(content_rect.origin, Size::new(w, h))
        }
    }
}

/// Non-generic outlined grid cell rect calculation.
#[inline(never)]
fn compute_grid_cell_rect(
    content_rect: Rect,
    cols: usize,
    cell_w: u32,
    cell_h: u32,
    col_gap: u32,
    row_gap: u32,
    idx: usize,
) -> Rect {
    let c = cols.max(1);
    let col = (idx % c) as u32;
    let row = (idx / c) as u32;
    let x = content_rect
        .left()
        .saturating_add(col.saturating_mul(cell_w.saturating_add(col_gap)) as i32);
    let y = content_rect
        .top()
        .saturating_add(row.saturating_mul(cell_h.saturating_add(row_gap)) as i32);
    Rect::new(x, y, cell_w, cell_h)
}

// ============================================================================
// Ultra-thin generic wrappers delegating to the non-generic helpers above
// ============================================================================

#[inline]
fn visible_focus_count<State, Msg, W: Widget<State, Msg>>(widget: &W, state: &State) -> usize {
    if widget.widget_style().visibility != Visibility::Visible {
        0
    } else {
        widget.focus_count(state)
    }
}

#[inline]
fn accumulate_widget_metrics<State, Msg, W: Widget<State, Msg>>(
    widget: &W,
    state: &State,
    available: Size,
    dir: FlexDirection,
    ctx: &LayoutCtx<'_>,
    metrics: &mut FlowMetrics,
) {
    let slot = metrics.child_count;
    metrics.child_count = metrics.child_count.saturating_add(1);
    let style = widget.widget_style();
    if style.visibility == Visibility::Gone || !matches!(style.position, Position::Flow) {
        return;
    }
    let child_size = widget.measure(state, available, ctx);
    accumulate_flow_metrics_inner(style, child_size, available, dir, slot, metrics);
}

#[inline]
fn measure_one_stack_child<State, Msg, W: Widget<State, Msg>>(
    widget: &W,
    state: &State,
    available: Size,
    ctx: &LayoutCtx<'_>,
    acc: &mut Size,
) {
    let style = widget.widget_style();
    if style.visibility == Visibility::Gone {
        return;
    }
    let sz = widget.measure(state, available, ctx);
    let w = style.width.resolve(available.width).unwrap_or(sz.width);
    let h = style.height.resolve(available.height).unwrap_or(sz.height);
    acc.width = acc.width.max(w);
    acc.height = acc.height.max(h);
}

#[inline]
fn measure_one_grid_child<State, Msg, W: Widget<State, Msg>>(
    widget: &W,
    state: &State,
    cell_avail: Size,
    ctx: &LayoutCtx<'_>,
    count: &mut usize,
    max_w: &mut u32,
    max_h: &mut u32,
) {
    let style = widget.widget_style();
    if style.visibility == Visibility::Gone {
        return;
    }
    let sz = widget.measure(state, cell_avail, ctx);
    let w = style.width.resolve(cell_avail.width).unwrap_or(sz.width);
    let h = style.height.resolve(cell_avail.height).unwrap_or(sz.height);
    *count = count.saturating_add(1);
    *max_w = (*max_w).max(w);
    *max_h = (*max_h).max(h);
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn render_one_child<State, Msg, R: Renderer, W: Widget<State, Msg>>(
    widget: &mut W,
    state: &State,
    content_rect: Rect,
    dir: FlexDirection,
    cross_align: CrossAlign,
    gap: u32,
    extra_per_grow: u32,
    scroll_offset: i32,
    cursor_main: &mut i32,
    child_sizes: &[(u16, u16)],
    child_idx: &mut usize,
    ctx: &mut RenderCtx<'_, '_, R>,
    focused_span: &mut Option<(i32, i32)>,
) -> Result<(), R::Error> {
    let slot = *child_idx;
    *child_idx = child_idx.saturating_add(1);
    let style = *widget.widget_style();
    if style.visibility == Visibility::Gone {
        return Ok(());
    }
    let measured = match lookup_cached_size(child_sizes, slot) {
        Some(s) => s,
        None => {
            let layout_ctx = LayoutCtx {
                theme: ctx.theme,
                inherited: ctx.inherited,
                fonts: ctx.fonts,
            };
            widget.measure(state, content_rect.size, &layout_ctx)
        }
    };
    let (rect, span) = compute_child_rect_inner(
        &style,
        measured,
        content_rect,
        dir,
        cross_align,
        gap,
        extra_per_grow,
        scroll_offset,
        cursor_main,
    );
    if style.visibility == Visibility::Hidden {
        return Ok(());
    }

    // Off-band culling: skip rendering subtrees outside the active raster clip band,
    // while ALWAYS keeping `ctx.focus_cursor` synchronized on subsequent bands.
    if rect.intersect(ctx.renderer.raster_clip()).is_empty()
        && (ctx.is_subsequent_band || widget.focus_count(state) == 0)
    {
        if ctx.is_subsequent_band {
            ctx.focus_cursor = ctx.focus_cursor.saturating_add(widget.focus_count(state));
        }
        return Ok(());
    }

    let before_cursor = ctx.focus_cursor;
    widget.render(state, rect, ctx)?;
    let after_cursor = ctx.focus_cursor;

    if focused_span.is_none()
        && ctx.focus.current() >= before_cursor
        && ctx.focus.current() < after_cursor
    {
        *focused_span = span;
    }
    Ok(())
}

#[inline]
fn render_one_stack_child<State, Msg, R: Renderer, W: Widget<State, Msg>>(
    widget: &mut W,
    state: &State,
    content_rect: Rect,
    ctx: &mut RenderCtx<'_, '_, R>,
) -> Result<(), R::Error> {
    let style = *widget.widget_style();
    if style.visibility != Visibility::Visible {
        return Ok(());
    }
    let measured = if matches!(style.position, Position::Absolute { .. }) {
        let layout_ctx = LayoutCtx {
            theme: ctx.theme,
            inherited: ctx.inherited,
            fonts: ctx.fonts,
        };
        widget.measure(state, content_rect.size, &layout_ctx)
    } else {
        content_rect.size
    };
    let rect = compute_stack_child_rect_inner(&style, measured, content_rect);
    if rect.intersect(ctx.renderer.raster_clip()).is_empty()
        && (ctx.is_subsequent_band || widget.focus_count(state) == 0)
    {
        if ctx.is_subsequent_band {
            ctx.focus_cursor = ctx.focus_cursor.saturating_add(widget.focus_count(state));
        }
        return Ok(());
    }
    widget.render(state, rect, ctx)
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn render_one_grid_child<State, Msg, R: Renderer, W: Widget<State, Msg>>(
    widget: &mut W,
    state: &State,
    content_rect: Rect,
    cols: usize,
    cell_w: u32,
    cell_h: u32,
    col_gap: u32,
    row_gap: u32,
    cell_idx: &mut usize,
    ctx: &mut RenderCtx<'_, '_, R>,
) -> Result<(), R::Error> {
    let vis = widget.widget_style().visibility;
    if vis == Visibility::Gone {
        return Ok(());
    }
    let idx = *cell_idx;
    *cell_idx = cell_idx.saturating_add(1);
    if vis == Visibility::Hidden {
        return Ok(());
    }
    let rect = compute_grid_cell_rect(content_rect, cols, cell_w, cell_h, col_gap, row_gap, idx);
    if rect.intersect(ctx.renderer.raster_clip()).is_empty()
        && (ctx.is_subsequent_band || widget.focus_count(state) == 0)
    {
        if ctx.is_subsequent_band {
            ctx.focus_cursor = ctx.focus_cursor.saturating_add(widget.focus_count(state));
        }
        return Ok(());
    }
    widget.render(state, rect, ctx)
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn handle_one_child_event<State, Msg, W: Widget<State, Msg>>(
    widget: &mut W,
    state: &mut State,
    content_rect: Rect,
    dir: FlexDirection,
    cross_align: CrossAlign,
    gap: u32,
    extra_per_grow: u32,
    scroll_offset: i32,
    cursor_main: &mut i32,
    child_sizes: &[(u16, u16)],
    child_idx: &mut usize,
    event: UiEvent,
    ctx: &mut EventCtx<'_>,
) -> EventResult<Msg> {
    let slot = *child_idx;
    *child_idx = child_idx.saturating_add(1);
    let style = *widget.widget_style();
    if style.visibility == Visibility::Gone {
        return EventResult::Ignored;
    }
    let measured = match lookup_cached_size(child_sizes, slot) {
        Some(s) => s,
        None => {
            let layout_ctx = LayoutCtx {
                theme: ctx.theme,
                inherited: ctx.inherited,
                fonts: ctx.fonts,
            };
            widget.measure(state, content_rect.size, &layout_ctx)
        }
    };
    let (rect, _span) = compute_child_rect_inner(
        &style,
        measured,
        content_rect,
        dir,
        cross_align,
        gap,
        extra_per_grow,
        scroll_offset,
        cursor_main,
    );
    if style.visibility == Visibility::Hidden {
        return EventResult::Ignored;
    }
    widget.handle_event(state, rect, event, ctx)
}

#[inline]
fn handle_one_stack_child_event<State, Msg, W: Widget<State, Msg>>(
    widget: &mut W,
    state: &mut State,
    content_rect: Rect,
    event: UiEvent,
    ctx: &mut EventCtx<'_>,
) -> EventResult<Msg> {
    let style = *widget.widget_style();
    if style.visibility != Visibility::Visible {
        return EventResult::Ignored;
    }
    let measured = if matches!(style.position, Position::Absolute { .. }) {
        let layout_ctx = LayoutCtx {
            theme: ctx.theme,
            inherited: ctx.inherited,
            fonts: ctx.fonts,
        };
        widget.measure(state, content_rect.size, &layout_ctx)
    } else {
        content_rect.size
    };
    let rect = compute_stack_child_rect_inner(&style, measured, content_rect);
    widget.handle_event(state, rect, event, ctx)
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn handle_one_grid_child_event<State, Msg, W: Widget<State, Msg>>(
    widget: &mut W,
    state: &mut State,
    content_rect: Rect,
    cols: usize,
    cell_w: u32,
    cell_h: u32,
    col_gap: u32,
    row_gap: u32,
    cell_idx: &mut usize,
    event: UiEvent,
    ctx: &mut EventCtx<'_>,
) -> EventResult<Msg> {
    let vis = widget.widget_style().visibility;
    if vis == Visibility::Gone {
        return EventResult::Ignored;
    }
    let idx = *cell_idx;
    *cell_idx = cell_idx.saturating_add(1);
    if vis == Visibility::Hidden {
        return EventResult::Ignored;
    }
    let rect = compute_grid_cell_rect(content_rect, cols, cell_w, cell_h, col_gap, row_gap, idx);
    widget.handle_event(state, rect, event, ctx)
}

impl<State, Msg, Head, Tail> ChildList<State, Msg> for ChildPair<Head, Tail>
where
    Head: ChildList<State, Msg>,
    Tail: Widget<State, Msg>,
{
    fn child_len(&self) -> usize {
        self.head.child_len().saturating_add(1)
    }

    fn measure_flow(
        &self,
        state: &State,
        available: Size,
        dir: FlexDirection,
        ctx: &LayoutCtx<'_>,
    ) -> FlowMetrics {
        let mut metrics = self.head.measure_flow(state, available, dir, ctx);
        accumulate_widget_metrics(&self.tail, state, available, dir, ctx, &mut metrics);
        metrics
    }

    fn measure_stack(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let mut acc = self.head.measure_stack(state, available, ctx);
        measure_one_stack_child(&self.tail, state, available, ctx, &mut acc);
        acc
    }

    fn measure_grid_cells(
        &self,
        state: &State,
        cell_avail: Size,
        ctx: &LayoutCtx<'_>,
    ) -> (usize, u32, u32) {
        let (mut count, mut max_w, mut max_h) =
            self.head.measure_grid_cells(state, cell_avail, ctx);
        measure_one_grid_child(
            &self.tail,
            state,
            cell_avail,
            ctx,
            &mut count,
            &mut max_w,
            &mut max_h,
        );
        (count, max_w, max_h)
    }

    fn focus_count(&self, state: &State) -> usize {
        self.head
            .focus_count(state)
            .saturating_add(visible_focus_count(&self.tail, state))
    }

    fn render_children<R: Renderer>(
        &mut self,
        state: &State,
        content_rect: Rect,
        dir: FlexDirection,
        cross_align: CrossAlign,
        gap: u32,
        extra_per_grow: u32,
        scroll_offset: i32,
        cursor_main: &mut i32,
        child_sizes: &[(u16, u16)],
        child_idx: &mut usize,
        ctx: &mut RenderCtx<'_, '_, R>,
        focused_span: &mut Option<(i32, i32)>,
    ) -> Result<(), R::Error> {
        self.head.render_children(
            state,
            content_rect,
            dir,
            cross_align,
            gap,
            extra_per_grow,
            scroll_offset,
            cursor_main,
            child_sizes,
            child_idx,
            ctx,
            focused_span,
        )?;
        render_one_child(
            &mut self.tail,
            state,
            content_rect,
            dir,
            cross_align,
            gap,
            extra_per_grow,
            scroll_offset,
            cursor_main,
            child_sizes,
            child_idx,
            ctx,
            focused_span,
        )
    }

    fn render_children_stack<R: Renderer>(
        &mut self,
        state: &State,
        content_rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.head.render_children_stack(state, content_rect, ctx)?;
        render_one_stack_child(&mut self.tail, state, content_rect, ctx)
    }

    fn render_children_grid<R: Renderer>(
        &mut self,
        state: &State,
        content_rect: Rect,
        cols: usize,
        cell_w: u32,
        cell_h: u32,
        col_gap: u32,
        row_gap: u32,
        cell_idx: &mut usize,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.head.render_children_grid(
            state,
            content_rect,
            cols,
            cell_w,
            cell_h,
            col_gap,
            row_gap,
            cell_idx,
            ctx,
        )?;
        render_one_grid_child(
            &mut self.tail,
            state,
            content_rect,
            cols,
            cell_w,
            cell_h,
            col_gap,
            row_gap,
            cell_idx,
            ctx,
        )
    }

    fn handle_children_event(
        &mut self,
        state: &mut State,
        content_rect: Rect,
        dir: FlexDirection,
        cross_align: CrossAlign,
        gap: u32,
        extra_per_grow: u32,
        scroll_offset: i32,
        cursor_main: &mut i32,
        child_sizes: &[(u16, u16)],
        child_idx: &mut usize,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let head_res = self.head.handle_children_event(
            state,
            content_rect,
            dir,
            cross_align,
            gap,
            extra_per_grow,
            scroll_offset,
            cursor_main,
            child_sizes,
            child_idx,
            event,
            ctx,
        );
        if head_res.is_handled() {
            return head_res;
        }
        handle_one_child_event(
            &mut self.tail,
            state,
            content_rect,
            dir,
            cross_align,
            gap,
            extra_per_grow,
            scroll_offset,
            cursor_main,
            child_sizes,
            child_idx,
            event,
            ctx,
        )
    }

    fn handle_children_stack_event(
        &mut self,
        state: &mut State,
        content_rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if matches!(event, UiEvent::Pointer(_)) {
            let base = ctx.focus_cursor;
            let head_fc = self.head.focus_count(state);
            let tail_fc = visible_focus_count(&self.tail, state);
            ctx.focus_cursor = base.saturating_add(head_fc);
            let tail_res =
                handle_one_stack_child_event(&mut self.tail, state, content_rect, event, ctx);
            if tail_res.is_handled() {
                return tail_res;
            }
            ctx.focus_cursor = base;
            let head_res = self
                .head
                .handle_children_stack_event(state, content_rect, event, ctx);
            if head_res.is_handled() {
                return head_res;
            }
            ctx.focus_cursor = base.saturating_add(head_fc).saturating_add(tail_fc);
            return EventResult::Ignored;
        }
        let head_res = self
            .head
            .handle_children_stack_event(state, content_rect, event, ctx);
        if head_res.is_handled() {
            return head_res;
        }
        handle_one_stack_child_event(&mut self.tail, state, content_rect, event, ctx)
    }

    fn handle_children_grid_event(
        &mut self,
        state: &mut State,
        content_rect: Rect,
        cols: usize,
        cell_w: u32,
        cell_h: u32,
        col_gap: u32,
        row_gap: u32,
        cell_idx: &mut usize,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let head_res = self.head.handle_children_grid_event(
            state,
            content_rect,
            cols,
            cell_w,
            cell_h,
            col_gap,
            row_gap,
            cell_idx,
            event,
            ctx,
        );
        if head_res.is_handled() {
            return head_res;
        }
        handle_one_grid_child_event(
            &mut self.tail,
            state,
            content_rect,
            cols,
            cell_w,
            cell_h,
            col_gap,
            row_gap,
            cell_idx,
            event,
            ctx,
        )
    }

    fn tick_children(&mut self, dt_ms: u32) -> bool {
        let a = self.head.tick_children(dt_ms);
        let b = self.tail.tick(dt_ms);
        a || b
    }

    fn tick_children_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let a = self.head.tick_children_dirty(dt_ms, dirty);
        let b = self.tail.tick_dirty(dt_ms, dirty);
        a || b
    }

    fn next_tick_children_ms(&self) -> Option<u32> {
        min_opt_ms(
            self.head.next_tick_children_ms(),
            self.tail.next_tick_in_ms(),
        )
    }

    fn render_children_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.head.render_children_overlay(state, rect, ctx)?;
        self.tail.render_overlay(state, rect, ctx)
    }

    fn handle_children_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let res = self.tail.handle_overlay_event(state, rect, event, ctx);
        if res.is_handled() {
            return res;
        }
        self.head
            .handle_children_overlay_event(state, rect, event, ctx)
    }
}

/// Implements `ChildSizeCache` and `ChildList` for tuples of 1..=12 heterogeneous widgets via `.children((a, b, c, ...))`.
macro_rules! dispatch_stack_pointer_rev {
    ($self:ident, $state:ident, $rect:ident, $event:ident, $ctx:ident, $end_cursor:ident; $idx:tt) => {{
        let fc = visible_focus_count(&$self.$idx, $state);
        $end_cursor = $end_cursor.saturating_sub(fc);
        $ctx.focus_cursor = $end_cursor;
        let res = handle_one_stack_child_event(&mut $self.$idx, $state, $rect, $event, $ctx);
        if res.is_handled() {
            return res;
        }
    }};
    ($self:ident, $state:ident, $rect:ident, $event:ident, $ctx:ident, $end_cursor:ident; $head:tt, $($rest:tt),+) => {{
        dispatch_stack_pointer_rev!($self, $state, $rect, $event, $ctx, $end_cursor; $($rest),+);
        dispatch_stack_pointer_rev!($self, $state, $rect, $event, $ctx, $end_cursor; $head);
    }};
}

macro_rules! impl_child_list_tuple {
    ($count:literal; $(($idx:tt, $T:ident)),+ $(,)?) => {
        impl<$($T),+> ChildSizeCache for ($($T,)+) {
            type SizeArray = [(u16, u16); $count];
            type LayoutCache = CompactLayoutCache<[(u16, u16); $count]>;
        }

        impl<State, Msg, $($T: Widget<State, Msg>),+> ChildList<State, Msg> for ($($T,)+) {
            fn child_len(&self) -> usize {
                $count
            }

            fn measure_flow(
                &self,
                state: &State,
                available: Size,
                dir: FlexDirection,
                ctx: &LayoutCtx<'_>,
            ) -> FlowMetrics {
                let mut metrics = FlowMetrics::default();
                $(
                    accumulate_widget_metrics(&self.$idx, state, available, dir, ctx, &mut metrics);
                )+
                metrics
            }

            fn measure_stack(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
                let mut acc = Size::ZERO;
                $(
                    measure_one_stack_child(&self.$idx, state, available, ctx, &mut acc);
                )+
                acc
            }

            fn measure_grid_cells(
                &self,
                state: &State,
                cell_avail: Size,
                ctx: &LayoutCtx<'_>,
            ) -> (usize, u32, u32) {
                let (mut count, mut max_w, mut max_h) = (0usize, 0u32, 0u32);
                $(
                    measure_one_grid_child(
                        &self.$idx,
                        state,
                        cell_avail,
                        ctx,
                        &mut count,
                        &mut max_w,
                        &mut max_h,
                    );
                )+
                (count, max_w, max_h)
            }

            fn focus_count(&self, state: &State) -> usize {
                let mut total = 0usize;
                $(
                    total = total.saturating_add(visible_focus_count(&self.$idx, state));
                )+
                total
            }

            fn render_children<R: Renderer>(
                &mut self,
                state: &State,
                content_rect: Rect,
                dir: FlexDirection,
                cross_align: CrossAlign,
                gap: u32,
                extra_per_grow: u32,
                scroll_offset: i32,
                cursor_main: &mut i32,
                child_sizes: &[(u16, u16)],
                child_idx: &mut usize,
                ctx: &mut RenderCtx<'_, '_, R>,
                focused_span: &mut Option<(i32, i32)>,
            ) -> Result<(), R::Error> {
                $(
                    render_one_child(
                        &mut self.$idx,
                        state,
                        content_rect,
                        dir,
                        cross_align,
                        gap,
                        extra_per_grow,
                        scroll_offset,
                        cursor_main,
                        child_sizes,
                        child_idx,
                        ctx,
                        focused_span,
                    )?;
                )+
                Ok(())
            }

            fn render_children_stack<R: Renderer>(
                &mut self,
                state: &State,
                content_rect: Rect,
                ctx: &mut RenderCtx<'_, '_, R>,
            ) -> Result<(), R::Error> {
                $(
                    render_one_stack_child(&mut self.$idx, state, content_rect, ctx)?;
                )+
                Ok(())
            }

            fn render_children_grid<R: Renderer>(
                &mut self,
                state: &State,
                content_rect: Rect,
                cols: usize,
                cell_w: u32,
                cell_h: u32,
                col_gap: u32,
                row_gap: u32,
                cell_idx: &mut usize,
                ctx: &mut RenderCtx<'_, '_, R>,
            ) -> Result<(), R::Error> {
                $(
                    render_one_grid_child(
                        &mut self.$idx,
                        state,
                        content_rect,
                        cols,
                        cell_w,
                        cell_h,
                        col_gap,
                        row_gap,
                        cell_idx,
                        ctx,
                    )?;
                )+
                Ok(())
            }

            fn handle_children_event(
                &mut self,
                state: &mut State,
                content_rect: Rect,
                dir: FlexDirection,
                cross_align: CrossAlign,
                gap: u32,
                extra_per_grow: u32,
                scroll_offset: i32,
                cursor_main: &mut i32,
                child_sizes: &[(u16, u16)],
                child_idx: &mut usize,
                event: UiEvent,
                ctx: &mut EventCtx<'_>,
            ) -> EventResult<Msg> {
                $(
                    let res = handle_one_child_event(
                        &mut self.$idx,
                        state,
                        content_rect,
                        dir,
                        cross_align,
                        gap,
                        extra_per_grow,
                        scroll_offset,
                        cursor_main,
                        child_sizes,
                        child_idx,
                        event,
                        ctx,
                    );
                    if res.is_handled() {
                        return res;
                    }
                )+
                EventResult::Ignored
            }

            fn handle_children_stack_event(
                &mut self,
                state: &mut State,
                content_rect: Rect,
                event: UiEvent,
                ctx: &mut EventCtx<'_>,
            ) -> EventResult<Msg> {
                if matches!(event, UiEvent::Pointer(_)) {
                    let base = ctx.focus_cursor;
                    let total = self.focus_count(state);
                    let mut end_cursor = base.saturating_add(total);
                    dispatch_stack_pointer_rev!(self, state, content_rect, event, ctx, end_cursor; $($idx),+);
                    ctx.focus_cursor = base.saturating_add(total);
                    return EventResult::Ignored;
                }
                $(
                    let res = handle_one_stack_child_event(
                        &mut self.$idx,
                        state,
                        content_rect,
                        event,
                        ctx,
                    );
                    if res.is_handled() {
                        return res;
                    }
                )+
                EventResult::Ignored
            }

            fn handle_children_grid_event(
                &mut self,
                state: &mut State,
                content_rect: Rect,
                cols: usize,
                cell_w: u32,
                cell_h: u32,
                col_gap: u32,
                row_gap: u32,
                cell_idx: &mut usize,
                event: UiEvent,
                ctx: &mut EventCtx<'_>,
            ) -> EventResult<Msg> {
                $(
                    let res = handle_one_grid_child_event(
                        &mut self.$idx,
                        state,
                        content_rect,
                        cols,
                        cell_w,
                        cell_h,
                        col_gap,
                        row_gap,
                        cell_idx,
                        event,
                        ctx,
                    );
                    if res.is_handled() {
                        return res;
                    }
                )+
                EventResult::Ignored
            }

            fn tick_children(&mut self, dt_ms: u32) -> bool {
                let mut moved = false;
                $(
                    if self.$idx.tick(dt_ms) {
                        moved = true;
                    }
                )+
                moved
            }

            fn tick_children_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
                let mut moved = false;
                $(
                    if self.$idx.tick_dirty(dt_ms, dirty) {
                        moved = true;
                    }
                )+
                moved
            }

            fn next_tick_children_ms(&self) -> Option<u32> {
                let mut next = None;
                $(
                    next = min_opt_ms(next, self.$idx.next_tick_in_ms());
                )+
                next
            }

            fn render_children_overlay<R: Renderer>(
                &mut self,
                state: &State,
                rect: Rect,
                ctx: &mut RenderCtx<'_, '_, R>,
            ) -> Result<(), R::Error> {
                $(
                    self.$idx.render_overlay(state, rect, ctx)?;
                )+
                Ok(())
            }

            fn handle_children_overlay_event(
                &mut self,
                state: &mut State,
                rect: Rect,
                event: UiEvent,
                ctx: &mut EventCtx<'_>,
            ) -> EventResult<Msg> {
                $(
                    let res = self.$idx.handle_overlay_event(state, rect, event, ctx);
                    if res.is_handled() {
                        return res;
                    }
                )+
                EventResult::Ignored
            }
        }
    };
}

impl_child_list_tuple!(1; (0, W0));
impl_child_list_tuple!(2; (0, W0), (1, W1));
impl_child_list_tuple!(3; (0, W0), (1, W1), (2, W2));
impl_child_list_tuple!(4; (0, W0), (1, W1), (2, W2), (3, W3));
impl_child_list_tuple!(5; (0, W0), (1, W1), (2, W2), (3, W3), (4, W4));
impl_child_list_tuple!(6; (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5));
impl_child_list_tuple!(7; (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6));
impl_child_list_tuple!(8; (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7));
impl_child_list_tuple!(9; (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8));
impl_child_list_tuple!(10; (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9));
impl_child_list_tuple!(11; (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9), (10, W10));
impl_child_list_tuple!(12; (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9), (10, W10), (11, W11));
