//! `easy_ui_image` — Unified image asset library for Easy UI (compile-time zero-copy by default, with optional runtime decoding).
//!
//! - **Default (`default = ["macros"]`)**: provides the [`image!`] proc macro to bake PNG / JPG / BMP / SVG at compile time into
//!   zero-copy `ImageData<'static>` residing in Flash (**0 RAM, 0 decoding CPU, 0 `alloc`**).
//! - **`features = ["bmp"]`**: enables a pure `#![no_std]` zero-heap-allocation runtime BMP parser ([`bmp::BmpImage`]).
//! - **`features = ["runtime"]`**: enables runtime dynamic decoding ([`runtime::decode_image`], supporting PNG / JPG / BMP,
//!   suitable for loading images dynamically from an SD card or network).

#![no_std]
#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
extern crate alloc;

#[cfg(feature = "macros")]
pub use easy_ui_image_macros::image;

#[cfg(feature = "bmp")]
pub mod bmp;

#[cfg(feature = "runtime")]
pub mod runtime;

#[cfg(feature = "bmp")]
pub use bmp::{BmpImage, decode_bmp};

#[cfg(feature = "runtime")]
pub use runtime::{ImageDecodeError, OwnedImage, decode_image, decode_image_rgb565};
