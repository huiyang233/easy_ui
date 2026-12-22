//! Software framebuffer renderers split into full-screen (`full`) and low-RAM strip (`strip`) modules.

mod full;
mod strip;

pub use full::{Rgb32Framebuffer, Rgb565Framebuffer};
pub use strip::{Rgb565StripFramebuffer, render_rgb565_strips};
