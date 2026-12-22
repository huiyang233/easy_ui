//! Fixed-point animation system (no floating point, no heap allocation, zero panic).

mod animated;
mod easing;

pub use animated::Animated;
pub use easing::{Animatable, Easing, FIXED_ONE};
