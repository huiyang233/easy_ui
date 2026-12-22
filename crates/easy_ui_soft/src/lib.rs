//! `easy_ui_soft` — Minimal software rendering backend for bare-metal framebuffers and desktop windows (`no_std`, `0 unsafe`, `0 panic`).

#![no_std]
#![forbid(unsafe_code)]

pub mod framebuffer;

pub use framebuffer::{
    Rgb32Framebuffer, Rgb565Framebuffer, Rgb565StripFramebuffer, render_rgb565_dirty_strips,
    render_rgb565_strips,
};
