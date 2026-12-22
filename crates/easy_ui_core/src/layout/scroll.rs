//! Smooth container scroll state (supports touch drag, scroll wheel, focus scroll-into-view, and overflow disabling).

use crate::anim::{Animated, Easing};
use crate::style::Overflow;

/// Vertical / single-axis scroll state with smooth animation and bounds clamping.
#[derive(Clone, Copy, Debug)]
pub struct ScrollState {
    offset: Animated<i32>,
    max_scroll: i32,
    dragging: bool,
}

impl Default for ScrollState {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollState {
    /// Creates an initial scroll state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            offset: Animated::new(0, 180, Easing::EaseOutCubic),
            max_scroll: 0,
            dragging: false,
        }
    }

    /// Updates the maximum scroll range from content size, viewport size, and `Overflow` policy.
    pub fn update_bounds(&mut self, content_len: u32, viewport_len: u32, overflow: Overflow) {
        let can_scroll = match overflow {
            Overflow::Hidden => false,
            Overflow::Scroll(axis) | Overflow::Auto(axis) => axis.allows_vertical(),
        };

        if !can_scroll {
            self.max_scroll = 0;
            self.offset.snap(0);
            self.dragging = false;
            return;
        }

        let max_s = content_len.saturating_sub(viewport_len) as i32;
        self.max_scroll = max_s.max(0);
        let clamped_target = self.offset.target().clamp(0, self.max_scroll);
        if clamped_target != self.offset.target() {
            self.offset.animate_to(clamped_target);
        }
    }

    /// Current rendered scroll offset in pixels.
    #[must_use]
    pub const fn current_offset(&self) -> i32 {
        self.offset.current()
    }

    /// Maximum scroll distance.
    #[must_use]
    pub const fn max_scroll(&self) -> i32 {
        self.max_scroll
    }

    /// Smoothly scrolls by `delta` (positive scrolls down, negative scrolls up).
    pub fn scroll_by(&mut self, delta: i32) -> bool {
        if self.max_scroll == 0 {
            return false;
        }
        let next = self.offset.target().saturating_add(delta).clamp(0, self.max_scroll);
        if next != self.offset.target() {
            self.offset.animate_to(next);
            true
        } else {
            false
        }
    }

    /// Begins drag scrolling (triggered by `DragStart`).
    pub fn begin_drag(&mut self) {
        if self.max_scroll > 0 {
            self.dragging = true;
        }
    }

    /// Tracks finger movement while dragging (`pointer_delta_y`: dragging upward is negative and scrolls content down).
    pub fn drag_by(&mut self, pointer_delta_y: i32) -> bool {
        if !self.dragging || self.max_scroll == 0 || pointer_delta_y == 0 {
            return false;
        }
        let next = self
            .offset
            .current()
            .saturating_sub(pointer_delta_y)
            .clamp(0, self.max_scroll);
        if next != self.offset.current() {
            self.offset.snap(next);
            true
        } else {
            false
        }
    }

    /// Ends drag scrolling (triggered by `DragEnd` or `Cancel`).
    pub fn end_drag(&mut self) {
        self.dragging = false;
    }

    /// Smoothly scrolls an item into the viewport when focus moves to it (Scroll-Into-View).
    pub fn ensure_visible(&mut self, item_start: i32, item_len: i32, viewport_len: i32) {
        if self.max_scroll == 0 {
            return;
        }
        let item_end = item_start.saturating_add(item_len);
        let cur = self.offset.target();
        let view_end = cur.saturating_add(viewport_len);
        let next = if item_start < cur {
            item_start
        } else if item_end > view_end {
            item_end.saturating_sub(viewport_len)
        } else {
            cur
        };
        let clamped = next.clamp(0, self.max_scroll);
        if clamped != cur {
            self.offset.animate_to(clamped);
        }
    }

    /// Advances the scroll animation.
    pub fn tick(&mut self, dt_ms: u32) -> bool {
        self.offset.tick(dt_ms)
    }
}
