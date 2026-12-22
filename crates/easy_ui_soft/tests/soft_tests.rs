//! Integration tests for `easy_ui_soft` full-screen and strip framebuffers.

#![forbid(unsafe_code)]

use easy_ui_core::prelude::*;
use easy_ui_soft::{Rgb565Framebuffer, Rgb565StripFramebuffer, render_rgb565_strips};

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
