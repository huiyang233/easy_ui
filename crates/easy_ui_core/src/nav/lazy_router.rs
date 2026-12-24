//! Memory-saving `LazyRouter` + `define_pages!` macro (keeps only the active page in RAM: memory = `max(page)`, zero heap allocation).

use crate::geometry::{Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::nav::transition::{PageTransition, TransitionState};
use crate::render::{DirtyRegion, Renderer};
use crate::style::{Style, StyleRef, Styled};
use crate::widget::traits::{Widget, min_opt_ms};

/// Defines a memory-saving `enum` page container in one call and automatically implements `Widget<State, Msg>` (zero dependencies, zero heap allocation).
///
/// When paired with [`LazyRouter`], only the single active page stays in memory, so RAM usage is `max(page sizes)` rather than their sum.
///
/// # Example
/// ```ignore
/// define_pages!(ActivePage<AppState, Msg> {
///     Home(HomePage),
///     Settings(SettingsPage),
/// });
/// ```
#[macro_export]
macro_rules! define_pages {
    ($vis:vis $name:ident < $state:ty, $msg:ty > { $($variant:ident ( $ty:ty )),+ $(,)? }) => {
        $vis enum $name {
            $($variant($ty),)+
        }

        impl $crate::widget::Widget<$state, $msg> for $name {
            fn widget_style(&self) -> &$crate::style::Style {
                match self {
                    $(Self::$variant(p) => p.widget_style(),)+
                }
            }

            fn measure(
                &self,
                state: &$state,
                available: $crate::geometry::Size,
                ctx: &$crate::layout::LayoutCtx<'_>,
            ) -> $crate::geometry::Size {
                match self {
                    $(Self::$variant(p) => p.measure(state, available, ctx),)+
                }
            }

            fn focus_count(&self, state: &$state) -> usize {
                match self {
                    $(Self::$variant(p) => p.focus_count(state),)+
                }
            }

            fn render<R: $crate::render::Renderer>(
                &mut self,
                state: &$state,
                rect: $crate::geometry::Rect,
                ctx: &mut $crate::layout::RenderCtx<'_, '_, R>,
            ) -> Result<(), R::Error> {
                match self {
                    $(Self::$variant(p) => p.render(state, rect, ctx),)+
                }
            }

            fn handle_event(
                &mut self,
                state: &mut $state,
                rect: $crate::geometry::Rect,
                event: $crate::input::UiEvent,
                ctx: &mut $crate::layout::EventCtx<'_>,
            ) -> $crate::input::EventResult<$msg> {
                match self {
                    $(Self::$variant(p) => p.handle_event(state, rect, event, ctx),)+
                }
            }

            fn tick(&mut self, dt_ms: u32) -> bool {
                match self {
                    $(Self::$variant(p) => p.tick(dt_ms),)+
                }
            }

            fn tick_dirty(
                &mut self,
                dt_ms: u32,
                dirty: &mut $crate::render::DirtyRegion<8>,
            ) -> bool {
                match self {
                    $(Self::$variant(p) => p.tick_dirty(dt_ms, dirty),)+
                }
            }

            fn next_tick_in_ms(&self) -> Option<u32> {
                match self {
                    $(Self::$variant(p) => p.next_tick_in_ms(),)+
                }
            }

            fn render_overlay<R: $crate::render::Renderer>(
                &mut self,
                state: &$state,
                rect: $crate::geometry::Rect,
                ctx: &mut $crate::layout::RenderCtx<'_, '_, R>,
            ) -> Result<(), R::Error> {
                match self {
                    $(Self::$variant(p) => p.render_overlay(state, rect, ctx),)+
                }
            }

            fn handle_overlay_event(
                &mut self,
                state: &mut $state,
                rect: $crate::geometry::Rect,
                event: $crate::input::UiEvent,
                ctx: &mut $crate::layout::EventCtx<'_>,
            ) -> $crate::input::EventResult<$msg> {
                match self {
                    $(Self::$variant(p) => p.handle_overlay_event(state, rect, event, ctx),)+
                }
            }
        }
    };
}

/// Memory-saving multi-page router that constructs the active page on demand (RAM usage is `max(page)`;
/// automatically resets focus to 0 on `push` and restores focus on `pop`; supports `.static_style(&'static Style)`).
///
/// - Use the resident [`crate::nav::Router`] when there are few pages and you want to preserve per-page scroll/animation state;
/// - Use `LazyRouter` with [`define_pages!`] when there are many pages (10–50) or RAM is tight,
///   keeping only the active page in memory with zero heap allocation and zero fragmentation.
pub struct LazyRouter<
    State,
    R: Copy + PartialEq,
    Page,
    const DEPTH: usize = 8,
    S: StyleRef = Style,
> {
    route_fn: fn(&State) -> (R, usize),
    builder_fn: fn(R) -> Page,
    active_route: Option<R>,
    active_page: Option<Page>,
    last_depth: u16,
    last_focus_count: u16,
    focus_stack: [u16; DEPTH],
    transition: TransitionState,
    style: S,
}

impl<State, R: Copy + PartialEq, Page, const DEPTH: usize>
    LazyRouter<State, R, Page, DEPTH, Style>
{
    /// Creates an on-demand multi-page router (pass `|s: &State| s.nav.snapshot()` and a page builder function).
    #[must_use]
    pub const fn new(route_fn: fn(&State) -> (R, usize), builder_fn: fn(R) -> Page) -> Self {
        Self {
            route_fn,
            builder_fn,
            active_route: None,
            active_page: None,
            last_depth: 0,
            last_focus_count: 0,
            focus_stack: [0; DEPTH],
            transition: TransitionState::new(PageTransition::None),
            style: Style::new(),
        }
    }
}

impl<State, R: Copy + PartialEq, Page, const DEPTH: usize, S: StyleRef>
    LazyRouter<State, R, Page, DEPTH, S>
{
    /// Replaces this router's outer style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> LazyRouter<State, R, Page, DEPTH, &'static Style> {
        LazyRouter {
            route_fn: self.route_fn,
            builder_fn: self.builder_fn,
            active_route: self.active_route,
            active_page: self.active_page,
            last_depth: self.last_depth,
            last_focus_count: self.last_focus_count,
            focus_stack: self.focus_stack,
            transition: self.transition,
            style,
        }
    }

    /// Sets the page transition animation style (`None`, `SlideHorizontal`, `SlideVertical`, or `Fade`).
    #[must_use]
    pub const fn transition(mut self, transition: PageTransition) -> Self {
        self.transition.set_kind(transition);
        self
    }

    fn ensure_page(&mut self, route: R) -> &mut Page {
        let needs_rebuild = match self.active_route {
            Some(prev) => prev != route || self.active_page.is_none(),
            None => true,
        };
        if needs_rebuild {
            self.active_page = Some((self.builder_fn)(route));
            self.active_route = Some(route);
        }
        self.active_page.get_or_insert_with(|| (self.builder_fn)(route))
    }

    /// Syncs route changes: rebuilds the target page on demand, updates focus count, then resets focus to 0 on push or restores it on pop based on stack depth.
    fn sync_and_ensure_page<Msg>(
        &mut self,
        state: &State,
        route: R,
        depth: usize,
        focus_base: usize,
        focus: &mut crate::input::FocusManager,
    ) -> &mut Page
    where
        Page: Widget<State, Msg>,
    {
        let prev_route = self.active_route;
        let prev_depth = usize::from(self.last_depth);
        let prev_fc = usize::from(self.last_focus_count);
        let prev_focus = focus.current();

        let needs_rebuild = match prev_route {
            Some(prev) => prev != route || self.active_page.is_none(),
            None => true,
        };
        if needs_rebuild {
            self.active_page = Some((self.builder_fn)(route));
            self.active_route = Some(route);
        }

        let cur_fc = self
            .active_page
            .as_ref()
            .map_or(0, |p| p.focus_count(state));
        if focus_base == 0 {
            focus.set_total(cur_fc);
        }

        let focus_in_prev_router =
            prev_focus >= focus_base && prev_focus < focus_base.saturating_add(prev_fc);
        let focus_in_cur_router =
            prev_focus >= focus_base && prev_focus < focus_base.saturating_add(cur_fc);

        match prev_route {
            None => {
                self.last_depth = depth.min(usize::from(u16::MAX)) as u16;
                self.last_focus_count = cur_fc.min(usize::from(u16::MAX)) as u16;
                if focus_in_cur_router {
                    let idx = depth.saturating_sub(1);
                    if let Some(slot) = self.focus_stack.get_mut(idx) {
                        *slot = prev_focus
                            .saturating_sub(focus_base)
                            .min(usize::from(u16::MAX)) as u16;
                    }
                }
            }
            Some(pr) if pr == route && prev_depth == depth => {
                self.last_focus_count = cur_fc.min(usize::from(u16::MAX)) as u16;
                if focus_in_cur_router {
                    let idx = depth.saturating_sub(1);
                    if let Some(slot) = self.focus_stack.get_mut(idx) {
                        *slot = prev_focus
                            .saturating_sub(focus_base)
                            .min(usize::from(u16::MAX)) as u16;
                    }
                }
            }
            Some(_) => {
                // Only adjust focus if it belonged to this router's previous page.
                if focus_in_prev_router && focus.pending_focus_id().is_none() {
                    focus.exit_edit();
                    if depth > prev_depth {
                        let prev_idx = prev_depth.saturating_sub(1);
                        if let Some(slot) = self.focus_stack.get_mut(prev_idx) {
                            *slot = prev_focus
                                .saturating_sub(focus_base)
                                .min(usize::from(u16::MAX)) as u16;
                        }
                        focus.set_current(focus_base);
                        let cur_idx = depth.saturating_sub(1);
                        if let Some(slot) = self.focus_stack.get_mut(cur_idx) {
                            *slot = 0;
                        }
                    } else if depth < prev_depth {
                        let cur_idx = depth.saturating_sub(1);
                        let restored = self
                            .focus_stack
                            .get(cur_idx)
                            .copied()
                            .map_or(0, usize::from);
                        focus.set_current(focus_base.saturating_add(restored));
                    } else {
                        focus.set_current(focus_base);
                        let cur_idx = depth.saturating_sub(1);
                        if let Some(slot) = self.focus_stack.get_mut(cur_idx) {
                            *slot = 0;
                        }
                    }
                }
                self.transition.trigger(depth >= prev_depth);
                self.last_depth = depth.min(usize::from(u16::MAX)) as u16;
                self.last_focus_count = cur_fc.min(usize::from(u16::MAX)) as u16;
            }
        }

        self.active_page.get_or_insert_with(|| (self.builder_fn)(route))
    }
}

