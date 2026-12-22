//! Top-level `App` runner and system performance overlay (`PerfOverlay`, zero-cost when `perf-overlay` feature is disabled).

mod perf;
mod runner;

#[cfg(feature = "perf-overlay")]
pub use perf::{FpsCounter, format_perf_line, render_perf_overlay};
pub use perf::{OverlayCorner, PerfOverlayConfig, PerfStats};
pub use runner::App;
