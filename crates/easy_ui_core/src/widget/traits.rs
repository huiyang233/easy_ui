//! Core `Widget` trait definition (unified interface for all built-in and custom widgets, without color generics).

use crate::geometry::{Rect, Size};
use crate::input::UiEvent;
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::Style;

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

    /// Priority overlay event interception; returns `(consumed, optional_msg)`.
    fn handle_overlay_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> (bool, Option<Msg>) {
        (false, None)
    }

    /// Handle an input event, mutating `&mut State` directly or returning `Some(Msg)` for external handling.
    fn handle_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> Option<Msg> {
        None
    }

    /// Advance internal widget animations; returns `true` if visual state changed.
    fn tick(&mut self, _dt_ms: u32) -> bool {
        false
    }
}
