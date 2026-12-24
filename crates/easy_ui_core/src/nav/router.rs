//! Strongly typed chained multi-page `Router` (zero heap allocation, renders and handles events only for the active page, with stack-aware focus memory).

use core::marker::PhantomData;

use crate::geometry::{Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::nav::transition::{PageTransition, TransitionState};
use crate::render::{DirtyRegion, Renderer};
use crate::style::{Style, StyleRef, Styled};
use crate::widget::traits::{Widget, min_opt_ms};

/// Empty page list marker.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmptyPages;

/// Compile-time static heterogeneous page linked-list node.
#[derive(Clone, Debug)]
pub struct PagePair<Head, R, Tail> {
    /// Preceding page chain.
    pub head: Head,
    /// Route key for this page.
    pub route: R,
    /// Widget tree for this page.
    pub page: Tail,
}

/// Operations on a static list of pages.
pub trait PageList<State, Msg, R: Copy + PartialEq> {
    /// Measures the desired size of the active page.
    fn measure_active(&self, route: R, state: &State, available: Size, ctx: &LayoutCtx<'_>)
    -> Size;

    /// Returns the number of focusable widgets on the active page.
    fn focus_count_active(&self, route: R, state: &State) -> usize;

    /// Renders the active page.
    fn render_active<Ren: Renderer>(
        &mut self,
        route: R,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error>;

    /// Renders the top-level overlay of the active page.
    fn render_overlay_active<Ren: Renderer>(
        &mut self,
        route: R,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error>;

    /// Dispatches top-level overlay events to the active page.
    fn handle_overlay_active(
        &mut self,
        route: R,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Dispatches regular events to the active page.
    fn handle_event_active(
        &mut self,
        route: R,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Advances internal animations across all pages.
    fn tick_all(&mut self, dt_ms: u32) -> bool;

    /// Advances internal animations across all pages with fine-grained dirty reporting.
    fn tick_all_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool;

    /// Returns earliest wakeup timer across all pages.
    fn next_tick_all_ms(&self) -> Option<u32>;
}

impl<State, Msg, R: Copy + PartialEq> PageList<State, Msg, R> for EmptyPages {
    fn measure_active(
        &self,
        _route: R,
        _state: &State,
        _available: Size,
        _ctx: &LayoutCtx<'_>,
    ) -> Size {
        Size::ZERO
    }

    fn focus_count_active(&self, _route: R, _state: &State) -> usize {
        0
    }

    fn render_active<Ren: Renderer>(
        &mut self,
        _route: R,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error> {
        Ok(())
    }

    fn render_overlay_active<Ren: Renderer>(
        &mut self,
        _route: R,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error> {
        Ok(())
    }

    fn handle_overlay_active(
        &mut self,
        _route: R,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn handle_event_active(
        &mut self,
        _route: R,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn tick_all(&mut self, _dt_ms: u32) -> bool {
        false
    }

    fn tick_all_dirty(&mut self, _dt_ms: u32, _dirty: &mut DirtyRegion<8>) -> bool {
        false
    }

    fn next_tick_all_ms(&self) -> Option<u32> {
        None
    }
}

impl<State, Msg, R, Head, Tail> PageList<State, Msg, R> for PagePair<Head, R, Tail>
where
    R: Copy + PartialEq,
    Head: PageList<State, Msg, R>,
    Tail: Widget<State, Msg>,
{
    fn measure_active(
        &self,
        route: R,
        state: &State,
        available: Size,
        ctx: &LayoutCtx<'_>,
    ) -> Size {
        if self.route == route {
            self.page.measure(state, available, ctx)
        } else {
            self.head.measure_active(route, state, available, ctx)
        }
    }

    fn focus_count_active(&self, route: R, state: &State) -> usize {
        if self.route == route {
            self.page.focus_count(state)
        } else {
            self.head.focus_count_active(route, state)
        }
    }

    fn render_active<Ren: Renderer>(
        &mut self,
        route: R,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error> {
        if self.route == route {
            self.page.render(state, rect, ctx)
        } else {
            self.head.render_active(route, state, rect, ctx)
        }
    }

    fn render_overlay_active<Ren: Renderer>(
        &mut self,
        route: R,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error> {
        if self.route == route {
            self.page.render_overlay(state, rect, ctx)
        } else {
            self.head.render_overlay_active(route, state, rect, ctx)
        }
    }

    fn handle_overlay_active(
        &mut self,
        route: R,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if self.route == route {
            self.page.handle_overlay_event(state, rect, event, ctx)
        } else {
            self.head
                .handle_overlay_active(route, state, rect, event, ctx)
        }
    }

    fn handle_event_active(
        &mut self,
        route: R,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if self.route == route {
            self.page.handle_event(state, rect, event, ctx)
        } else {
            self.head
                .handle_event_active(route, state, rect, event, ctx)
        }
    }

    fn tick_all(&mut self, dt_ms: u32) -> bool {
        let a = self.head.tick_all(dt_ms);
        let b = self.page.tick(dt_ms);
        a || b
    }

    fn tick_all_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let a = self.head.tick_all_dirty(dt_ms, dirty);
        let b = self.page.tick_dirty(dt_ms, dirty);
        a || b
    }

    fn next_tick_all_ms(&self) -> Option<u32> {
        min_opt_ms(self.head.next_tick_all_ms(), self.page.next_tick_in_ms())
    }
}

/// Strongly typed multi-page router container (`push` resets focus to 0; `pop` restores the previous page's focus; supports `.static_style(&'static Style)`).
pub struct Router<
    State,
    R: Copy + PartialEq,
    Pages = EmptyPages,
    const DEPTH: usize = 8,
    S: StyleRef = Style,
> {
    route_fn: fn(&State) -> (R, usize),
    last_route: Option<R>,
    last_depth: usize,
    last_focus_count: u16,
    focus_by_depth: [u16; DEPTH],
    transition: TransitionState,
    pages: Pages,
    style: S,
    _marker: PhantomData<fn(&State) -> R>,
}

impl<State, R: Copy + PartialEq> Router<State, R, EmptyPages, 8, Style> {
    /// Creates a multi-page router (pass `|s| s.nav.snapshot()`).
    #[must_use]
    pub const fn with_depth(route_fn: fn(&State) -> (R, usize)) -> Self {
        Self {
            route_fn,
            last_route: None,
            last_depth: 0,
            last_focus_count: 0,
            focus_by_depth: [0; 8],
            transition: TransitionState::new(PageTransition::None),
            pages: EmptyPages,
            style: Style::new(),
            _marker: PhantomData,
        }
    }
}

impl<State, R: Copy + PartialEq, const DEPTH: usize> Router<State, R, EmptyPages, DEPTH, Style> {
    /// Creates a multi-page router with a custom maximum stack depth.
    #[must_use]
    pub const fn with_stack_depth(route_fn: fn(&State) -> (R, usize)) -> Self {
        Self {
            route_fn,
            last_route: None,
            last_depth: 0,
            last_focus_count: 0,
            focus_by_depth: [0; DEPTH],
            transition: TransitionState::new(PageTransition::None),
            pages: EmptyPages,
            style: Style::new(),
            _marker: PhantomData,
        }
    }
}

impl<State, R: Copy + PartialEq, Pages, const DEPTH: usize, S: StyleRef>
    Router<State, R, Pages, DEPTH, S>
{
    /// Replaces this router's outer style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> Router<State, R, Pages, DEPTH, &'static Style> {
        Router {
            route_fn: self.route_fn,
            last_route: self.last_route,
            last_depth: self.last_depth,
            last_focus_count: self.last_focus_count,
            focus_by_depth: self.focus_by_depth,
            transition: self.transition,
            pages: self.pages,
            style,
            _marker: PhantomData,
        }
    }

    /// Sets the page transition animation style (`None`, `SlideHorizontal`, `SlideVertical`, or `Fade`).
    #[must_use]
    pub const fn transition(mut self, transition: PageTransition) -> Self {
        self.transition.set_kind(transition);
        self
    }

    /// Registers a page widget tree for a route (zero-allocation static composition).
    #[must_use]
    pub fn page<W>(
        self,
        route: R,
        page: W,
    ) -> Router<State, R, PagePair<Pages, R, W>, DEPTH, S> {
        Router {
            route_fn: self.route_fn,
            last_route: self.last_route,
            last_depth: self.last_depth,
            last_focus_count: self.last_focus_count,
            focus_by_depth: self.focus_by_depth,
            transition: self.transition,
            pages: PagePair {
                head: self.pages,
                route,
                page,
            },
            style: self.style,
            _marker: PhantomData,
        }
    }
}

impl<State, R: Copy + PartialEq, Pages, const DEPTH: usize> Styled
    for Router<State, R, Pages, DEPTH, Style>
{
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, R, Pages, const DEPTH: usize, S: StyleRef> Widget<State, Msg>
    for Router<State, R, Pages, DEPTH, S>
where
    R: Copy + PartialEq,
    Pages: PageList<State, Msg, R>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let (route, _) = (self.route_fn)(state);
        self.pages.measure_active(route, state, available, ctx)
    }

    fn focus_count(&self, state: &State) -> usize {
        let (route, _) = (self.route_fn)(state);
        self.pages.focus_count_active(route, state)
    }

    fn render<Ren: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error> {
        let (route, depth) = (self.route_fn)(state);
        let depth_idx = depth.saturating_sub(1);
        let focus_base = ctx.focus_cursor;
        let cur_fc = self.pages.focus_count_active(route, state);
        let prev_fc = usize::from(self.last_focus_count);
        let focus_in_prev_router = ctx.focus.current() >= focus_base
            && ctx.focus.current() < focus_base.saturating_add(prev_fc);
        let focus_in_cur_router = ctx.focus.current() >= focus_base
            && ctx.focus.current() < focus_base.saturating_add(cur_fc);

        if self.last_route.is_none() {
            self.last_route = Some(route);
            self.last_depth = depth;
            self.last_focus_count = cur_fc.min(usize::from(u16::MAX)) as u16;
            if focus_in_cur_router
                && let Some(slot) = self.focus_by_depth.get_mut(depth_idx)
            {
                *slot = ctx
                    .focus
                    .current()
                    .saturating_sub(focus_base)
                    .min(usize::from(u16::MAX)) as u16;
            }
        } else if self.last_route != Some(route) || self.last_depth != depth {
            // Only adjust focus if it belonged to this router's previous page, so external
            // controls (above OR below this router, such as Tabs / BottomNav / siblings) keep their focus.
            if focus_in_prev_router && ctx.focus.pending_focus_id().is_none() {
                ctx.focus.exit_edit();
                if depth >= self.last_depth {
                    ctx.focus.set_current(focus_base);
                    if let Some(slot) = self.focus_by_depth.get_mut(depth_idx) {
                        *slot = 0;
                    }
                } else {
                    let restored = self
                        .focus_by_depth
                        .get(depth_idx)
                        .copied()
                        .map_or(0, usize::from);
                    ctx.focus.set_current(focus_base.saturating_add(restored));
                }
            }
            self.transition.trigger(depth >= self.last_depth);
            self.last_route = Some(route);
            self.last_depth = depth;
            self.last_focus_count = cur_fc.min(usize::from(u16::MAX)) as u16;
        } else {
            self.last_focus_count = cur_fc.min(usize::from(u16::MAX)) as u16;
            if focus_in_cur_router
                && let Some(slot) = self.focus_by_depth.get_mut(depth_idx)
            {
                *slot = ctx
                    .focus
                    .current()
                    .saturating_sub(focus_base)
                    .min(usize::from(u16::MAX)) as u16;
            }
        }

        let (draw_rect, fade_alpha) = self.transition.transform(rect);
        let clipped = if draw_rect != rect {
            ctx.renderer.push_clip(rect)
        } else {
            false
        };
        let faded = if let Some(a) = fade_alpha {
            ctx.renderer.push_opacity(a)
        } else {
            false
        };
        let res = self.pages.render_active(route, state, draw_rect, ctx);
        if faded {
            ctx.renderer.pop_opacity();
        }
        if clipped {
            ctx.renderer.pop_clip();
        }
        res
    }

    fn render_overlay<Ren: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error> {
        let (route, _) = (self.route_fn)(state);
        self.pages.render_overlay_active(route, state, rect, ctx)
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let (route, _) = (self.route_fn)(state);
        self.pages
            .handle_overlay_active(route, state, rect, event, ctx)
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let (route, _) = (self.route_fn)(state);
        self.pages
            .handle_event_active(route, state, rect, event, ctx)
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        let t = self.transition.tick(dt_ms);
        let p = self.pages.tick_all(dt_ms);
        t || p
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let t = self.transition.tick(dt_ms);
        if t {
            dirty.mark_full();
        }
        let p = self.pages.tick_all_dirty(dt_ms, dirty);
        t || p
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        min_opt_ms(
            self.transition.next_tick_in_ms(),
            self.pages.next_tick_all_ms(),
        )
    }
}
