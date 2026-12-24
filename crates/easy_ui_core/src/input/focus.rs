//! Global focus manager and sliding focus ring animation (compact 8-byte internal rect storage).

use core::num::NonZeroU16;

use crate::anim::{Animated, Easing};
use crate::geometry::{CompactRect, Rect};
use crate::theme::{ColorToken, ColorValue};

/// Compact 2-byte stable widget focus identifier (`Option<FocusId>` is also 2 bytes via `NonZeroU16` niche).
///
/// Attach to any widget via [`.with_focus_id(id)`](crate::widget::FocusExt::with_focus_id) (zero RAM cost
/// on untagged widgets, compatible with `.static_style(&SHARED_STYLE)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FocusId(pub NonZeroU16);

impl FocusId {
    /// Creates a [`FocusId`] from a non-zero `u16`, returning `None` if `id == 0`.
    #[must_use]
    pub const fn new(id: u16) -> Option<Self> {
        match NonZeroU16::new(id) {
            Some(nz) => Some(Self(nz)),
            None => None,
        }
    }

    /// Wraps an already-validated [`NonZeroU16`].
    #[must_use]
    pub const fn from_nonzero(id: NonZeroU16) -> Self {
        Self(id)
    }

    /// Creates a [`FocusId`] in `const` contexts without panicking (maps `0` to `1`).
    #[must_use]
    pub const fn const_id(id: u16) -> Self {
        match NonZeroU16::new(id) {
            Some(nz) => Self(nz),
            None => Self(NonZeroU16::MIN),
        }
    }

    /// Returns the underlying non-zero `u16` identifier.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0.get()
    }
}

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

/// Global focus and sliding highlight ring manager (compact `CompactRect` + `u16` counters + optional `FocusId` anchor).
#[derive(Clone, Debug)]
pub struct FocusManager {
    ring: Animated<CompactRect>,
    current: u16,
    total: u16,
    pending_id: Option<FocusId>,
    active_id: Option<FocusId>,
    editing: bool,
    has_initialized_rect: bool,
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
            ring: Animated::new(CompactRect::ZERO, 160, Easing::EaseOutCubic),
            current: 0,
            total: 0,
            pending_id: None,
            active_id: None,
            editing: false,
            has_initialized_rect: false,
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
        let clamped_total = total.min(usize::from(u16::MAX)) as u16;
        self.total = clamped_total;
        if clamped_total == 0 {
            self.current = 0;
            self.has_initialized_rect = false;
        } else if self.current >= clamped_total {
            self.current = clamped_total.saturating_sub(1);
        }
    }

    /// Returns the total number of focusable widgets reported in the latest layout/event pass.
    #[must_use]
    pub const fn total(&self) -> usize {
        self.total as usize
    }

    /// Returns the current focus index.
    #[must_use]
    pub const fn current(&self) -> usize {
        self.current as usize
    }

    /// Returns the stable [`FocusId`] of the currently focused widget, if it was tagged with `.with_focus_id(...)`.
    #[must_use]
    pub const fn active_focus_id(&self) -> Option<FocusId> {
        self.active_id
    }

    /// Returns the pending programmatic [`FocusId`] request, if not yet resolved by the next traversal.
    #[must_use]
    pub const fn pending_focus_id(&self) -> Option<FocusId> {
        self.pending_id
    }

    /// Requests programmatic focus transfer to the widget tagged with `id` (resolved on the next render or event pass).
    pub fn request_focus_id(&mut self, id: FocusId) {
        self.editing = false;
        self.pending_id = Some(id);
        self.active_id = Some(id);
    }

    /// Sets the focus index directly (e.g., to sync focus on touch tap or programmatic jump).
    pub fn set_current(&mut self, index: usize) {
        self.pending_id = None;
        self.active_id = None;
        if self.total == 0 {
            self.current = index.min(usize::from(u16::MAX)) as u16;
        } else {
            self.current = index.min(usize::from(self.total.saturating_sub(1))) as u16;
        }
    }

    /// Moves focus to the next item (wraps around).
    pub fn next(&mut self) {
        self.pending_id = None;
        self.active_id = None;
        if self.total > 0 {
            self.current = ((u32::from(self.current).saturating_add(1)) % u32::from(self.total)) as u16;
        }
    }

    /// Moves focus to the previous item (wraps around).
    pub fn prev(&mut self) {
        self.pending_id = None;
        self.active_id = None;
        if self.total > 0 {
            self.current = if self.current == 0 {
                self.total.saturating_sub(1)
            } else {
                self.current.saturating_sub(1)
            };
        }
    }

    #[inline]
    pub(crate) fn take_matching_pending_id(&mut self, id: FocusId) -> bool {
        if self.pending_id == Some(id) {
            self.pending_id = None;
            true
        } else {
            false
        }
    }

    #[inline]
    pub(crate) fn set_current_anchored(&mut self, index: usize, id: FocusId) {
        self.pending_id = None;
        self.active_id = Some(id);
        if self.total == 0 {
            self.current = index.min(usize::from(u16::MAX)) as u16;
        } else {
            self.current = index.min(usize::from(self.total.saturating_sub(1))) as u16;
        }
    }

    #[inline]
    pub(crate) fn set_active_id(&mut self, id: Option<FocusId>) {
        self.active_id = id;
    }

    #[inline]
    pub(crate) fn clear_pending_id(&mut self) {
        self.pending_id = None;
    }

    /// Prepares focus ring tracking before each frame render.
    pub fn begin_frame(&mut self) {}

    /// Reports the screen rect of the focused widget after layout/render to drive the sliding ring animation.
    pub fn report_focused_rect(&mut self, rect: Rect) {
        let compact = CompactRect::from_rect(rect);
        if !self.has_initialized_rect {
            self.ring.snap(compact);
            self.has_initialized_rect = true;
        } else {
            self.ring.animate_to(compact);
        }
    }

    /// Advances the sliding focus ring animation.
    pub fn tick(&mut self, dt_ms: u32) -> bool {
        self.ring.tick(dt_ms)
    }

    /// Returns the next animation tick interval in milliseconds, or `None` when the focus ring is at rest.
    #[must_use]
    pub const fn next_tick_in_ms(&self) -> Option<u32> {
        self.ring.next_tick_in_ms()
    }

    /// Returns the current interpolated focus highlight rectangle.
    #[must_use]
    pub fn active_ring_rect(&self) -> Option<Rect> {
        if self.total == 0 || !self.has_initialized_rect {
            None
        } else {
            Some(self.ring.current().to_rect())
        }
    }
}
