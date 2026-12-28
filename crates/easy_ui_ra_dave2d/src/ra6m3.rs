//! Built-in Renesas RA6M3 TES D/AVE 2D hardware driver adapter (`0 unsafe`).
//!
//! Enabled via `features = ["ra6m3"]` on `easy_ui_ra_dave2d` (or `features = ["ra-dave2d-ra6m3"]`
//! on the unified `easy_ui` facade crate) so applications need zero GPU boilerplate.

use core::convert::Infallible;
use easy_ui_core::geometry::{Point, Rect};
use ra6m3_hal::drw::Dave2d;

use crate::Dave2dOps;

/// Ready-to-use RA6M3 TES D/AVE 2D GPU backend implementing [`Dave2dOps`].
pub struct Ra6m3Dave2d {
    drw: Dave2d,
}

impl Ra6m3Dave2d {
    /// Initializes the RA6M3 TES D/AVE 2D GPU peripheral and returns a ready backend.
    #[must_use]
    pub fn new() -> Self {
        Self { drw: Dave2d::new() }
    }

    /// Wraps an existing [`ra6m3_hal::drw::Dave2d`] peripheral handle.
    #[must_use]
    pub const fn from_peripheral(drw: Dave2d) -> Self {
        Self { drw }
    }

    /// Returns the Dave2D hardware revision register (`HWREVISION`).
    #[inline]
    #[must_use]
    pub const fn hw_revision(&self) -> u32 {
        self.drw.hw_revision()
    }
}

impl Default for Ra6m3Dave2d {
    fn default() -> Self {
        Self::new()
    }
}

impl Dave2dOps for Ra6m3Dave2d {
    type Error = Infallible;

    #[inline]
    fn fill_rect(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
    ) -> Result<(), Self::Error> {
        if rect.size.width == 0 || rect.size.height == 0 || rect.origin.x < 0 || rect.origin.y < 0 {
            return Ok(());
        }
        self.drw.fill_rect(
            fb,
            fb_stride,
            rect.origin.x as u32,
            rect.origin.y as u32,
            rect.size.width,
            rect.size.height,
            rgb565,
        );
        Ok(())
    }

    #[inline]
    fn blend_rect(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        if alpha == 0
            || rect.size.width == 0
            || rect.size.height == 0
            || rect.origin.x < 0
            || rect.origin.y < 0
        {
            return Ok(());
        }
        self.drw.blend_rect(
            fb,
            fb_stride,
            rect.origin.x as u32,
            rect.origin.y as u32,
            rect.size.width,
            rect.size.height,
            rgb565,
            alpha,
        );
        Ok(())
    }

    #[inline]
    fn fill_circle_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        center: Point,
        radius: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        self.drw.fill_circle_aa(
            fb,
            fb_stride,
            center.x,
            center.y,
            u32::from(radius),
            rgb565,
            alpha,
        );
        Ok(())
    }

    #[inline]
    fn fill_rounded_rect_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        radius: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        self.drw.fill_rounded_rect_aa(
            fb,
            fb_stride,
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
            u32::from(radius),
            rgb565,
            alpha,
        );
        Ok(())
    }

    #[inline]
    fn fill_line_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        p0: Point,
        p1: Point,
        width: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        self.drw.fill_line_aa(
            fb,
            fb_stride,
            p0.x,
            p0.y,
            p1.x,
            p1.y,
            u32::from(width),
            rgb565,
            alpha,
        );
        Ok(true)
    }

    #[inline]
    fn fill_trapezoid_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        p0: Point,
        p1: Point,
        bottom_y: i32,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        self.drw.fill_trapezoid_aa(
            fb,
            fb_stride,
            p0.x,
            p0.y,
            p1.x,
            p1.y,
            bottom_y,
            rgb565,
            alpha,
        );
        Ok(true)
    }

    #[inline]
    fn fill_ring_arc_aa(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        center: Point,
        outer_r: u16,
        inner_r: u16,
        start_permille: u16,
        sweep_permille: u16,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        self.drw.fill_ring_arc_aa(
            fb,
            fb_stride,
            center.x,
            center.y,
            u32::from(outer_r),
            u32::from(inner_r),
            start_permille,
            sweep_permille,
            rgb565,
            alpha,
        );
        Ok(true)
    }

    #[inline]
    fn blend_a8_mask(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        dst_x: u32,
        dst_y: u32,
        mask: &[u8],
        mask_stride: u32,
        w: u32,
        h: u32,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        self.drw.blend_a8_mask(
            fb,
            fb_stride,
            dst_x,
            dst_y,
            mask,
            mask_stride,
            w,
            h,
            rgb565,
            alpha,
        );
        Ok(true)
    }
}
