//! Value-type animation state (embedded directly in widgets or `App`, zero heap allocation).

use crate::anim::easing::{Animatable, Easing, FIXED_ONE};

/// Embedded animated property container (compact `u16` timers up to 65.5 s; pure 32-bit tick math).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Animated<T: Animatable + PartialEq> {
    start: T,
    current: T,
    target: T,
    elapsed_ms: u16,
    duration_ms: u16,
    easing: Easing,
    active: bool,
}

impl<T: Animatable + PartialEq> Animated<T> {
    /// Creates an animation container resting at `initial` (`duration_ms` clamped to `u16::MAX` = 65.5 s).
    #[must_use]
    pub const fn new(initial: T, duration_ms: u32, easing: Easing) -> Self {
        let dur = if duration_ms > u16::MAX as u32 {
            u16::MAX
        } else {
            duration_ms as u16
        };
        Self {
            start: initial,
            current: initial,
            target: initial,
            elapsed_ms: 0,
            duration_ms: dur,
            easing,
            active: false,
        }
    }

    /// Jumps immediately to `value` without animation.
    pub fn snap(&mut self, value: T) {
        self.start = value;
        self.current = value;
        self.target = value;
        self.elapsed_ms = 0;
        self.active = false;
    }

    /// Smoothly transitions to `target`; no-op if `target` is unchanged.
    pub fn animate_to(&mut self, target: T) {
        if self.target == target {
            return;
        }
        if self.duration_ms == 0 {
            self.snap(target);
            return;
        }
        self.start = self.current;
        self.target = target;
        self.elapsed_ms = 0;
        self.active = true;
    }

    /// Advances animation time by `dt_ms` milliseconds; returns `true` if the current value changed.
    pub fn tick(&mut self, dt_ms: u32) -> bool {
        if !self.active {
            return false;
        }
        let dt = dt_ms.min(u32::from(u16::MAX)) as u16;
        self.elapsed_ms = self.elapsed_ms.saturating_add(dt);
        let prev = self.current;
        if self.elapsed_ms >= self.duration_ms || self.duration_ms == 0 {
            self.current = self.target;
            self.active = false;
        } else {
            let linear = ((u32::from(self.elapsed_ms) * u32::from(FIXED_ONE))
                / u32::from(self.duration_ms)) as u16;
            let eased = self.easing.apply(linear);
            self.current = T::lerp(self.start, self.target, eased);
        }
        self.current != prev
    }

    /// Returns the suggested next frame tick interval in milliseconds (`Some(16)` while active, `None` when idle).
    #[must_use]
    pub const fn next_tick_in_ms(&self) -> Option<u32> {
        if self.active {
            let rem = self.duration_ms.saturating_sub(self.elapsed_ms) as u32;
            if rem == 0 {
                Some(1)
            } else if rem < 16 {
                Some(rem)
            } else {
                Some(16)
            }
        } else {
            None
        }
    }

    /// Returns the current interpolated value.
    #[must_use]
    pub const fn current(&self) -> T {
        self.current
    }

    /// Returns the final target value.
    #[must_use]
    pub const fn target(&self) -> T {
        self.target
    }

    /// Returns `true` if the animation is currently running.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }
}
