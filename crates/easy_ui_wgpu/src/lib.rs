//! `easy_ui_wgpu` — True GPU rendering backend based on `wgpu` (`#![forbid(unsafe_code)]`).
//!
//! Features:
//! - [`WgpuVectorRenderer`] + [`WgpuVectorPresenter`]: true hardware WGSL analytic-SDF instanced GPU renderer
//!   (renders rounded rects, borders, circles, thick lines, trapezoids, ring arcs, and glyphs directly on Metal/Vulkan/DX12);
//! - [`WgpuCanvasRenderer`] + [`WgpuPresenter`]: RGBA8 staging canvas with incremental dirty-row texture upload.

#![forbid(unsafe_code)]

pub mod gpu;

pub use gpu::vector::{VECTOR_WGSL, WgpuVectorPresenter, WgpuVectorRenderer};
pub use gpu::{BLIT_WGSL, WgpuCanvasRenderer, WgpuPresenter};
