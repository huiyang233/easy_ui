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
    ///
    /// Uses pure 32-bit unsigned arithmetic (zero 64-bit software division on Cortex-M / RISC-V).
    #[must_use]
    pub const fn apply(self, t: u16) -> u16 {
        let max = FIXED_ONE as u32;
        match self {
            Self::Linear => t,
            Self::EaseOutCubic => {
                let inv = (FIXED_ONE - t) as u32;
                let inv_sq = (inv * inv) / max;
                let inv_cu = (inv_sq * inv) / max;
                FIXED_ONE.saturating_sub(inv_cu as u16)
            }
            Self::EaseInOutQuad => {
                let half = max / 2;
                let x = t as u32;
                if x < half {
                    ((2 * x * x) / max) as u16
                } else {
                    let inv = max.saturating_sub(x);
                    max.saturating_sub((2 * inv * inv) / max) as u16
                }
            }
        }
    }
}

/// Computes `((mag as u64 * t as u64) / 65535) as u32` in pure 32-bit arithmetic (exact for all `mag: u32`, `t < 65535`).
#[inline]
const fn scale_u32_by_fp(mag: u32, t: u16) -> u32 {
    let t32 = t as u32;
    let d = FIXED_ONE as u32;
    (mag / d) * t32 + ((mag % d) * t32) / d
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
        let mag = to.abs_diff(from);
        let delta = scale_u32_by_fp(mag, t);
        if to >= from {
            from.wrapping_add_unsigned(delta)
        } else {
            from.wrapping_sub_unsigned(delta)
        }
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
        let mag = to.abs_diff(from);
        let delta = scale_u32_by_fp(mag, t);
        if to >= from {
            from.saturating_add(delta)
        } else {
            from.saturating_sub(delta)
        }
    }
}

impl Animatable for u16 {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        if t == 0 {
            return from;
        }
        if t == FIXED_ONE {
            return to;
        }
        let mag = u32::from(to.abs_diff(from));
        let delta = ((mag * u32::from(t)) / u32::from(FIXED_ONE)) as u16;
        if to >= from {
            from.saturating_add(delta)
        } else {
            from.saturating_sub(delta)
        }
    }
}

impl Animatable for i16 {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        if t == 0 {
            return from;
        }
        if t == FIXED_ONE {
            return to;
        }
        let mag = u32::from(to.abs_diff(from));
        let delta = ((mag * u32::from(t)) / u32::from(FIXED_ONE)) as u16;
        if to >= from {
            from.wrapping_add_unsigned(delta)
        } else {
            from.wrapping_sub_unsigned(delta)
        }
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
        let mag = u32::from(to.abs_diff(from));
        let delta = ((mag * u32::from(t)) / u32::from(FIXED_ONE)) as u8;
        if to >= from {
            from.saturating_add(delta)
        } else {
            from.saturating_sub(delta)
        }
    }
}

impl Animatable for crate::geometry::CompactRect {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        Self {
            x: i16::lerp(from.x, to.x, t),
            y: i16::lerp(from.y, to.y, t),
            w: u16::lerp(from.w, to.w, t),
            h: u16::lerp(from.h, to.h, t),
        }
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
