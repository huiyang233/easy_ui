//! Fixed-point easing curves and animatable interpolation trait.

use crate::geometry::{Point, Rect, Size};

/// Fixed-point integer representation of `1.0` (`0..=65535`).
pub const FIXED_ONE: u16 = u16::MAX;

/// Easing curve type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
    /// Linear interpolation.
    Linear,
    /// Cubic ease-out (fast start, smooth deceleration; suited for focus rings and scrolling).
    #[default]
    EaseOutCubic,
    /// Quadratic ease-in-out.
    EaseInOutQuad,
}

impl Easing {
    /// Maps linear progress `t` (`0..=65535`) to eased progress (`0..=65535`).
    #[must_use]
    pub const fn apply(self, t: u16) -> u16 {
        match self {
            Self::Linear => t,
            Self::EaseOutCubic => {
                let inv = (FIXED_ONE - t) as u64;
                let max = FIXED_ONE as u64;
                let inv_sq = (inv * inv) / max;
                let inv_cu = (inv_sq * inv) / max;
                FIXED_ONE.saturating_sub(inv_cu as u16)
            }
            Self::EaseInOutQuad => {
                let max = FIXED_ONE as u64;
                let half = max / 2;
                let x = t as u64;
                if x < half {
                    let v = (2 * x * x) / max;
                    v as u16
                } else {
                    let inv = max.saturating_sub(x);
                    let v = max.saturating_sub((2 * inv * inv) / max);
                    v as u16
                }
            }
        }
    }
}

/// Types that can be interpolated in fixed-point animations.
pub trait Animatable: Copy {
    /// Interpolates between `from` and `to` by fixed-point progress `t` (`0..=65535`).
    #[must_use]
    fn lerp(from: Self, to: Self, t: u16) -> Self;
}

impl Animatable for i32 {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        if t == 0 {
            return from;
        }
        if t == FIXED_ONE {
            return to;
        }
        let diff = i64::from(to) - i64::from(from);
        let delta = (diff * i64::from(t)) / i64::from(FIXED_ONE);
        (i64::from(from) + delta).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }
}

impl Animatable for u32 {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        if t == 0 {
            return from;
        }
        if t == FIXED_ONE {
            return to;
        }
        let diff = i64::from(to) - i64::from(from);
        let delta = (diff * i64::from(t)) / i64::from(FIXED_ONE);
        (i64::from(from) + delta).clamp(0, i64::from(u32::MAX)) as u32
    }
}

impl Animatable for u8 {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        if t == 0 {
            return from;
        }
        if t == FIXED_ONE {
            return to;
        }
        let diff = i32::from(to) - i32::from(from);
        let delta = (diff * i32::from(t)) / i32::from(FIXED_ONE);
        (i32::from(from) + delta).clamp(0, 255) as u8
    }
}

impl Animatable for Point {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        Self {
            x: i32::lerp(from.x, to.x, t),
            y: i32::lerp(from.y, to.y, t),
        }
    }
}

impl Animatable for Size {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        Self {
            width: u32::lerp(from.width, to.width, t),
            height: u32::lerp(from.height, to.height, t),
        }
    }
}

impl Animatable for Rect {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        Self {
            origin: Point::lerp(from.origin, to.origin, t),
            size: Size::lerp(from.size, to.size, t),
        }
    }
}
