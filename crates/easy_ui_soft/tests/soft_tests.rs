//! Integration tests for `easy_ui_soft` full-screen and strip framebuffers.

#![forbid(unsafe_code)]

use easy_ui_core::prelude::*;
use easy_ui_soft::{
    BandFlusher, MonoPageFramebuffer, Rgb32Framebuffer, Rgb565Framebuffer,
    Rgb565StripFramebuffer, render_rgb565_ping_pong_dirty, render_rgb565_strips,
};

#[test]
fn test_strip_framebuffer_matches_full_framebuffer_pixel_for_pixel() {
    let w = 64u32;
    let h = 48u32;
    let strip_h = 16u32;

    let build_ui = || {
        Column::new()
            .padding(Edges::all(4))
            .gap(4.px())
            .children((
                Label::new("Strip"),
                Button::<(), ()>::new("OK"),
                ProgressBar::new(|_: &()| 60u32, 100),
            ))
    };

    let mut full_buf = vec![0u16; (w * h) as usize];
    let mut app_full = App::new(build_ui(), Theme::dark());
    let mut fb_full = Rgb565Framebuffer::new(&mut full_buf, w, h);
    let Ok(()) = app_full.render(&(), &mut fb_full);

    let mut reconstructed = vec![0u16; (w * h) as usize];
    let mut strip_buf = vec![0u16; (w * strip_h) as usize];
    let mut app_strip = App::new(build_ui(), Theme::dark());
    let mut bands = 0u32;

    let Ok(()) = render_rgb565_strips(
        &mut app_strip,
        &(),
        &mut strip_buf,
        w,
        h,
        strip_h,
        |rect, pixels| -> Result<(), core::convert::Infallible> {
            bands += 1;
            let start = (rect.top() as usize) * (w as usize);
            let end = start + pixels.len();
            if let Some(dst) = reconstructed.get_mut(start..end) {
                dst.copy_from_slice(pixels);
            }
            Ok(())
        },
    );

    assert_eq!(bands, 3);
    assert_eq!(reconstructed, full_buf);

    // Verify set_band & dirty_rect on standalone Rgb565StripFramebuffer
    let mut sfb = Rgb565StripFramebuffer::new(&mut strip_buf, w, h, 0, strip_h);
    sfb.set_band(16, strip_h);
    let Ok(()) = sfb.draw_pixel(Point::new(5, 20), Color::WHITE);
    assert_eq!(sfb.dirty_rect(), Rect::new(5, 20, 1, 1));
}

#[test]
fn test_rgb565_and_rgb32_blit_row_alpha_and_clipped_glyph() {
    // 1. RGB565 LE & BE blit_rgb565_row
    let red = Rgb565::from_rgb8(255, 0, 0).0;
    let green = Rgb565::from_rgb8(0, 255, 0).0;
    let row_be = [
        red.to_be_bytes()[0],
        red.to_be_bytes()[1],
        green.to_be_bytes()[0],
        green.to_be_bytes()[1],
    ];
    let mut le_buf = vec![0u16; 16 * 8];
    let mut fb_le = Rgb565Framebuffer::new(&mut le_buf, 16, 8);
    let Ok(()) = fb_le.blit_rgb565_row(Point::new(2, 3), &row_be);
    assert_eq!(fb_le.dirty_rect(), Rect::new(2, 3, 2, 1));
    assert_eq!(le_buf.get(3 * 16 + 2).copied(), Some(red));
    assert_eq!(le_buf.get(3 * 16 + 3).copied(), Some(green));

    let mut be_buf = vec![0u16; 16 * 8];
    let mut fb_be = Rgb565Framebuffer::new_be(&mut be_buf, 16, 8);
    let Ok(()) = fb_be.blit_rgb565_row(Point::new(2, 3), &row_be);
    assert_eq!(be_buf.get(3 * 16 + 2).copied(), Some(red.swap_bytes()));
    assert_eq!(be_buf.get(3 * 16 + 3).copied(), Some(green.swap_bytes()));

    // 2. Top-clipped 4-bit grayscale glyph with odd width (tests O(1) top-row skip + odd-nibble alignment)
    let glyph_data = [0x00, 0x0F, 0xF0, 0xFF, 0xF0]; // 3x3 = 9 pixels: row0=(0,0,0), row1=(F,F,0), row2=(F,F,F)
    let glyph = GrayscaleGlyph {
        width: 3,
        height: 3,
        advance_x: 4,
        offset_x: 0,
        offset_y: 0,
        data: &glyph_data,
    };
    let mut glyph_buf = vec![0u16; 16 * 8];
    let mut gfb = Rgb565Framebuffer::new(&mut glyph_buf, 16, 8);
    let Ok(()) = gfb.draw_grayscale_glyph_clipped(
        Point::new(4, 1),
        glyph,
        Color::WHITE,
        Rect::new(0, 2, 16, 6), // clips row 0 (y=1), keeps row 1 (y=2) and row 2 (y=3)
    );
    assert_eq!(glyph_buf.get(16 + 4).copied(), Some(0)); // row 0 clipped
    assert_eq!(glyph_buf.get(2 * 16 + 4).copied(), Some(0xFFFF)); // (0,1) = F
    assert_eq!(glyph_buf.get(2 * 16 + 5).copied(), Some(0xFFFF)); // (1,1) = F
    assert_eq!(glyph_buf.get(2 * 16 + 6).copied(), Some(0)); // (2,1) = 0
    assert_eq!(glyph_buf.get(3 * 16 + 4).copied(), Some(0xFFFF)); // (0,2) = F

    // 3. Rgb32Framebuffer alpha fill + blit_rgb565_row + text
    let mut buf32 = vec![0u32; 32 * 16];
    {
        let mut fb32 = Rgb32Framebuffer::new(&mut buf32, 32, 16);
        let Ok(()) = fb32.fill_rect_alpha(Rect::new(0, 0, 10, 10), Color::rgba(255, 0, 0, 128));
        assert_eq!(fb32.dirty_rect(), Rect::new(0, 0, 10, 10));
        let Ok(()) = fb32.blit_rgb565_row(Point::new(0, 12), &row_be);
        let Ok(()) = fb32.draw_text_clipped(
            Point::new(12, 2),
            "Hi",
            FontId::SMALL,
            Color::WHITE,
            Rect::new(0, 0, 32, 16),
        );
    }
    assert!(buf32.first().copied().unwrap_or(0) > 0);
    assert_eq!(buf32.get(12 * 32).copied(), Some(Color::rgb(255, 0, 0).to_u32_rgb()));
}

