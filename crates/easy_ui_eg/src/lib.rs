//! `easy_ui_eg` — Zero-cost adapter from any `embedded-graphics-core` `DrawTarget` to `easy_ui_core::Renderer`.
//!
//! Compatible with all community `embedded-graphics` display drivers (`mipidsi`, `st7789`, `ili9341`, `ssd1306`, etc.),
//! `#![no_std]`, `#![forbid(unsafe_code)]`, and zero heap allocation.

#![no_std]
#![forbid(unsafe_code)]

pub mod adapter;

pub use adapter::{EgColorConvert, EmbeddedGraphicsRenderer};
