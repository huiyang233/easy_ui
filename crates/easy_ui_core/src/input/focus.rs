//! Global focus manager and sliding focus ring animation.

use crate::anim::{Animated, Easing};
use crate::geometry::Rect;
use crate::theme::{ColorToken, ColorValue};

/// Global focus highlight ring style configuration (shown by default; set to `None` to let widgets draw custom highlights).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusRingStyle {
    /// Disables the default focus ring so widgets render their own focus highlights.
    None,
    /// Smoothly sliding outline focus ring (enabled by default).
    Outline {
        /// Border stroke width in pixels.
        width: u16,
        /// Corner radius in pixels.
        radius: u16,
        /// Outward pixel offset relative to the target widget bounds.
        offset: i16,
        /// Border color (defaults to `ColorToken::FocusRing`).
        color: ColorValue,
    },
}

impl Default for FocusRingStyle {
    fn default() -> Self {
        Self::default_outline()
    }
}

impl FocusRingStyle {
    /// Default sliding outline style.
    #[must_use]
    pub const fn default_outline() -> Self {
        Self::Outline {
            width: 2,
            radius: 6,
            offset: 2,
            color: ColorValue::Token(ColorToken::FocusRing),
        }
    }
}

/// Global focus and sliding highlight ring manager.
#[derive(Clone, Debug)]
pub struct FocusManager {
    current: usize,
    total: usize,
    editing: bool,
    has_initialized_rect: bool,
    ring: Animated<Rect>,
    target_rect: Option<Rect>,
}

impl Default for FocusManager {
    fn default() -> Self {
        Self::new()
    }
}

impl FocusManager {
    /// Creates a focus manager (defaulting to a 160 ms cubic ease-out sliding animation).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            current: 0,
            total: 0,
            editing: false,
            has_initialized_rect: false,
            ring: Animated::new(Rect::ZERO, 160, Easing::EaseOutCubic),
            target_rect: None,
        }
    }

    /// Returns `true` if currently in encoder "edit mode" (locks focus; `Prev`/`Next` map to `Adjust`).
    #[must_use]
    pub const fn is_editing(&self) -> bool {
        self.editing
    }

    /// Enters edit mode (locks the current focus).
    pub fn enter_edit(&mut self) {
        self.editing = true;
    }

    /// Exits edit mode (resumes focus navigation).
    pub fn exit_edit(&mut self) {
        self.editing = false;
    }

    /// Updates the total number of focusable widgets on the current page and clamps the focus index.
    pub fn set_total(&mut self, total: usize) {
        self.total = total;
        if total == 0 {
            self.current = 0;
            self.target_rect = None;
            self.has_initialized_rect = false;
        } else if self.current >= total {
            self.current = total.saturating_sub(1);
        }
    }

    /// Returns the current focus index.
    #[must_use]
    pub const fn current(&self) -> usize {
        self.current
    }

    /// Sets the focus index directly (e.g., to sync focus on touch tap).
    pub fn set_current(&mut self, index: usize) {
        if self.total == 0 {
            self.current = 0;
        } else {
            self.current = index.min(self.total.saturating_sub(1));
        }
    }

    /// Moves focus to the next item (wraps around).
    pub fn next(&mut self) {
        if self.total > 0 {
            self.current = (self.current.saturating_add(1)) % self.total;
        }
    }

    /// Moves focus to the previous item (wraps around).
    pub fn prev(&mut self) {
        if self.total > 0 {
            self.current = if self.current == 0 {
                self.total.saturating_sub(1)
            } else {
                self.current.saturating_sub(1)
            };
        }
    }

    /// Clears the reported target rectangle before each frame render.
    pub fn begin_frame(&mut self) {
        self.target_rect = None;
    }

    /// Reports the screen rect of the focused widget after layout/render to drive the sliding ring animation.
    pub fn report_focused_rect(&mut self, rect: Rect) {
        self.target_rect = Some(rect);
        if !self.has_initialized_rect {
            self.ring.snap(rect);
            self.has_initialized_rect = true;
        } else {
            self.ring.animate_to(rect);
        }
    }

    /// Advances the sliding focus ring animation.
    pub fn tick(&mut self, dt_ms: u32) -> bool {
        self.ring.tick(dt_ms)
    }

    /// Returns the current interpolated focus highlight rectangle.
    #[must_use]
    pub fn active_ring_rect(&self) -> Option<Rect> {
        if self.total == 0 || !self.has_initialized_rect {
            None
        } else {
            Some(self.ring.current())
        }
    }
}
