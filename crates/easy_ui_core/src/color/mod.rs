//! Unified color model `Color` (RGBA8) and embedded hardware format conversions (`Mono` / `Rgb565`).

mod formats;

pub(crate) use formats::mul_alpha_fast;
pub use formats::{Color, Mono, Rgb565};