#[test]
fn test_mono_page_framebuffer_ssd1306_layout_and_dirty_mask() {
    let mut mem = [0u8; 128 * 8]; // 128x64 OLED = 1024 B
    let mut fb = MonoPageFramebuffer::new(&mut mem, 128, 64);
    assert_eq!(fb.page_count(), 8);
    assert_eq!(fb.dirty_pages_mask(), 0);

    // Pixel (10, 11) -> page 1 (rows 8..15), bit 3 (1 << 3 = 0x08)
    let Ok(()) = fb.draw_pixel(Point::new(10, 11), Color::WHITE);
    assert_eq!(fb.dirty_pages_mask(), 1 << 1);
    assert_eq!(fb.dirty_rect(), Rect::new(10, 11, 1, 1));
    assert_eq!(fb.page_slice(1).and_then(|s| s.get(10)).copied(), Some(0x08));

    // Fill spanning pages 2 (y=20..23 -> bits 4..7 = 0xF0), 3 (y=24..31 -> 0xFF), 4 (y=32..33 -> bits 0..1 = 0x03)
    fb.clear_dirty();
    let Ok(()) = fb.fill_rect(Rect::new(5, 20, 4, 14), Color::WHITE);
    assert_eq!(fb.dirty_pages_mask(), (1 << 2) | (1 << 3) | (1 << 4));
    assert_eq!(fb.page_slice(2).and_then(|s| s.get(5)).copied(), Some(0xF0));
    assert_eq!(fb.page_slice(3).and_then(|s| s.get(5)).copied(), Some(0xFF));
    assert_eq!(fb.page_slice(4).and_then(|s| s.get(5)).copied(), Some(0x03));
}

#[test]
fn test_ping_pong_dirty_band_flusher_vsync_and_disjoint_skip() {
    struct MockFlusher {
        vsyncs: u32,
        starts: u32,
        waits: u32,
        in_flight: bool,
        flushed_bands: Vec<Rect>,
        screen: Vec<u16>,
        width: usize,
    }
    impl BandFlusher for MockFlusher {
        type Error = core::convert::Infallible;
        fn wait_vsync(&mut self) -> Result<(), Self::Error> {
            self.vsyncs += 1;
            Ok(())
        }
        fn start_band(&mut self, rect: Rect, pixels: &[u16]) -> Result<(), Self::Error> {
            assert!(!self.in_flight, "previous DMA must finish before next start");
            self.in_flight = true;
            self.starts += 1;
            self.flushed_bands.push(rect);
            let start = (rect.top() as usize) * self.width;
            let end = start + pixels.len();
            if let Some(dst) = self.screen.get_mut(start..end) {
                dst.copy_from_slice(pixels);
            }
            Ok(())
        }
        fn wait_done(&mut self) -> Result<(), Self::Error> {
            assert!(self.in_flight);
            self.in_flight = false;
            self.waits += 1;
            Ok(())
        }
    }

    let w = 64u32;
    let h = 64u32;
    let strip_h = 16u32; // 4 bands: 0..16, 16..32, 32..48, 48..64
    let mut app = App::new(
        Column::new().padding(Edges::all(4)).children((Label::new("PingPong"),)),
        Theme::dark(),
    );
    // Clear initial full-dirty state with an initial render, then mark ONLY top & bottom bands dirty
    let mut init_fb = vec![0u16; (w * h) as usize];
    let mut full = Rgb565Framebuffer::new(&mut init_fb, w, h);
    let Ok(()) = app.render::<(), (), _>(&(), &mut full);
    assert!(!app.is_dirty());
    app.invalidate_rect(Rect::new(0, 2, 30, 8));
    app.invalidate_rect(Rect::new(0, 50, 30, 10));

    let mut buf_a = vec![0u16; (w * strip_h) as usize];
    let mut buf_b = vec![0u16; (w * strip_h) as usize];
    let mut flusher = MockFlusher {
        vsyncs: 0,
        starts: 0,
        waits: 0,
        in_flight: false,
        flushed_bands: Vec::new(),
        screen: vec![0u16; (w * h) as usize],
        width: w as usize,
    };

    let Ok(flushed) = render_rgb565_ping_pong_dirty::<_, _, (), (), _>(&mut app, &(), &mut buf_a, &mut buf_b, w, h, strip_h, &mut flusher);
    assert_eq!(flushed, 2);
    assert_eq!(flusher.vsyncs, 1);
    assert_eq!(flusher.starts, 2);
    assert_eq!(flusher.waits, 2);
    assert!(!flusher.in_flight);
    assert_eq!(
        flusher.flushed_bands,
        vec![Rect::new(0, 0, 64, 16), Rect::new(0, 48, 64, 16)]
    );
    assert!(!app.is_dirty());
}
