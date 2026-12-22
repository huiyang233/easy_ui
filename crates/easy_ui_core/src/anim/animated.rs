//! Value-type animation state (embedded directly in widgets or `App`, zero heap allocation).

use crate::anim::easing::{Animatable, Easing, FIXED_ONE};

/// Embedded animated property container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Animated<T: Animatable + PartialEq> {
    start: T,
    current: T,
    target: T,
    elapsed_ms: u32,
    duration_ms: u32,
    easing: Easing,
    active: bool,
}

impl<T: Animatable + PartialEq> Animated<T> {
    /// Creates an animation container resting at `initial`.
    #[must_use]
    pub const fn new(initial: T, duration_ms: u32, easing: Easing) -> Self {
        Self {
            start: initial,
            current: initial,
            target: initial,
            elapsed_ms: 0,
            duration_ms,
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
        self.elapsed_ms = self.elapsed_ms.saturating_add(dt_ms);
        let prev = self.current;
        if self.elapsed_ms >= self.duration_ms || self.duration_ms == 0 {
            self.current = self.target;
            self.active = false;
        } else {
            let linear = ((u64::from(self.elapsed_ms) * u64::from(FIXED_ONE))
                / u64::from(self.duration_ms)) as u16;
            let eased = self.easing.apply(linear);
            self.current = T::lerp(self.start, self.target, eased);
        }
        self.current != prev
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
