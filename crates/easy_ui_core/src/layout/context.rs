//! Layout, render, and event-dispatch contexts (passed by reference down the call stack, zero heap allocation, no color generics).

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::input::{FocusManager, NavEvent, UiEvent};
use crate::render::{ClippedRenderer, FontProvider, Renderer, draw_text_with, measure_text_with};
use crate::style::{FontId, InheritedStyle, Style};
use crate::theme::Theme;

/// Main-axis direction of a Flex container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlexDirection {
    /// Vertical layout (`Column`).
    #[default]
    Column,
    /// Horizontal layout (`Row`).
    Row,
}

/// Layout measurement context.
pub struct LayoutCtx<'a> {
    /// Current theme.
    pub theme: &'a Theme,
    /// Lightweight styles inherited from parent.
    pub inherited: InheritedStyle,
    /// Unified font provider.
    pub fonts: &'a dyn FontProvider,
}

impl<'a> LayoutCtx<'a> {
    /// Merges a child container's style to produce a nested layout context.
    #[must_use]
    pub fn child(&self, style: &Style) -> Self {
        Self {
            theme: self.theme,
            inherited: self.inherited.inherit(style),
            fonts: self.fonts,
        }
    }

    /// Measures text dimensions using the current font provider.
    #[must_use]
    pub fn measure_text(&self, text: &str, font: FontId) -> Size {
        measure_text_with(self.fonts, text, font)
    }
}

/// Rendering pass context.
pub struct RenderCtx<'a, 'r, R: Renderer> {
    /// Current theme.
    pub theme: &'a Theme,
    /// Current inherited style.
    pub inherited: InheritedStyle,
    /// Unified font provider.
    pub fonts: &'a dyn FontProvider,
    /// Renderer with a clip stack.
    pub renderer: &'a mut ClippedRenderer<'r, R>,
    /// Global focus manager.
    pub focus: &'a mut FocusManager,
    /// Focus slot cursor incremented during traversal.
    pub focus_cursor: usize,
    /// Monotonic frame identifier (shared across all bands of the same frame for layout caching).
    pub frame_id: u16,
    /// `true` on bands 1..N of a multi-band frame (focus was already collected on band 0).
    pub is_subsequent_band: bool,
}

impl<'a, 'r, R: Renderer> RenderCtx<'a, 'r, R> {
    /// Claims the next focus slot and returns `true` if this widget is currently focused.
    pub fn next_focus_slot(&mut self, rect: Rect) -> bool {
        let slot = self.focus_cursor;
        self.focus_cursor = self.focus_cursor.saturating_add(1);
        let is_focused = slot == self.focus.current();
        if is_focused {
            let visible = rect.intersect(self.renderer.current_clip());
            if !visible.is_empty() {
                self.focus.report_focused_rect(rect);
            }
        }
        is_focused
    }

    /// Measures text dimensions.
    #[must_use]
    pub fn measure_text(&self, text: &str, font: FontId) -> Size {
        measure_text_with(self.fonts, text, font)
    }

    /// Draws anti-aliased text (automatically falls back to the built-in 8x8 font).
    pub fn draw_text(
        &mut self,
        origin: Point,
        text: &str,
        font: FontId,
        color: Color,
    ) -> Result<(), R::Error> {
        draw_text_with(self.renderer, self.fonts, origin, text, font, color)
    }
}

/// Event-dispatch pass context.
pub struct EventCtx<'a> {
    /// Current theme.
    pub theme: &'a Theme,
    /// Current inherited style.
    pub inherited: InheritedStyle,
    /// Unified font provider.
    pub fonts: &'a dyn FontProvider,
    /// Global focus manager.
    pub focus: &'a mut FocusManager,
    /// Focus slot cursor incremented during traversal.
    pub focus_cursor: usize,
    /// Whether this event mutated internal UI state (e.g., scrolling or focus change).
    pub changed: bool,
    /// Whether this pointer/drag/wheel event was consumed by a child widget (prevents outer scroll containers from also handling it).
    pub handled: bool,
}

/// Result of unified encoder/keyboard edit-mode navigation handling via [`EventCtx::handle_edit_nav`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditNavAction {
    /// Event was consumed internally (toggled edit mode on `Confirm` or exited on `Back`).
    Handled,
    /// Focused widget received a non-zero `NavEvent::Adjust(delta)` (already marked consumed).
    Adjust(i16),
    /// Event was not an applicable focused edit-nav event; continue handling pointer/other events.
    Ignored,
}

impl<'a> EventCtx<'a> {
    /// Claims the next focus slot, returning `(slot_index, is_currently_focused)`.
    pub fn next_focus_slot(&mut self) -> (usize, bool) {
        let slot = self.focus_cursor;
        self.focus_cursor = self.focus_cursor.saturating_add(1);
        (slot, slot == self.focus.current())
    }

    /// Marks this event as consumed so parent or sibling containers will not double-handle it.
    #[inline]
    pub fn consume(&mut self) {
        self.handled = true;
    }

    /// Unified handler for focus-gated encoder/keyboard edit controls (`Slider`, `Switch`, `Tabs`, `Carousel`, etc.).
    ///
    /// - `Confirm` (when `is_focused`): toggles focus edit mode, marks `changed` and `consumed`, returns [`EditNavAction::Handled`].
    /// - `Back` (when `is_focused && is_editing()`): exits edit mode, marks `changed` and `consumed`, returns [`EditNavAction::Handled`].
    /// - `Adjust(delta)` (when `is_focused && delta != 0`): marks `consumed`, returns [`EditNavAction::Adjust(delta)`].
    /// - Anything else: returns [`EditNavAction::Ignored`].
    pub fn handle_edit_nav(&mut self, is_focused: bool, event: UiEvent) -> EditNavAction {
        if !is_focused {
            return EditNavAction::Ignored;
        }
        match event {
            UiEvent::Nav(NavEvent::Confirm) => {
                if self.focus.is_editing() {
                    self.focus.exit_edit();
                } else {
                    self.focus.enter_edit();
                }
                self.changed = true;
                self.consume();
                EditNavAction::Handled
            }
            UiEvent::Nav(NavEvent::Back) if self.focus.is_editing() => {
                self.focus.exit_edit();
                self.changed = true;
                self.consume();
                EditNavAction::Handled
            }
            UiEvent::Nav(NavEvent::Adjust(delta)) if delta != 0 => {
                self.consume();
                EditNavAction::Adjust(delta)
            }
            _ => EditNavAction::Ignored,
        }
    }
}