impl<State, R: Copy + PartialEq, Page, const DEPTH: usize> Styled
    for LazyRouter<State, R, Page, DEPTH, Style>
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

impl<State, Msg, R, Page, const DEPTH: usize, S: StyleRef> Widget<State, Msg>
    for LazyRouter<State, R, Page, DEPTH, S>
where
    R: Copy + PartialEq,
    Page: Widget<State, Msg>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        if let Some(page) = self.active_page.as_ref() {
            page.measure(state, available, ctx)
        } else {
            available
        }
    }

    fn focus_count(&self, state: &State) -> usize {
        if let Some(page) = self.active_page.as_ref() {
            page.focus_count(state)
        } else {
            0
        }
    }

    fn render<Ren: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error> {
        let (route, depth) = (self.route_fn)(state);
        let focus_base = ctx.focus_cursor;
        let (draw_rect, fade_alpha) = {
            let _ = self.sync_and_ensure_page(state, route, depth, focus_base, ctx.focus);
            self.transition.transform(rect)
        };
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
        let res = if let Some(page) = self.active_page.as_mut() {
            page.render(state, draw_rect, ctx)
        } else {
            Ok(())
        };
        if faded {
            ctx.renderer.pop_opacity();
        }
        if clipped {
            ctx.renderer.pop_clip();
        }
        res
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let (route, depth) = (self.route_fn)(state);
        let focus_base = ctx.focus_cursor;
        let page = self.sync_and_ensure_page(state, route, depth, focus_base, ctx.focus);
        let res = page.handle_event(state, rect, event, ctx);

        // If the callback immediately modified the nav stack (push/pop), rebuild the target page and sync focus right away
        let (after_route, after_depth) = (self.route_fn)(state);
        if after_route != route || after_depth != depth {
            let _ = self.sync_and_ensure_page(state, after_route, after_depth, focus_base, ctx.focus);
            ctx.changed = true;
        }
        res
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        let t = self.transition.tick(dt_ms);
        let p = self.active_page.as_mut().is_some_and(|p| p.tick(dt_ms));
        t || p
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let t = self.transition.tick(dt_ms);
        if t {
            dirty.mark_full();
        }
        let p = self
            .active_page
            .as_mut()
            .is_some_and(|p| p.tick_dirty(dt_ms, dirty));
        t || p
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        min_opt_ms(
            self.transition.next_tick_in_ms(),
            self.active_page.as_ref().and_then(Widget::next_tick_in_ms),
        )
    }

    fn render_overlay<Ren: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, Ren>,
    ) -> Result<(), Ren::Error> {
        let (route, _) = (self.route_fn)(state);
        let page = self.ensure_page(route);
        page.render_overlay(state, rect, ctx)
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let (route, _) = (self.route_fn)(state);
        let page = self.ensure_page(route);
        page.handle_overlay_event(state, rect, event, ctx)
    }
}
