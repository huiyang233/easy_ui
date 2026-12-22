//! STM32 DMA2D hardware operation trait and RGB565 framebuffer renderer implementation.

use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::Renderer;

/// STM32 DMA2D hardware 2D acceleration primitive abstraction (implemented by HAL layers to keep the UI layer `0 unsafe`).
pub trait Dma2dOps {
    /// Hardware error type.
    type Error;

    /// DMA2D **R2M (Register-to-Memory)** hardware solid rectangle fill (RGB565).
    ///
    /// - `fb`: Target RGB565 framebuffer slice
    /// - `fb_stride`: Framebuffer stride in pixels per row (display width)
    /// - `rect`: Target rectangle clipped to the viewport
    /// - `rgb565`: 16-bit fill color
    fn fill_rect_r2m(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
    ) -> Result<(), Self::Error>;

    /// DMA2D **M2M_BLEND** hardware translucent rectangle blending (RGB565 + global alpha `0..=255`).
    ///
    /// Falls back to the default software implementation if no hardware blending channel is configured.
    fn blend_rect_m2m(
        &mut self,
        fb: &mut [u16],
        fb_stride: u32,
        rect: Rect,
        rgb565: u16,
        alpha: u8,
    ) -> Result<(), Self::Error> {
        let fg = Rgb565(rgb565);
        let stride = fb_stride as usize;
        for y in rect.top()..rect.bottom() {
            let row_base = (y as usize).saturating_mul(stride);
            for x in rect.left()..rect.right() {
                let idx = row_base.saturating_add(x as usize);
                if let Some(slot) = fb.get_mut(idx) {
                    *slot = Rgb565::blend(Rgb565(*slot), fg, alpha).0;
                }
            }
        }
        Ok(())
    }
}

/// STM32 DMA2D hardware-accelerated RGB565 framebuffer renderer (with built-in dirty-rect bounding box tracking).
pub struct Dma2dFramebuffer<'a, Ops> {
    buffer: &'a mut [u16],
    size: Size,
    ops: Ops,
    dirty_rect: Rect,
}

impl<'a, Ops> Dma2dFramebuffer<'a, Ops> {
    /// Creates a DMA2D hardware-accelerated renderer (zero-copy binding to external LTDC/RGB565 video memory).
    #[must_use]
    pub fn new(buffer: &'a mut [u16], width: u32, height: u32, ops: Ops) -> Self {
        Self {
            buffer,
            size: Size::new(width, height),
            ops,
            dirty_rect: Rect::ZERO,
        }
    }

    /// Returns a shared reference to the hardware abstraction instance.
    #[must_use]
    pub const fn ops(&self) -> &Ops {
        &self.ops
    }

    /// Returns a mutable reference to the hardware abstraction instance.
    pub fn ops_mut(&mut self) -> &mut Ops {
        &mut self.ops
    }

    /// Returns the minimal dirty-rect bounding box modified since the last clear.
    #[must_use]
    pub const fn dirty_rect(&self) -> Rect {
        self.dirty_rect
    }

    /// Clears the dirty-rect tracking state.
    pub fn clear_dirty(&mut self) {
        self.dirty_rect = Rect::ZERO;
    }
}

impl<Ops: Dma2dOps> Renderer for Dma2dFramebuffer<'_, Ops> {
    type Error = Ops::Error;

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
        self.ops
            .fill_rect_r2m(self.buffer, self.size.width, clipped, color.to_rgb565().0)?;
        self.dirty_rect = self.dirty_rect.union(clipped);
        Ok(())
    }

    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let a = color.alpha();
        if a == 0 {
            return Ok(());
        }
        if a == 255 {
            return self.fill_rect(rect, color);
        }
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let clipped = rect.intersect(bounds);
        if clipped.is_empty() {
            return Ok(());
        }
        self.ops.blend_rect_m2m(
            self.buffer,
            self.size.width,
            clipped,
            color.to_rgb565().0,
            a,
        )?;
        self.dirty_rect = self.dirty_rect.union(clipped);
        Ok(())
    }
}
