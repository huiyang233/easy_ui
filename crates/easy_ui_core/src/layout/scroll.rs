//! Smooth container scroll state (supports vertical & horizontal scrolling, inertial fling, scroll wheel, focus scroll-into-view, and zero-cost `NoScroll` for non-scrolling containers).

use crate::anim::{Animated, Easing};
use crate::layout::FlexDirection;
use crate::style::Overflow;

/// Zero-sized scroll state marker for non-scrolling `Flex` containers (0 bytes RAM overhead).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoScroll;

/// Abstraction allowing `Flex` to carry either zero-byte [`NoScroll`] or full [`ScrollState`].
pub trait ScrollSlot: Copy + core::fmt::Debug {
    /// Updates scroll bounds for the given container axis direction.
    fn update_bounds_for_direction(
        &mut self,
        content_len: u32,
        viewport_len: u32,
        overflow: Overflow,
        dir: FlexDirection,
    );
    /// Current rendered scroll offset in pixels.
    fn current_offset(&self) -> i32;
    /// Maximum scrollable distance in pixels.
    fn max_scroll(&self) -> i32;
    /// Smoothly scrolls by `delta`.
    fn scroll_by(&mut self, delta: i32) -> bool;
    /// Begins pointer drag scrolling.
    fn begin_drag(&mut self);
    /// Tracks finger movement while dragging.
    fn drag_by(&mut self, pointer_delta: i32) -> bool;
    /// Ends drag scrolling (optionally launching inertial fling).
    fn end_drag(&mut self);
    /// Smoothly brings a focused child span into the visible viewport.
    fn ensure_visible(&mut self, item_start: i32, item_len: i32, viewport_len: i32);
    /// Advances scroll / fling animation.
    fn tick(&mut self, dt_ms: u32) -> bool;
    /// Returns milliseconds until next animation frame, or `None` when idle.
    fn next_tick_in_ms(&self) -> Option<u32>;
}

impl ScrollSlot for NoScroll {
    #[inline]
    fn update_bounds_for_direction(
        &mut self,
        _content_len: u32,
        _viewport_len: u32,
        _overflow: Overflow,
        _dir: FlexDirection,
    ) {
    }

    #[inline]
    fn current_offset(&self) -> i32 {
        0
    }

    #[inline]
    fn max_scroll(&self) -> i32 {
        0
    }

    #[inline]
    fn scroll_by(&mut self, _delta: i32) -> bool {
        false
    }

    #[inline]
    fn begin_drag(&mut self) {}

    #[inline]
    fn drag_by(&mut self, _pointer_delta: i32) -> bool {
        false
    }

    #[inline]
    fn end_drag(&mut self) {}

    #[inline]
    fn ensure_visible(&mut self, _item_start: i32, _item_len: i32, _viewport_len: i32) {}

    #[inline]
    fn tick(&mut self, _dt_ms: u32) -> bool {
        false
    }

    #[inline]
    fn next_tick_in_ms(&self) -> Option<u32> {
        None
    }
}

