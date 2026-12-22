//! `easy_ui_stm32_dma2d` — STM32 DMA2D (Chrom-ART) hardware-accelerated 2D rendering backend (`#![no_std]`, `0 unsafe`).
//!
//! Integrates with `embassy-stm32` / `stm32h7xx-hal` / `stm32f4xx-hal` via the safe [`Dma2dOps`] hardware abstraction trait:
//! - Solid rectangle fills use DMA2D **R2M (Register-to-Memory)** hardware acceleration;
//! - Translucent rectangle blending uses DMA2D **M2M_BLEND** hardware acceleration;
//! - 256-level anti-aliased edges and glyphs fall back to fast 16-bit `Rgb565::blend`.

#![no_std]
#![forbid(unsafe_code)]

pub mod dma2d;

pub use dma2d::{Dma2dFramebuffer, Dma2dOps};
