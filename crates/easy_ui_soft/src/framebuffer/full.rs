//! Full-screen framebuffer renderers (`Rgb32Framebuffer` and `Rgb565Framebuffer`) with pixel-level dirty-rect tracking.

use core::convert::Infallible;

use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::Renderer;

/// 32-bit `0x00RRGGBB` framebuffer renderer (directly compatible with desktop `softbuffer` and 32-bit LCD framebuffers, with built-in pixel-level dirty-rect tracking).
pub struct Rgb32Framebuffer<'a> {
    buffer: &'a mut [u32],
    size: Size,
    dirty_rect: Rect,
}

impl<'a> Rgb32Framebuffer<'a> {
    /// Binds an external pixel buffer (zero-copy).
    #[must_use]
    pub fn new(buffer: &'a mut [u32], width: u32, height: u32) -> Self {
        Self {
            buffer,
            size: Size::new(width, height),
            dirty_rect: Rect::ZERO,
        }
    }

    /// Returns the minimal bounding box of pixels modified since the last clear (for partial screen refresh).
    #[must_use]
    pub const fn dirty_rect(&self) -> Rect {
        self.dirty_rect
    }

    /// Clears the dirty-rect tracking state.
    pub fn clear_dirty(&mut self) {
        self.dirty_rect = Rect::ZERO;
    }
}

impl Renderer for Rgb32Framebuffer<'_> {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.size
    }

    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        if pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return Ok(());
        }
        let idx = (y as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize);
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let next = color.to_u32_rgb();
            if *pixel != next {
                *pixel = next;
                self.dirty_rect = self.dirty_rect.union(Rect::new(pos.x, pos.y, 1, 1));
            }
        }
        Ok(())
    }

    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha == 0 || pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        if alpha == 255 {
            return self.draw_pixel(pos, color);
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return Ok(());
        }
        let idx = (y as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize);
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let bg = Color::from_u32_rgb(*pixel);
            let next = Color::blend(bg, color, alpha).to_u32_rgb();
            if *pixel != next {
                *pixel = next;
                self.dirty_rect = self.dirty_rect.union(Rect::new(pos.x, pos.y, 1, 1));
            }
        }
        Ok(())
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let clipped = rect.intersect(bounds);
        if clipped.is_empty() {
            return Ok(());
        }
        let raw = color.to_u32_rgb();
        let stride = self.size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        for y in clipped.top()..clipped.bottom() {
            let row_start = (y as usize).saturating_mul(stride);
            let start = row_start.saturating_add(x0);
            let end = row_start.saturating_add(x1);
            if let Some(row) = self.buffer.get_mut(start..end) {
                row.fill(raw);
            }
        }
        self.dirty_rect = self.dirty_rect.union(clipped);
        Ok(())
    }
}

/// 16-bit RGB565 framebuffer renderer (directly compatible with mainstream MCU SPI/RGB LCD DMA buffers, with built-in pixel-level dirty-rect tracking).
pub struct Rgb565Framebuffer<'a> {
    buffer: &'a mut [u16],
    size: Size,
    dirty_rect: Rect,
}

impl<'a> Rgb565Framebuffer<'a> {
    /// Binds an external RGB565 pixel buffer (zero-copy).
    #[must_use]
    pub fn new(buffer: &'a mut [u16], width: u32, height: u32) -> Self {
        Self {
            buffer,
            size: Size::new(width, height),
            dirty_rect: Rect::ZERO,
        }
    }

    /// Returns the minimal bounding box of pixels modified since the last clear (for SPI/DMA partial refresh).
    #[must_use]
    pub const fn dirty_rect(&self) -> Rect {
        self.dirty_rect
    }

    /// Clears the dirty-rect tracking state.
    pub fn clear_dirty(&mut self) {
        self.dirty_rect = Rect::ZERO;
    }
}

impl Renderer for Rgb565Framebuffer<'_> {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.size
    }

    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        if pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return Ok(());
        }
        let idx = (y as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize);
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let next = color.to_rgb565().0;
            if *pixel != next {
                *pixel = next;
                self.dirty_rect = self.dirty_rect.union(Rect::new(pos.x, pos.y, 1, 1));
            }
        }
        Ok(())
    }

    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha == 0 || pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        if alpha == 255 {
            return self.draw_pixel(pos, color);
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return Ok(());
        }
        let idx = (y as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize);
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let bg = Rgb565(*pixel);
            let next = Rgb565::blend(bg, color.to_rgb565(), alpha).0;
            if *pixel != next {
                *pixel = next;
                self.dirty_rect = self.dirty_rect.union(Rect::new(pos.x, pos.y, 1, 1));
            }
        }
        Ok(())
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let clipped = rect.intersect(bounds);
        if clipped.is_empty() {
            return Ok(());
        }
        // Convert once outside the loop for zero per-pixel conversion overhead during fill
        let raw = color.to_rgb565().0;
        let stride = self.size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        for y in clipped.top()..clipped.bottom() {
            let row_start = (y as usize).saturating_mul(stride);
            let start = row_start.saturating_add(x0);
            let end = row_start.saturating_add(x1);
            if let Some(row) = self.buffer.get_mut(start..end) {
                row.fill(raw);
            }
        }
        self.dirty_rect = self.dirty_rect.union(clipped);
        Ok(())
    }
}
