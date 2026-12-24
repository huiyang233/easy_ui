//! `easy_ui_stm32_dma2d` unit tests: verify R2M fills, M2M_BLEND translucent blending, and dirty-rect tracking using pure-Rust `MockDma2dOps`.

#![forbid(unsafe_code)]

use core::convert::Infallible;

use easy_ui_core::color::Rgb565;
use easy_ui_core::prelude::*;
use easy_ui_stm32_dma2d::{Dma2dFramebuffer, Dma2dOps};

struct MockDma2dOps {
    r2m_calls: usize,
    m2m_blend_calls: usize,
    m2m_blit_calls: usize,
    a4_glyph_calls: usize,
}

impl MockDma2dOps {
    const fn new() -> Self {
        Self {
            r2m_calls: 0,
            m2m_blend_calls: 0,
            m2m_blit_calls: 0,
            a4_glyph_calls: 0,
        }
    }
}

impl Dma2dOps for MockDma2dOps {
    type Error = Infallible;

    fn fill_rect_r2m(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
    ) -> Result<(), Self::Error> {
        self.r2m_calls = self.r2m_calls.saturating_add(1);
        let stride = fb_stride as usize;
        for y in rect.top()..rect.bottom() {
            let start = (y as usize)
                .saturating_mul(stride)
                .saturating_add(rect.left() as usize);
            let end = (y as usize)
                .saturating_mul(stride)
                .saturating_add(rect.right() as usize);
            if let Some(row) = fb.get_mut(start..end) {
                row.fill(rgb565);
            }
        }
        Ok(())
    }

    fn blend_rect_m2m(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        self.m2m_blend_calls = self.m2m_blend_calls.saturating_add(1);
        let fg = Rgb565(rgb565);
        let stride = fb_stride as usize;
        for y in rect.top()..rect.bottom() {
            let base = (y as usize).saturating_mul(stride);
            for x in rect.left()..rect.right() {
                let idx = base.saturating_add(x as usize);
                if let Some(slot) = fb.get_mut(idx) {
                    *slot = Rgb565::blend(Rgb565(*slot), fg, alpha).0;
                }
            }
        }
        Ok(())
    }

    fn blit_rgb565_m2m(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        origin: Point,
        pixels_be: &[u8],
    ) -> Result<(), Self::Error> {
        self.m2m_blit_calls = self.m2m_blit_calls.saturating_add(1);
        let stride = fb_stride as usize;
        let (chunks, _) = pixels_be.as_chunks::<2>();
        for (i, &[hi, lo]) in chunks.iter().enumerate() {
            let idx = (origin.y as usize)
                .saturating_mul(stride)
                .saturating_add((origin.x as usize).saturating_add(i));
            if let Some(slot) = fb.get_mut(idx) {
                *slot = u16::from_be_bytes([hi, lo]);
            }
        }
        Ok(())
    }

    fn blend_a4_glyph(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        rgb565: u16,
        alpha: u8,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        self.a4_glyph_calls = self.a4_glyph_calls.saturating_add(1);
        let _ = (fb, fb_stride, origin, glyph, rgb565, alpha, clip);
        Ok(())
    }
}

#[test]
fn test_stm32_dma2d_r2m_m2m_blend_and_dirty_rect() {
    let mut fb_mem = vec![0u16; 160 * 120];
    let mut renderer = Dma2dFramebuffer::new(&mut fb_mem, 160, 120, MockDma2dOps::new());

    let state = ();
    let root = Column::new().padding(Edges::all(8)).gap(6.px()).children((
        Label::new("STM32 DMA2D"),
        Button::<(), ()>::new("Run"),
        Container::empty()
            .size(60.px(), 20.px())
            .bg(Color::rgba(37, 99, 235, 140)),
    ));

    let mut app = App::new(root, Theme::dark());
    assert!(app.render(&state, &mut renderer).is_ok());

    assert!(renderer.ops().r2m_calls > 0);
    // Translucent `Container` (`Color::rgba(..., 140)`) now dispatches directly to hardware DMA2D M2M_BLEND
    assert_eq!(renderer.ops().m2m_blend_calls, 1);
    assert!(!renderer.dirty_rect().is_empty());

    // Explicitly test the M2M_BLEND translucent rectangle path
    renderer.clear_dirty();
    assert!(
        renderer
            .fill_rect_alpha(Rect::new(10, 10, 20, 15), Color::rgba(255, 0, 0, 128))
            .is_ok()
    );
    assert_eq!(renderer.ops().m2m_blend_calls, 2);
    assert_eq!(renderer.dirty_rect(), Rect::new(10, 10, 20, 15));

    // Verify hardware RGB565 row blit & A4 glyph acceleration hooks
    renderer.clear_dirty();
    let red_be = Rgb565::from_rgb8(255, 0, 0).0.to_be_bytes();
    let row_be = [red_be[0], red_be[1], red_be[0], red_be[1]];
    assert!(renderer.blit_rgb565_row(Point::new(4, 5), &row_be).is_ok());
    assert_eq!(renderer.ops().m2m_blit_calls, 1);
    assert_eq!(renderer.dirty_rect(), Rect::new(4, 5, 2, 1));

    let glyph = GrayscaleGlyph {
        width: 2,
        height: 2,
        advance_x: 3,
        offset_x: 0,
        offset_y: 0,
        data: &[0xFF, 0xFF],
    };
    assert!(
        renderer
            .draw_grayscale_glyph_clipped(
                Point::new(8, 8),
                glyph,
                Color::WHITE,
                Rect::new(0, 0, 160, 120)
            )
            .is_ok()
    );
    assert_eq!(renderer.ops().a4_glyph_calls, 1);
}
