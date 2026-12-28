//! `easy_ui_ra_dave2d` — Renesas RA (RA6M3 / RA6M4 / RA8D1) TES D/AVE 2D GPU rendering backend (`#![no_std]`, `0 unsafe`).
//!
//! Integrates with `ra6m3-hal` (or any Renesas RA HAL) via the safe [`Dave2dOps`] hardware abstraction trait:
//! - Enable `features = ["ra6m3"]` to use the built-in [`Ra6m3Dave2d`] driver with zero boilerplate;
//! - Solid & translucent rectangles use Dave2D hardware rasterization;
//! - Anti-aliased rounded rectangles, circles, thick lines, trapezoids, and ring arcs use Dave2D hardware acceleration;
//! - 8-bit / 4-bit anti-aliased glyphs and text fall back cleanly to fast RGB565 blending when not overridden.

#![no_std]
#![forbid(unsafe_code)]

pub mod dave2d;
#[cfg(feature = "ra6m3")]
pub mod ra6m3;

pub use dave2d::{Dave2dFramebuffer, Dave2dOps};
#[cfg(feature = "ra6m3")]
pub use ra6m3::Ra6m3Dave2d;
