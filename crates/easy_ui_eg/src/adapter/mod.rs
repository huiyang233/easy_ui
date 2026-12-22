//! `embedded-graphics-core` color conversion and `Renderer` adapter implementation.

use easy_ui_core::color::{Color, Mono};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::Renderer;
use embedded_graphics_core::Pixel;
use embedded_graphics_core::draw_target::DrawTarget;
use embedded_graphics_core::geometry::{Point as EgPoint, Size as EgSize};
use embedded_graphics_core::pixelcolor::{
    Bgr565, Bgr888, BinaryColor, Gray8, PixelColor, Rgb565, Rgb888,
};
use embedded_graphics_core::primitives::Rectangle;

/// Trait for converting `easy_ui_core::Color` into a concrete `embedded-graphics` pixel color type.
pub trait EgColorConvert: PixelColor {
    /// Converts from unified RGBA8 [`Color`] to the target `PixelColor`.
    #[must_use]
    fn from_easy_color(color: Color) -> Self;
}

impl EgColorConvert for Rgb565 {
    #[inline]
    fn from_easy_color(color: Color) -> Self {
        Self::new(color.r >> 3, color.g >> 2, color.b >> 3)
    }
}

impl EgColorConvert for Bgr565 {
    #[inline]
    fn from_easy_color(color: Color) -> Self {
        Self::new(color.r >> 3, color.g >> 2, color.b >> 3)
    }
}

impl EgColorConvert for Rgb888 {
    #[inline]
    fn from_easy_color(color: Color) -> Self {
        Self::new(color.r, color.g, color.b)
    }
}

impl EgColorConvert for Bgr888 {
    #[inline]
    fn from_easy_color(color: Color) -> Self {
        Self::new(color.r, color.g, color.b)
    }
}

impl EgColorConvert for BinaryColor {
    #[inline]
    fn from_easy_color(color: Color) -> Self {
        match color.to_mono() {
            Mono::On => Self::On,
            Mono::Off => Self::Off,
        }
    }
}

impl EgColorConvert for Gray8 {
    #[inline]
    fn from_easy_color(color: Color) -> Self {
        let luma = ((u16::from(color.r) * 77 + u16::from(color.g) * 150 + u16::from(color.b) * 29)
            >> 8) as u8;
        Self::new(luma)
    }
}

/// Wraps any `embedded_graphics_core::draw_target::DrawTarget` as an `easy_ui_core::Renderer`.
pub struct EmbeddedGraphicsRenderer<'a, D> {
    target: &'a mut D,
    blend_bg: Color,
}

impl<'a, D> EmbeddedGraphicsRenderer<'a, D> {
    /// Binds an external `DrawTarget` (zero-copy); `blend_bg` approximates the background color for anti-aliased blending on displays without readback.
    #[must_use]
    pub fn new(target: &'a mut D) -> Self {
        Self {
            target,
            blend_bg: Color::BLACK,
        }
    }

    /// Sets the approximate background color used when blending anti-aliased pixels without framebuffer readback (e.g., `Color::WHITE` for light themes).
    #[must_use]
    pub const fn with_blend_bg(mut self, bg: Color) -> Self {
        self.blend_bg = bg;
        self
    }

    /// Returns a mutable reference to the underlying `DrawTarget`.
    pub fn target_mut(&mut self) -> &mut D {
        self.target
    }
}

impl<D> Renderer for EmbeddedGraphicsRenderer<'_, D>
where
    D: DrawTarget,
    D::Color: EgColorConvert,
{
    type Error = D::Error;

    fn viewport(&self) -> Size {
        let bb = self.target.bounding_box();
        Size::new(bb.size.width, bb.size.height)
    }

    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        let eg_color = D::Color::from_easy_color(color);
        self.target
            .draw_iter(core::iter::once(Pixel(EgPoint::new(pos.x, pos.y), eg_color)))
    }

    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha == 0 {
            return Ok(());
        }
        if alpha == 255 {
            return self.draw_pixel(pos, color);
        }
        let mixed = Color::blend(self.blend_bg, color, alpha);
        self.draw_pixel(pos, mixed)
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        if rect.is_empty() {
            return Ok(());
        }
        let eg_rect = Rectangle::new(
            EgPoint::new(rect.left(), rect.top()),
            EgSize::new(rect.size.width, rect.size.height),
        );
        let eg_color = D::Color::from_easy_color(color);
        self.target.fill_solid(&eg_rect, eg_color)
    }
}
