//! Zero-allocation display rotation (`Rotation` + `RotatedRenderer`) for 0 / 90 / 180 / 270 degree panels.

use crate::color::{Color, Rgb565};
use crate::geometry::{Point, Rect, Size};
use crate::render::Renderer;

/// Clockwise screen rotation applied between logical UI coordinates and physical display pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rotation {
    /// No rotation (0 degrees).
    #[default]
    Deg0,
    /// 90 degrees clockwise (swaps width and height).
    Deg90,
    /// 180 degrees (upside down).
    Deg180,
    /// 270 degrees clockwise / 90 degrees counter-clockwise (swaps width and height).
    Deg270,
}

impl Rotation {
    /// Returns the logical UI viewport size for a panel of `physical` dimensions.
    #[must_use]
    #[inline]
    pub const fn logical_size(self, physical: Size) -> Size {
        match self {
            Self::Deg0 | Self::Deg180 => physical,
            Self::Deg90 | Self::Deg270 => Size::new(physical.height, physical.width),
        }
    }

    /// Transforms a logical UI point into physical display coordinates.
    #[must_use]
    #[inline]
    pub const fn logical_to_physical(self, pt: Point, physical: Size) -> Point {
        let pw = physical.width as i32;
        let ph = physical.height as i32;
        match self {
            Self::Deg0 => pt,
            Self::Deg90 => Point::new(pw.saturating_sub(1).saturating_sub(pt.y), pt.x),
            Self::Deg180 => Point::new(
                pw.saturating_sub(1).saturating_sub(pt.x),
                ph.saturating_sub(1).saturating_sub(pt.y),
            ),
            Self::Deg270 => Point::new(pt.y, ph.saturating_sub(1).saturating_sub(pt.x)),
        }
    }

    /// Transforms a physical panel/touch coordinate into logical UI coordinates (exact inverse of [`Self::logical_to_physical`]).
    #[must_use]
    #[inline]
    pub const fn physical_to_logical(self, pt: Point, physical: Size) -> Point {
        let pw = physical.width as i32;
        let ph = physical.height as i32;
        match self {
            Self::Deg0 => pt,
            Self::Deg90 => Point::new(pt.y, pw.saturating_sub(1).saturating_sub(pt.x)),
            Self::Deg180 => Point::new(
                pw.saturating_sub(1).saturating_sub(pt.x),
                ph.saturating_sub(1).saturating_sub(pt.y),
            ),
            Self::Deg270 => Point::new(ph.saturating_sub(1).saturating_sub(pt.y), pt.x),
        }
    }

    /// Transforms a logical UI rectangle into physical display coordinates (keeps rect fills accelerated).
    #[must_use]
    #[inline]
    pub const fn logical_rect_to_physical(self, rect: Rect, physical: Size) -> Rect {
        if rect.is_empty() {
            return Rect::ZERO;
        }
        let pw = physical.width as i32;
        let ph = physical.height as i32;
        match self {
            Self::Deg0 => rect,
            Self::Deg90 => Rect::new(
                pw.saturating_sub(rect.bottom()),
                rect.left(),
                rect.size.height,
                rect.size.width,
            ),
            Self::Deg180 => Rect::new(
                pw.saturating_sub(rect.right()),
                ph.saturating_sub(rect.bottom()),
                rect.size.width,
                rect.size.height,
            ),
            Self::Deg270 => Rect::new(
                rect.top(),
                ph.saturating_sub(rect.right()),
                rect.size.height,
                rect.size.width,
            ),
        }
    }

    /// Transforms a physical display rectangle into logical UI coordinates.
    #[must_use]
    #[inline]
    pub const fn physical_rect_to_logical(self, rect: Rect, physical: Size) -> Rect {
        if rect.is_empty() {
            return Rect::ZERO;
        }
        let pw = physical.width as i32;
        let ph = physical.height as i32;
        match self {
            Self::Deg0 => rect,
            Self::Deg90 => Rect::new(
                rect.top(),
                pw.saturating_sub(rect.right()),
                rect.size.height,
                rect.size.width,
            ),
            Self::Deg180 => Rect::new(
                pw.saturating_sub(rect.right()),
                ph.saturating_sub(rect.bottom()),
                rect.size.width,
                rect.size.height,
            ),
            Self::Deg270 => Rect::new(
                ph.saturating_sub(rect.bottom()),
                rect.left(),
                rect.size.height,
                rect.size.width,
            ),
        }
    }
}

/// Zero-allocation `Renderer` wrapper that applies 0 / 90 / 180 / 270 degree rotation transparently.
///
/// Solid and alpha-blended rectangles are transformed as rectangles so `fill_rect` / `fill_rect_alpha`
/// stay fully hardware/DMA2D/row-fill accelerated in every orientation.
pub struct RotatedRenderer<'a, R> {
    inner: &'a mut R,
    rotation: Rotation,
    physical_size: Size,
}

impl<'a, R: Renderer> RotatedRenderer<'a, R> {
    /// Wraps an existing `Renderer` with the specified clockwise [`Rotation`].
    #[must_use]
    pub fn new(inner: &'a mut R, rotation: Rotation) -> Self {
        let physical_size = inner.viewport();
        Self {
            inner,
            rotation,
            physical_size,
        }
    }

    /// Returns the active [`Rotation`].
    #[must_use]
    pub const fn rotation(&self) -> Rotation {
        self.rotation
    }

    /// Maps a physical touch coordinate to the rotated logical UI coordinate space.
    #[must_use]
    pub const fn map_touch_point(&self, physical_pt: Point) -> Point {
        self.rotation
            .physical_to_logical(physical_pt, self.physical_size)
    }

    /// Returns a shared reference to the inner renderer.
    #[must_use]
    pub fn inner(&self) -> &R {
        self.inner
    }

    /// Returns a mutable reference to the inner renderer.
    pub fn inner_mut(&mut self) -> &mut R {
        self.inner
    }
}

impl<R: Renderer> Renderer for RotatedRenderer<'_, R> {
    type Error = R::Error;

    #[inline]
    fn viewport(&self) -> Size {
        self.rotation.logical_size(self.physical_size)
    }

    #[inline]
    fn clip_bounds(&self) -> Rect {
        self.rotation
            .physical_rect_to_logical(self.inner.clip_bounds(), self.physical_size)
    }

    #[inline]
    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        let phys = self.rotation.logical_to_physical(pos, self.physical_size);
        self.inner.draw_pixel(phys, color)
    }

    #[inline]
    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        let phys = self.rotation.logical_to_physical(pos, self.physical_size);
        self.inner.blend_pixel(phys, color, alpha)
    }

    #[inline]
    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let phys = self
            .rotation
            .logical_rect_to_physical(rect, self.physical_size);
        self.inner.fill_rect(phys, color)
    }

    #[inline]
    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let phys = self
            .rotation
            .logical_rect_to_physical(rect, self.physical_size);
        self.inner.fill_rect_alpha(phys, color)
    }

    fn blit_rgb565_row(&mut self, origin: Point, pixels_be: &[u8]) -> Result<(), Self::Error> {
        if self.rotation == Rotation::Deg0 {
            return self.inner.blit_rgb565_row(origin, pixels_be);
        }
        let mut x = origin.x;
        let (chunks, _) = pixels_be.as_chunks::<2>();
        for &[hi, lo] in chunks {
            let color = Color::from_rgb565(Rgb565(u16::from_be_bytes([hi, lo])));
            let phys = self
                .rotation
                .logical_to_physical(Point::new(x, origin.y), self.physical_size);
            self.inner.draw_pixel(phys, color)?;
            x = x.saturating_add(1);
        }
        Ok(())
    }
}
