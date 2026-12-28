//! `easy_ui` — Unified entry point for the Easy UI embedded & desktop GUI framework.
//!
//! Enable only what your target needs via Cargo features:
//! - Default (no features): `#![no_std]`, zero-dependency core (`widgets`, `layout`, `nav`, `anim`, `theme`, `error`)
//! - `perf-overlay`: built-in FPS / CPU / memory overlay
//! - `fast-shapes`: fast integer geometry mode for low-clock MCUs / 1-bit OLEDs
//! - `soft`: software RGB565 / RGB32 / Mono framebuffers & Ping-Pong strip renderer
//! - `eg`: `embedded-graphics-core` `DrawTarget` adapter
//! - `stm32-dma2d`: STM32 Chrom-ART (DMA2D) hardware accelerator
//! - `wgpu`: cross-platform GPU renderer
//! - `image` / `image-bmp` / `image-runtime`: compile-time `image!` macro & optional runtime decoders
//! - `ttf`: runtime anti-aliased TTF/OTF/TTC font provider (`fontdue`)
//! - `i18n` / `i18n-global`: compile-time TOML `i18n!` macro (mutually exclusive explicit `t!(lang, key)` vs global `t!(key)`)

#![no_std]
#![forbid(unsafe_code)]

pub use easy_ui_core as core;
pub use easy_ui_core::{anim, app, color, error, geometry, input, layout, nav, render, style, theme, widget};

#[cfg(feature = "soft")]
pub use easy_ui_soft as soft;

#[cfg(feature = "eg")]
pub use easy_ui_eg as eg;

#[cfg(feature = "stm32-dma2d")]
pub use easy_ui_stm32_dma2d as dma2d;

#[cfg(feature = "ra-dave2d")]
pub use easy_ui_ra_dave2d as dave2d;

#[cfg(feature = "wgpu")]
pub use easy_ui_wgpu as wgpu;

#[cfg(feature = "image")]
pub use easy_ui_image as image;

#[cfg(feature = "ttf")]
pub use easy_ui_ttf as ttf;

#[cfg(any(feature = "i18n", feature = "i18n-global"))]
pub use easy_ui_i18n::i18n;

/// Unified prelude re-exporting core types plus enabled backend/asset conveniences.
pub mod prelude {
    pub use easy_ui_core::prelude::*;

    #[cfg(feature = "soft")]
    pub use easy_ui_soft::{
        Rgb32Framebuffer, Rgb565Framebuffer, Rgb565StripFramebuffer, render_rgb565_dirty_strips,
        render_rgb565_strips,
    };

    #[cfg(feature = "eg")]
    pub use easy_ui_eg::{EgColorConvert, EmbeddedGraphicsRenderer};

    #[cfg(feature = "stm32-dma2d")]
    pub use easy_ui_stm32_dma2d::{Dma2dFramebuffer, Dma2dOps};

    #[cfg(feature = "ra-dave2d")]
    pub use easy_ui_ra_dave2d::{Dave2dFramebuffer, Dave2dOps};

    #[cfg(feature = "ra-dave2d-ra6m3")]
    pub use easy_ui_ra_dave2d::Ra6m3Dave2d;

    #[cfg(feature = "wgpu")]
    pub use easy_ui_wgpu::{
        WgpuCanvasRenderer, WgpuPresenter, WgpuVectorPresenter, WgpuVectorRenderer,
    };

    #[cfg(feature = "image")]
    pub use easy_ui_image::image;

    #[cfg(feature = "image-bmp")]
    pub use easy_ui_image::{BmpImage, decode_bmp};

    #[cfg(feature = "image-runtime")]
    pub use easy_ui_image::{ImageDecodeError, OwnedImage, decode_image, decode_image_rgb565};

    #[cfg(feature = "ttf")]
    pub use easy_ui_ttf::{TtfError, TtfFont};

    #[cfg(any(feature = "i18n", feature = "i18n-global"))]
    pub use easy_ui_i18n::i18n;
}
