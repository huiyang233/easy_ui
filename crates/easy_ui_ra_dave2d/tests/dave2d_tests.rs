//! Unit tests for `easy_ui_ra_dave2d` hardware glyph acceleration and software fallback.

#![forbid(unsafe_code)]

use core::convert::Infallible;
use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect};
use easy_ui_core::render::{GrayscaleGlyph, Renderer};
use easy_ui_ra_dave2d::{Dave2dFramebuffer, Dave2dOps};

#[derive(Debug)]
struct A8Call {
    dst_x: u32,
    dst_y: u32,
    stride: u32,
    w: u32,
    h: u32,
    rgb565: u16,
    alpha: u8,
    mask: Vec<u8>,
}

#[derive(Default)]
struct RecordingOps {
    enable_a8: bool,
    calls: Vec<A8Call>,
}

impl Dave2dOps for RecordingOps {
    type Error = Infallible;

    fn fill_rect(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        _rect: Rect,
        _rgb565: u16,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn blend_rect(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        _rect: Rect,
        _rgb565: u16,
        _alpha: u8,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn fill_circle_aa(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        _center: Point,
        _radius: u16,
        _rgb565: u16,
        _alpha: u8,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn fill_rounded_rect_aa(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        _rect: Rect,
        _radius: u16,
        _rgb565: u16,
        _alpha: u8,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn blend_a8_mask(
        &mut self,
        _fb: &mut [u16],
        _fb_stride: u32,
        dst_x: u32,
        dst_y: u32,
        mask: &[u8],
        mask_stride: u32,
        w: u32,
        h: u32,
        rgb565: u16,
        alpha: u8,
    ) -> Result<bool, Self::Error> {
        if !self.enable_a8 {
            return Ok(false);
        }
        self.calls.push(A8Call {
            dst_x,
            dst_y,
            stride: mask_stride,
            w,
            h,
            rgb565,
            alpha,
            mask: mask.to_vec(),
        });
        Ok(true)
    }
}

#[test]
fn hardware_a8_glyph_unpacks_and_clips_accurately() {
    // 4x2 packed 4-bit glyph:
    // row 0: [0, 5, 10, 15] -> 0x05, 0xAF
    // row 1: [15, 8, 2, 0]  -> 0xF8, 0x20
    let glyph_data: [u8; 4] = [0x05, 0xAF, 0xF8, 0x20];
    let glyph = GrayscaleGlyph {
        width: 4,
        height: 2,
        advance_x: 4,
        offset_x: 0,
        offset_y: 0,
        data: &glyph_data,
    };

    let mut fb = [0u16; 16 * 8];
    let ops = RecordingOps {
        enable_a8: true,
        calls: Vec::new(),
    };
    let mut renderer = Dave2dFramebuffer::new(&mut fb, 16, 8, ops);
    let color = Color::rgba(255, 0, 0, 200);
    // Clip to right 2 columns (x=3..=4) and both rows (y=1..=2)
    let res = renderer.draw_grayscale_glyph_clipped(
        Point::new(2, 1),
        glyph,
        color,
        Rect::new(3, 1, 2, 2),
    );
    assert!(res.is_ok());

    let calls = &renderer.ops().calls;
    assert_eq!(calls.len(), 1);
    let Some(call) = calls.first() else {
        return;
    };
    assert_eq!(
        (call.dst_x, call.dst_y, call.stride, call.w, call.h),
        (3, 1, 2, 2, 2)
    );
    assert_eq!(call.rgb565, color.to_rgb565().0);
    assert_eq!(call.alpha, 200);
    // nibbles: row0 cols 1,2 => [5, 10] => [85, 170]; row1 cols 1,2 => [8, 2] => [136, 34]
    assert_eq!(call.mask.as_slice(), &[85, 170, 136, 34]);
}

#[test]
fn software_fallback_blends_glyph_and_respects_clip() {
    // 2x1 glyph: [15, 0] -> 0xF0
    let glyph_data: [u8; 1] = [0xF0];
    let glyph = GrayscaleGlyph {
        width: 2,
        height: 1,
        advance_x: 2,
        offset_x: 0,
        offset_y: 0,
        data: &glyph_data,
    };

    let bg = Rgb565(0x0000);
    let mut fb = [bg.0; 8 * 4];
    let ops = RecordingOps {
        enable_a8: false,
        calls: Vec::new(),
    };
    let mut renderer = Dave2dFramebuffer::new(&mut fb, 8, 4, ops);
    let fg = Color::rgb(255, 255, 255);
    let res = renderer.draw_grayscale_glyph_clipped(
        Point::new(2, 1),
        glyph,
        fg,
        Rect::new(0, 0, 8, 4),
    );
    assert!(res.is_ok());
    assert!(renderer.ops().calls.is_empty());

    // Pixel (2, 1) should be full white; pixel (3, 1) should remain black
    assert_eq!(fb.get(8 + 2).copied(), Some(fg.to_rgb565().0));
    assert_eq!(fb.get(8 + 3).copied(), Some(bg.0));
}
