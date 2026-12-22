//! `easy_ui_wgpu` — GPU rendering backend based on `wgpu` (`#![forbid(unsafe_code)]`).
//!
//! Features:
//! - Provides [`WgpuCanvasRenderer`] implementing `easy_ui_core::Renderer` (with pixel-level dirty-rect tracking, guaranteeing exact Z-order for complex overlays and transparency stacks);
//! - Provides [`WgpuPresenter`] (built-in WGSL fullscreen shader pipeline + incremental `write_texture` upload of dirty rows only), attachable directly to a `winit` window `wgpu::Surface` or a headless offscreen texture.

#![forbid(unsafe_code)]

pub mod gpu;

pub use gpu::{BLIT_WGSL, WgpuCanvasRenderer, WgpuPresenter};
