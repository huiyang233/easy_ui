//! Zero-allocation static heterogeneous child list (supports chained `.child(...)` and tuple `.children((a, b, c))`).

use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, FlexDirection, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::{Anchor, CrossAlign, Position, Visibility};
use crate::widget::traits::Widget;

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

/// Aggregated Flex main-axis measurement results (also caches up to 12 direct child sizes).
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

/// Operations on static child widget lists.
pub trait ChildList<State, Msg> {
    /// Aggregates layout metrics across flow children.
    fn measure_flow(
        &self,
        state: &State,
        available: Size,
        dir: FlexDirection,
        ctx: &LayoutCtx<'_>,
    ) -> FlowMetrics;

    /// Sums focusable slot counts across all children.
    fn focus_count(&self, state: &State) -> usize;

    /// Renders all children; if a flow child contains focus, records its `(start, len)` span in content coordinates for auto-scroll.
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

    /// Dispatches an input event to all children.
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
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Advances animations across all children.
    fn tick_children(&mut self, dt_ms: u32) -> bool;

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
    fn measure_flow(
        &self,
        _state: &State,
        _available: Size,
        _dir: FlexDirection,
        _ctx: &LayoutCtx<'_>,
    ) -> FlowMetrics {
        FlowMetrics::default()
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
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn tick_children(&mut self, _dt_ms: u32) -> bool {
        false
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

fn visible_focus_count<State, Msg, W: Widget<State, Msg>>(widget: &W, state: &State) -> usize {
    if widget.widget_style().visibility != Visibility::Visible {
        0
    } else {
        widget.focus_count(state)
    }
}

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
    if style.visibility == Visibility::Gone {
        return;
    }
    if matches!(style.position, Position::Flow) {
        let child_size = widget.measure(state, available, ctx);
        if let Some(cell) = metrics.child_sizes.get_mut(slot)
            && child_size.width < u32::from(u16::MAX)
            && child_size.height < u32::from(u16::MAX)
        {
            *cell = (child_size.width as u16, child_size.height as u16);
        }
        let w = style.width.resolve(available.width).unwrap_or(child_size.width);
        let h = style.height.resolve(available.height).unwrap_or(child_size.height);
        metrics.flow_count = metrics.flow_count.saturating_add(1);
        metrics.total_grow = metrics.total_grow.saturating_add(u32::from(style.flex_grow));
        match dir {
            FlexDirection::Column => {
                metrics.base_main = metrics.base_main.saturating_add(h);
                metrics.max_cross = metrics.max_cross.max(w);
            }
            FlexDirection::Row => {
                metrics.base_main = metrics.base_main.saturating_add(w);
                metrics.max_cross = metrics.max_cross.max(h);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_child_rect<State, Msg, W: Widget<State, Msg>>(
    widget: &W,
    state: &State,
    content_rect: Rect,
    dir: FlexDirection,
    cross_align: CrossAlign,
    gap: u32,
    extra_per_grow: u32,
    scroll_offset: i32,
    cursor_main: &mut i32,
    cached_measured: Option<Size>,
    layout_ctx: &LayoutCtx<'_>,
) -> (Rect, Option<(i32, i32)>) {
    let style = widget.widget_style();
    match style.position {
        Position::Absolute { anchor, x, y } => {
            let measured = cached_measured
                .unwrap_or_else(|| widget.measure(state, content_rect.size, layout_ctx));
            let w = style.width.resolve(content_rect.size.width).unwrap_or(measured.width);
            let h = style.height.resolve(content_rect.size.height).unwrap_or(measured.height);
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
            let rect = Rect::from_origin_size(origin, Size::new(w, h));
            (rect, None)
        }
        Position::Flow => {
            let eff_cross = style.align_self.unwrap_or(cross_align);
            let measured = cached_measured
                .unwrap_or_else(|| widget.measure(state, content_rect.size, layout_ctx));
            let grow_extra = u32::from(style.flex_grow).saturating_mul(extra_per_grow);

            let (w, h, main_len) = match dir {
                FlexDirection::Column => {
                    let base_h = style.height.resolve(content_rect.size.height).unwrap_or(measured.height);
                    let final_h = if style.flex_grow > 0 {
                        base_h.saturating_add(grow_extra)
                    } else {
                        base_h
                    };
                    let final_w = match eff_cross {
                        CrossAlign::Stretch => {
                            style.width.resolve(content_rect.size.width).unwrap_or(content_rect.size.width)
                        }
                        _ => style.width.resolve(content_rect.size.width).unwrap_or(measured.width),
                    };
                    (final_w, final_h, final_h)
                }
                FlexDirection::Row => {
                    let base_w = style.width.resolve(content_rect.size.width).unwrap_or(measured.width);
                    let final_w = if style.flex_grow > 0 {
                        base_w.saturating_add(grow_extra)
                    } else {
                        base_w
                    };
                    let final_h = match eff_cross {
                        CrossAlign::Stretch => {
                            style.height.resolve(content_rect.size.height).unwrap_or(content_rect.size.height)
                        }
                        _ => style.height.resolve(content_rect.size.height).unwrap_or(measured.height),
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
                            (content_rect.size.width.saturating_sub(w) / 2) as i32
                        }
                        CrossAlign::End => content_rect.size.width.saturating_sub(w) as i32,
                    };
                    Point::new(
                        content_rect.left().saturating_add(cross_offset),
                        content_rect.top().saturating_add(item_start).saturating_sub(scroll_offset),
                    )
                }
                FlexDirection::Row => {
                    let cross_offset = match eff_cross {
                        CrossAlign::Start | CrossAlign::Stretch => 0,
                        CrossAlign::Center => {
                            (content_rect.size.height.saturating_sub(h) / 2) as i32
                        }
                        CrossAlign::End => content_rect.size.height.saturating_sub(h) as i32,
                    };
                    Point::new(
                        content_rect.left().saturating_add(item_start).saturating_sub(scroll_offset),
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

#[allow(clippy::too_many_arguments)]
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
    let vis = widget.widget_style().visibility;
    if vis == Visibility::Gone {
        return Ok(());
    }
    let cached_measured = child_sizes.get(slot).and_then(|&(w, h)| {
        if w != u16::MAX && h != u16::MAX {
            Some(Size::new(u32::from(w), u32::from(h)))
        } else {
            None
        }
    });
    let layout_ctx = LayoutCtx {
        theme: ctx.theme,
        inherited: ctx.inherited,
        fonts: ctx.fonts,
    };
    let (rect, span) = compute_child_rect(
        widget,
        state,
        content_rect,
        dir,
        cross_align,
        gap,
        extra_per_grow,
        scroll_offset,
        cursor_main,
        cached_measured,
        &layout_ctx,
    );
    if vis == Visibility::Hidden {
        return Ok(());
    }

    // Off-band culling: skip rendering subtrees outside the active raster clip band,
    // while ALWAYS keeping `ctx.focus_cursor` synchronized on subsequent bands so widgets
    // in lower bands receive their exact global focus slot index.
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

#[allow(clippy::too_many_arguments)]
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
    event: UiEvent,
    ctx: &mut EventCtx<'_>,
) -> EventResult<Msg> {
    let vis = widget.widget_style().visibility;
    if vis == Visibility::Gone {
        return EventResult::Ignored;
    }
    let layout_ctx = LayoutCtx {
        theme: ctx.theme,
        inherited: ctx.inherited,
        fonts: ctx.fonts,
    };
    let (rect, _span) = compute_child_rect(
        widget,
        state,
        content_rect,
        dir,
        cross_align,
        gap,
        extra_per_grow,
        scroll_offset,
        cursor_main,
        None,
        &layout_ctx,
    );
    if vis == Visibility::Hidden {
        return EventResult::Ignored;
    }
    widget.handle_event(state, rect, event, ctx)
}

impl<State, Msg, Head, Tail> ChildList<State, Msg> for ChildPair<Head, Tail>
where
    Head: ChildList<State, Msg>,
    Tail: Widget<State, Msg>,
{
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
            event,
            ctx,
        )
    }

    fn tick_children(&mut self, dt_ms: u32) -> bool {
        let a = self.head.tick_children(dt_ms);
        let b = self.tail.tick(dt_ms);
        a || b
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

/// Implements `ChildList` for tuples of 1..=12 heterogeneous widgets via `.children((a, b, c, ...))`.
macro_rules! impl_child_list_tuple {
    ($(($idx:tt, $T:ident)),+ $(,)?) => {
        impl<State, Msg, $($T: Widget<State, Msg>),+> ChildList<State, Msg> for ($($T,)+) {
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

impl_child_list_tuple!((0, W0));
impl_child_list_tuple!((0, W0), (1, W1));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3), (4, W4));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9), (10, W10));
impl_child_list_tuple!((0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9), (10, W10), (11, W11));
