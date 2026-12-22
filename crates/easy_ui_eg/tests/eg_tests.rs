//! `easy_ui_eg` integration tests: verify full Easy UI rendering via `embedded-graphics-core` `DrawTarget` (Rgb565 / BinaryColor).

#![forbid(unsafe_code)]

use core::convert::Infallible;

use easy_ui_core::prelude::*;
use easy_ui_eg::EmbeddedGraphicsRenderer;
use embedded_graphics_core::Pixel;
use embedded_graphics_core::draw_target::DrawTarget;
use embedded_graphics_core::geometry::{OriginDimensions, Point as EgPoint, Size as EgSize};
use embedded_graphics_core::pixelcolor::{BinaryColor, Rgb565};

struct MockDrawTarget<C> {
    width: u32,
    height: u32,
    pixels: Vec<C>,
    fill_calls: usize,
}

impl<C: Copy> MockDrawTarget<C> {
    fn new(width: u32, height: u32, init: C) -> Self {
        Self {
            width,
            height,
            pixels: vec![init; (width as usize).saturating_mul(height as usize)],
            fill_calls: 0,
        }
    }
}

impl<C> OriginDimensions for MockDrawTarget<C> {
    fn size(&self) -> EgSize {
        EgSize::new(self.width, self.height)
    }
}

impl<C: embedded_graphics_core::pixelcolor::PixelColor> DrawTarget for MockDrawTarget<C> {
    type Color = C;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(EgPoint { x, y }, color) in pixels {
            if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
                let idx = (y as usize)
                    .saturating_mul(self.width as usize)
                    .saturating_add(x as usize);
                if let Some(slot) = self.pixels.get_mut(idx) {
                    *slot = color;
                }
            }
        }
        Ok(())
    }

    fn fill_solid(
        &mut self,
        area: &embedded_graphics_core::primitives::Rectangle,
        color: Self::Color,
    ) -> Result<(), Self::Error> {
        self.fill_calls = self.fill_calls.saturating_add(1);
        for y in area.top_left.y..area.top_left.y.saturating_add(area.size.height as i32) {
            for x in area.top_left.x..area.top_left.x.saturating_add(area.size.width as i32) {
                if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
                    let idx = (y as usize)
                        .saturating_mul(self.width as usize)
                        .saturating_add(x as usize);
                    if let Some(slot) = self.pixels.get_mut(idx) {
                        *slot = color;
                    }
                }
            }
        }
        Ok(())
    }
}

#[test]
fn test_eg_rgb565_and_binary_color_render() {
    let state = ();
    let root = Column::new().padding(Edges::all(6)).gap(6.px()).children((
        Label::new("Easy UI on embedded-graphics").ellipsis(),
        Button::<(), ()>::new("OK"),
        RingGauge::new(|_: &()| 75, 100).size(40.px(), 40.px()),
    ));

    let mut app = App::new(root, Theme::light());

    // 1. Verify Rgb565 color display rendering
    let mut rgb_target = MockDrawTarget::new(160, 120, Rgb565::new(0, 0, 0));
    {
        let mut renderer =
            EmbeddedGraphicsRenderer::new(&mut rgb_target).with_blend_bg(Color::WHITE);
        assert!(app.render(&state, &mut renderer).is_ok());
    }
    assert!(rgb_target.fill_calls > 0);
    assert!(rgb_target.pixels.iter().any(|&p| p != Rgb565::new(0, 0, 0)));

    // 2. Verify BinaryColor monochrome OLED rendering
    let mut mono_target = MockDrawTarget::new(128, 64, BinaryColor::Off);
    app.set_theme(Theme::mono());
    {
        let mut renderer = EmbeddedGraphicsRenderer::new(&mut mono_target);
        assert!(app.render(&state, &mut renderer).is_ok());
    }
    assert!(mono_target.pixels.contains(&BinaryColor::On));
}
