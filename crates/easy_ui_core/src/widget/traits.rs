//! Core `Widget` trait definition (unified interface for all built-in and custom widgets, without color generics).

use crate::geometry::{Rect, Size};
use crate::input::{EventResult, FocusId, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer};
use crate::style::{Style, Styled};

/// Returns the smaller of two optional wakeup durations (in milliseconds).
#[inline]
pub(crate) const fn min_opt_ms(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(if x < y { x } else { y }),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

/// Unified abstraction for all UI widgets.
///
/// To add a custom widget, simply implement this trait (and optionally use `impl_styled!` for all style methods).
/// Without changing any rendering backend, the same widget code runs unmodified on desktop, RGB565 color screens, and monochrome OLEDs.
pub trait Widget<State, Msg> {
    /// Return a reference to the widget's style (used by the layout engine for size, positioning, `flex_grow`, etc.).
    fn widget_style(&self) -> &Style;

    /// Measure the widget's desired size within the given available space.
    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size;

    /// Return the number of focusable elements in this widget subtree (defaults to `0` for non-focusable widgets).
    fn focus_count(&self, _state: &State) -> usize {
        0
    }

    /// Render the widget within the layout-assigned `rect`.
    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;

    /// Second-pass top-level overlay rendering (outside parent clip stacks, used for dropdowns, virtual keyboards, toasts, etc.).
    fn render_overlay<R: Renderer>(
        &mut self,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    /// Priority overlay event interception; returns [`EventResult::Ignored`] when unconsumed.
    fn handle_overlay_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    /// Handle an input event, mutating `&mut State` directly and returning [`EventResult`].
    fn handle_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    /// Advance internal widget animations; returns `true` if visual state changed.
    fn tick(&mut self, _dt_ms: u32) -> bool {
        false
    }

    /// Advance internal widget animations and record fine-grained dirty rectangles into `dirty`.
    ///
    /// Widgets with localized animations (such as `Switch`, `ProgressBar`, `RingGauge`, `Spinner`,
    /// `TextInput`, and marquee `Label`) override this to invalidate only their own bounds instead of
    /// forcing a full-screen redraw.
    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        if self.tick(dt_ms) {
            dirty.mark_full();
            true
        } else {
            false
        }
    }

    /// Returns the suggested delay in milliseconds until this widget next needs a `tick` call,
    /// or `None` if completely idle (allowing MCUs to enter deep sleep / WFI).
    fn next_tick_in_ms(&self) -> Option<u32> {
        None
    }
}

/// Sentinel upper bound below which `ctx.focus_cursor` represents real active focus slots
/// (background renders under an open `Modal` shift `focus_cursor` near `usize::MAX / 2`).
const ACTIVE_FOCUS_CURSOR_LIMIT: usize = usize::MAX / 4;

/// Zero-overhead wrapper attaching a stable [`FocusId`] to any widget.
///
/// Adds only 2 bytes (`FocusId`) to tagged widgets and 0 bytes to all untagged widgets.
/// Compatible with `.static_style(&SHARED_STYLE)` and custom widgets.
#[derive(Clone, Debug)]
pub struct WithFocusId<W> {
    id: FocusId,
    inner: W,
}

impl<W> WithFocusId<W> {
    /// Wraps `inner` with the given stable [`FocusId`].
    #[must_use]
    pub const fn new(id: FocusId, inner: W) -> Self {
        Self { id, inner }
    }

    /// Returns the attached [`FocusId`].
    #[must_use]
    pub const fn id(&self) -> FocusId {
        self.id
    }

    /// Returns an immutable reference to the wrapped widget.
    #[must_use]
    pub const fn inner(&self) -> &W {
        &self.inner
    }

    /// Returns a mutable reference to the wrapped widget.
    #[must_use]
    pub fn inner_mut(&mut self) -> &mut W {
        &mut self.inner
    }

    /// Consumes the wrapper and returns the inner widget.
    #[must_use]
    pub fn into_inner(self) -> W {
        self.inner
    }
}

impl<W: Styled> Styled for WithFocusId<W> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        self.inner.style_mut()
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        self.inner.style_ref()
    }
}

impl<State, Msg, W: Widget<State, Msg>> Widget<State, Msg> for WithFocusId<W> {
    #[inline]
    fn widget_style(&self) -> &Style {
        self.inner.widget_style()
    }

    #[inline]
    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        self.inner.measure(state, available, ctx)
    }

    #[inline]
    fn focus_count(&self, state: &State) -> usize {
        self.inner.focus_count(state)
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let start = ctx.focus_cursor;
        let count = self.inner.focus_count(state);
        let active_pass = count > 0 && start < ACTIVE_FOCUS_CURSOR_LIMIT;
        if active_pass
            && (ctx.focus.take_matching_pending_id(self.id)
                || (ctx.focus.active_focus_id() == Some(self.id)
                    && (ctx.focus.current() < start
                        || ctx.focus.current() >= start.saturating_add(count))))
        {
            ctx.focus.set_current_anchored(start, self.id);
        }
        let res = self.inner.render(state, rect, ctx);
        if active_pass {
            let cur = ctx.focus.current();
            if cur >= start && cur < ctx.focus_cursor {
                ctx.focus.set_active_id(Some(self.id));
            } else if ctx.focus.active_focus_id() == Some(self.id) {
                ctx.focus.set_active_id(None);
            }
        }
        res
    }

    #[inline]
    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.inner.render_overlay(state, rect, ctx)
    }

    #[inline]
    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        self.inner.handle_overlay_event(state, rect, event, ctx)
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let start = ctx.focus_cursor;
        let count = self.inner.focus_count(state);
        let active_pass = count > 0 && start < ACTIVE_FOCUS_CURSOR_LIMIT;
        if active_pass
            && (ctx.focus.take_matching_pending_id(self.id)
                || (ctx.focus.active_focus_id() == Some(self.id)
                    && (ctx.focus.current() < start
                        || ctx.focus.current() >= start.saturating_add(count))))
        {
            ctx.focus.set_current_anchored(start, self.id);
        }
        let res = self.inner.handle_event(state, rect, event, ctx);
        if active_pass {
            let cur = ctx.focus.current();
            if cur >= start && cur < ctx.focus_cursor {
                ctx.focus.set_active_id(Some(self.id));
            } else if ctx.focus.active_focus_id() == Some(self.id) {
                ctx.focus.set_active_id(None);
            }
        }
        res
    }

    #[inline]
    fn tick(&mut self, dt_ms: u32) -> bool {
        self.inner.tick(dt_ms)
    }

    #[inline]
    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        self.inner.tick_dirty(dt_ms, dirty)
    }

    #[inline]
    fn next_tick_in_ms(&self) -> Option<u32> {
        self.inner.next_tick_in_ms()
    }
}

/// Extension trait attaching a stable [`FocusId`] to any widget without `State`/`Msg` inference ambiguity.
pub trait FocusExt: Sized {
    /// Wraps this widget in [`WithFocusId`] so it can be focused via `App::focus_by_id(id)`
    /// and automatically re-anchored across dynamic layout shifts.
    #[must_use]
    fn with_focus_id(self, id: FocusId) -> WithFocusId<Self> {
        WithFocusId::new(id, self)
    }
}

impl<T> FocusExt for T {}
