//! `easy_ui_soft` — Minimal software rendering backend for bare-metal framebuffers, Ping-Pong DMA strips,
//! monochrome OLED pages, and desktop windows (`no_std`, `0 unsafe`, `0 panic`).

#![no_std]
#![forbid(unsafe_code)]

pub mod framebuffer;

pub use framebuffer::{
    BandFlusher, MonoPageFramebuffer, Rgb32Framebuffer, Rgb565Framebuffer, Rgb565StripFramebuffer,
    render_rgb565_dirty_strips, render_rgb565_ping_pong_dirty, render_rgb565_ping_pong_dirty_be,
    render_rgb565_strips,
};