/// Single-axis scroll state supporting vertical/horizontal `Overflow`, smooth animation,
/// touch drag with inertial fling deceleration, scroll wheel, and focus scroll-into-view.
#[derive(Clone, Copy, Debug)]
pub struct ScrollState {
    offset: Animated<i32>,
    max_scroll: i32,
    /// Inertial fling velocity in pixels per second (signed; positive scrolls forward).
    velocity_px_s: i16,
    /// Last pointer drag step (signed; opposite of scroll delta) used to seed fling on `end_drag`.
    last_drag_step: i16,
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
            velocity_px_s: 0,
            last_drag_step: 0,
            dragging: false,
        }
    }

    /// Updates the maximum vertical scroll range from content size, viewport size, and `Overflow` policy.
    pub fn update_bounds(&mut self, content_len: u32, viewport_len: u32, overflow: Overflow) {
        self.update_bounds_for_direction(content_len, viewport_len, overflow, FlexDirection::Column);
    }

    /// Updates the maximum scroll range respecting `dir` (`Column` checks vertical axis; `Row` checks horizontal axis).
    pub fn update_bounds_for_direction(
        &mut self,
        content_len: u32,
        viewport_len: u32,
        overflow: Overflow,
        dir: FlexDirection,
    ) {
        let can_scroll = match overflow {
            Overflow::Hidden => false,
            Overflow::Scroll(axis) | Overflow::Auto(axis) => match dir {
                FlexDirection::Column => axis.allows_vertical(),
                FlexDirection::Row => axis.allows_horizontal(),
            },
        };

        if !can_scroll {
            self.max_scroll = 0;
            self.offset.snap(0);
            self.velocity_px_s = 0;
            self.last_drag_step = 0;
            self.dragging = false;
            return;
        }

        let max_s = content_len.saturating_sub(viewport_len) as i32;
        self.max_scroll = max_s.max(0);
        let clamped_target = self.offset.target().clamp(0, self.max_scroll);
        if clamped_target != self.offset.target() {
            self.offset.animate_to(clamped_target);
        }
        if self.max_scroll == 0 {
            self.velocity_px_s = 0;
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

    /// Smoothly scrolls by `delta` (positive scrolls forward/down/right, negative scrolls backward).
    pub fn scroll_by(&mut self, delta: i32) -> bool {
        if self.max_scroll == 0 {
            return false;
        }
        self.velocity_px_s = 0;
        let next = self
            .offset
            .target()
            .saturating_add(delta)
            .clamp(0, self.max_scroll);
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
            self.velocity_px_s = 0;
            self.last_drag_step = 0;
        }
    }

    /// Tracks finger movement while dragging (`pointer_delta`: dragging negative scrolls content forward).
    pub fn drag_by(&mut self, pointer_delta: i32) -> bool {
        if !self.dragging || self.max_scroll == 0 || pointer_delta == 0 {
            return false;
        }
        // Exponentially smooth recent drag step to estimate release velocity
        let step = pointer_delta
            .saturating_neg()
            .clamp(i32::from(i16::MIN) / 4, i32::from(i16::MAX) / 4) as i16;
        self.last_drag_step = ((i32::from(self.last_drag_step) + i32::from(step) * 3) / 4) as i16;

        let next = self
            .offset
            .current()
            .saturating_sub(pointer_delta)
            .clamp(0, self.max_scroll);
        if next != self.offset.current() {
            self.offset.snap(next);
            true
        } else {
            false
        }
    }

    /// Ends drag scrolling (triggered by `DragEnd` or `Cancel`); triggers smooth inertial fling if released with speed.
    pub fn end_drag(&mut self) {
        if self.dragging {
            self.dragging = false;
            // Launch inertial glide if last drag step exceeds 3px/event (~180 px/s at 60Hz)
            if self.last_drag_step.abs() >= 3 && self.max_scroll > 0 {
                let vel = (i32::from(self.last_drag_step).saturating_mul(40))
                    .clamp(-1600, 1600) as i16;
                self.velocity_px_s = vel;
            } else {
                self.velocity_px_s = 0;
            }
            self.last_drag_step = 0;
        }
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
            self.velocity_px_s = 0;
            self.offset.animate_to(clamped);
        }
    }

    /// Advances the scroll animation and inertial fling deceleration.
    pub fn tick(&mut self, dt_ms: u32) -> bool {
        if self.velocity_px_s != 0 && !self.dragging && self.max_scroll > 0 && dt_ms > 0 {
            let dt = dt_ms.min(64) as i32;
            let delta = (i32::from(self.velocity_px_s).saturating_mul(dt)) / 1000;
            let prev = self.offset.current();
            let next = prev.saturating_add(delta).clamp(0, self.max_scroll);
            self.offset.snap(next);

            // Exponential friction (~12% decay per 16ms tick)
            let steps = dt_ms.div_ceil(16).min(8);
            let mut v = i32::from(self.velocity_px_s);
            for _ in 0..steps {
                v = (v * 88) / 100;
            }
            if next == 0 || next == self.max_scroll || v.abs() < 24 {
                self.velocity_px_s = 0;
            } else {
                self.velocity_px_s = v as i16;
            }
            return next != prev;
        }
        self.offset.tick(dt_ms)
    }

    /// Returns milliseconds until the next scroll/fling frame, or `None` when completely stationary.
    #[must_use]
    pub const fn next_tick_in_ms(&self) -> Option<u32> {
        if self.velocity_px_s != 0 && !self.dragging && self.max_scroll > 0 {
            return Some(16);
        }
        self.offset.next_tick_in_ms()
    }
}

impl ScrollSlot for ScrollState {
    #[inline]
    fn update_bounds_for_direction(
        &mut self,
        content_len: u32,
        viewport_len: u32,
        overflow: Overflow,
        dir: FlexDirection,
    ) {
        ScrollState::update_bounds_for_direction(self, content_len, viewport_len, overflow, dir);
    }

    #[inline]
    fn current_offset(&self) -> i32 {
        ScrollState::current_offset(self)
    }

    #[inline]
    fn max_scroll(&self) -> i32 {
        ScrollState::max_scroll(self)
    }

    #[inline]
    fn scroll_by(&mut self, delta: i32) -> bool {
        ScrollState::scroll_by(self, delta)
    }

    #[inline]
    fn begin_drag(&mut self) {
        ScrollState::begin_drag(self);
    }

    #[inline]
    fn drag_by(&mut self, pointer_delta: i32) -> bool {
        ScrollState::drag_by(self, pointer_delta)
    }

    #[inline]
    fn end_drag(&mut self) {
        ScrollState::end_drag(self);
    }

    #[inline]
    fn ensure_visible(&mut self, item_start: i32, item_len: i32, viewport_len: i32) {
        ScrollState::ensure_visible(self, item_start, item_len, viewport_len);
    }

    #[inline]
    fn tick(&mut self, dt_ms: u32) -> bool {
        ScrollState::tick(self, dt_ms)
    }

    #[inline]
    fn next_tick_in_ms(&self) -> Option<u32> {
        ScrollState::next_tick_in_ms(self)
    }
}
