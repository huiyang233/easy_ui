//! `easy_ui_ttf` — Load `.ttf` / `.otf` / `.ttc` vector fonts directly with real-time anti-aliased rasterization (`no_std + alloc`, `0 unsafe`, `0 panic`).

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod font;

pub use font::{TtfError, TtfFont};
