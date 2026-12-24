//! Full-screen framebuffer renderers (`Rgb32Framebuffer` and `Rgb565Framebuffer`) with fast 4-scalar dirty-rect tracking.

use core::convert::Infallible;

use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::{GrayscaleGlyph, Renderer};
use easy_ui_core::style::FontId;

use super::{
    blit_grayscale_glyph_rgb32, blit_grayscale_glyph_rgb565, blit_rgb565_row_buf,
    blit_rgb565_row_rgb32, blit_text_8x8_rgb32, blit_text_8x8_rgb565, fill_u16_fast,
};

/// 32-bit `0x00RRGGBB` framebuffer renderer (directly compatible with desktop `softbuffer` and 32-bit LCD framebuffers, with built-in pixel-level dirty-rect tracking).
pub struct Rgb32Framebuffer<'a> {
    buffer: &'a mut [u32],
    size: Size,
    dirty_min_x: i32,
    dirty_min_y: i32,
    dirty_max_x: i32,
    dirty_max_y: i32,
}

impl<'a> Rgb32Framebuffer<'a> {
    /// Binds an external pixel buffer (zero-copy).
    #[must_use]
    pub fn new(buffer: &'a mut [u32], width: u32, height: u32) -> Self {
        Self {
            buffer,
            size: Size::new(width, height),
            dirty_min_x: i32::MAX,
            dirty_min_y: i32::MAX,
            dirty_max_x: i32::MIN,
            dirty_max_y: i32::MIN,
        }
    }

    #[inline]
    fn mark_dirty_rect(&mut self, rect: Rect) {
        if rect.left() < self.dirty_min_x {
            self.dirty_min_x = rect.left();
        }
        if rect.top() < self.dirty_min_y {
            self.dirty_min_y = rect.top();
        }
        if rect.right() > self.dirty_max_x {
            self.dirty_max_x = rect.right();
        }
        if rect.bottom() > self.dirty_max_y {
            self.dirty_max_y = rect.bottom();
        }
    }

    #[inline]
    fn mark_dirty_point(&mut self, x: i32, y: i32) {
        if x < self.dirty_min_x {
            self.dirty_min_x = x;
        }
        if y < self.dirty_min_y {
            self.dirty_min_y = y;
        }
        let x1 = x.saturating_add(1);
        let y1 = y.saturating_add(1);
        if x1 > self.dirty_max_x {
            self.dirty_max_x = x1;
        }
        if y1 > self.dirty_max_y {
            self.dirty_max_y = y1;
        }
    }

    /// Returns the minimal bounding box of pixels modified since the last clear (for partial screen refresh).
    #[must_use]
    pub const fn dirty_rect(&self) -> Rect {
        if self.dirty_min_x >= self.dirty_max_x || self.dirty_min_y >= self.dirty_max_y {
            Rect::ZERO
        } else {
            Rect::new(
                self.dirty_min_x,
                self.dirty_min_y,
                self.dirty_max_x.saturating_sub(self.dirty_min_x) as u32,
                self.dirty_max_y.saturating_sub(self.dirty_min_y) as u32,
            )
        }
    }

    /// Clears the dirty-rect tracking state.
    pub fn clear_dirty(&mut self) {
        self.dirty_min_x = i32::MAX;
        self.dirty_min_y = i32::MAX;
        self.dirty_max_x = i32::MIN;
        self.dirty_max_y = i32::MIN;
    }
}

impl Renderer for Rgb32Framebuffer<'_> {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.size
    }

    #[inline]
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
                self.mark_dirty_point(pos.x, pos.y);
            }
        }
        Ok(())
    }

    #[inline]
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
                self.mark_dirty_point(pos.x, pos.y);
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
        self.mark_dirty_rect(clipped);
        Ok(())
    }

    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let alpha = color.alpha();
        if alpha == 0 || rect.is_empty() {
            return Ok(());
        }
        if alpha == 255 {
            return self.fill_rect(rect, color);
        }
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let clipped = rect.intersect(bounds);
        if clipped.is_empty() {
            return Ok(());
        }
        let stride = self.size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        for y in clipped.top()..clipped.bottom() {
            let row_start = (y as usize).saturating_mul(stride);
            let start = row_start.saturating_add(x0);
            let end = row_start.saturating_add(x1);
            if let Some(row) = self.buffer.get_mut(start..end) {
                for px in row {
                    let bg = Color::from_u32_rgb(*px);
                    *px = Color::blend(bg, color, alpha).to_u32_rgb();
                }
            }
        }
        self.mark_dirty_rect(clipped);
        Ok(())
    }

    fn blit_rgb565_row(&mut self, origin: Point, pixels_be: &[u8]) -> Result<(), Self::Error> {
        let touched = blit_rgb565_row_rgb32(
            self.buffer,
            self.size.width as usize,
            self.size.height,
            origin,
            pixels_be,
        );
        if !touched.is_empty() {
            self.mark_dirty_rect(touched);
        }
        Ok(())
    }

    fn draw_grayscale_glyph_clipped(
        &mut self,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        let touched = blit_grayscale_glyph_rgb32(
            self.buffer,
            self.size.width as usize,
            self.size.height,
            origin,
            glyph,
            color,
            clip,
        );
        if !touched.is_empty() {
            self.mark_dirty_rect(touched);
        }
        Ok(())
    }

    fn draw_text_clipped(
        &mut self,
        origin: Point,
        text: &str,
        font: FontId,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        if let Some(touched) = blit_text_8x8_rgb32(
            self.buffer,
            self.size.width as usize,
            self.size.height,
            origin,
            text,
            font,
            color,
            clip,
        ) {
            if !touched.is_empty() {
                self.mark_dirty_rect(touched);
            }
            Ok(())
        } else {
            self.draw_text(origin, text, font, color)
        }
    }
}

/// 16-bit RGB565 framebuffer renderer (directly compatible with mainstream MCU SPI/RGB LCD DMA buffers, with built-in pixel-level dirty-rect tracking).
pub struct Rgb565Framebuffer<'a> {
    buffer: &'a mut [u16],
    size: Size,
    big_endian: bool,
    dirty_min_x: i32,
    dirty_min_y: i32,
    dirty_max_x: i32,
    dirty_max_y: i32,
}

impl<'a> Rgb565Framebuffer<'a> {
    /// Binds an external little-endian RGB565 pixel buffer (zero-copy).
    #[must_use]
    pub fn new(buffer: &'a mut [u16], width: u32, height: u32) -> Self {
        Self::with_endian(buffer, width, height, false)
    }

    /// Binds an external big-endian (byte-swapped) RGB565 pixel buffer for zero-swap SPI/FSMC DMA streaming.
    #[must_use]
    pub fn new_be(buffer: &'a mut [u16], width: u32, height: u32) -> Self {
        Self::with_endian(buffer, width, height, true)
    }

    const fn with_endian(buffer: &'a mut [u16], width: u32, height: u32, big_endian: bool) -> Self {
        Self {
            buffer,
            size: Size::new(width, height),
            big_endian,
            dirty_min_x: i32::MAX,
            dirty_min_y: i32::MAX,
            dirty_max_x: i32::MIN,
            dirty_max_y: i32::MIN,
        }
    }

    #[inline]
    fn mark_dirty_rect(&mut self, rect: Rect) {
        if rect.left() < self.dirty_min_x {
            self.dirty_min_x = rect.left();
        }
        if rect.top() < self.dirty_min_y {
            self.dirty_min_y = rect.top();
        }
        if rect.right() > self.dirty_max_x {
            self.dirty_max_x = rect.right();
        }
        if rect.bottom() > self.dirty_max_y {
            self.dirty_max_y = rect.bottom();
        }
    }

    #[inline]
    fn mark_dirty_point(&mut self, x: i32, y: i32) {
        if x < self.dirty_min_x {
            self.dirty_min_x = x;
        }
        if y < self.dirty_min_y {
            self.dirty_min_y = y;
        }
        let x1 = x.saturating_add(1);
        let y1 = y.saturating_add(1);
        if x1 > self.dirty_max_x {
            self.dirty_max_x = x1;
        }
        if y1 > self.dirty_max_y {
            self.dirty_max_y = y1;
        }
    }

    /// Returns the minimal bounding box of pixels modified since the last clear (for SPI/DMA partial refresh).
    #[must_use]
    pub const fn dirty_rect(&self) -> Rect {
        if self.dirty_min_x >= self.dirty_max_x || self.dirty_min_y >= self.dirty_max_y {
            Rect::ZERO
        } else {
            Rect::new(
                self.dirty_min_x,
                self.dirty_min_y,
                self.dirty_max_x.saturating_sub(self.dirty_min_x) as u32,
                self.dirty_max_y.saturating_sub(self.dirty_min_y) as u32,
            )
        }
    }

    /// Clears the dirty-rect tracking state.
    pub fn clear_dirty(&mut self) {
        self.dirty_min_x = i32::MAX;
        self.dirty_min_y = i32::MAX;
        self.dirty_max_x = i32::MIN;
        self.dirty_max_y = i32::MIN;
    }

    #[inline]
    const fn encode(&self, px: Rgb565) -> u16 {
        if self.big_endian {
            px.0.swap_bytes()
        } else {
            px.0
        }
    }
}

impl Renderer for Rgb565Framebuffer<'_> {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.size
    }

    #[inline]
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
        let next = self.encode(color.to_rgb565());
        if let Some(pixel) = self.buffer.get_mut(idx)
            && *pixel != next
        {
            *pixel = next;
            self.mark_dirty_point(pos.x, pos.y);
        }
        Ok(())
    }

    #[inline]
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
        let fg = color.to_rgb565();
        let be = self.big_endian;
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let bg = if be {
                Rgb565(pixel.swap_bytes())
            } else {
                Rgb565(*pixel)
            };
            let blended = Rgb565::blend(bg, fg, alpha).0;
            let next = if be { blended.swap_bytes() } else { blended };
            if *pixel != next {
                *pixel = next;
                self.mark_dirty_point(pos.x, pos.y);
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
        let raw = self.encode(color.to_rgb565());
        let stride = self.size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        for y in clipped.top()..clipped.bottom() {
            let row_start = (y as usize).saturating_mul(stride);
            let start = row_start.saturating_add(x0);
            let end = row_start.saturating_add(x1);
            if let Some(row) = self.buffer.get_mut(start..end) {
                fill_u16_fast(row, raw);
            }
        }
        self.mark_dirty_rect(clipped);
        Ok(())
    }

    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let alpha = color.alpha();
        if alpha == 0 || rect.is_empty() {
            return Ok(());
        }
        if alpha == 255 {
            return self.fill_rect(rect, color);
        }
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let clipped = rect.intersect(bounds);
        if clipped.is_empty() {
            return Ok(());
        }
        let fg = color.to_rgb565();
        let be = self.big_endian;
        let stride = self.size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        for y in clipped.top()..clipped.bottom() {
            let row_start = (y as usize).saturating_mul(stride);
            let start = row_start.saturating_add(x0);
            let end = row_start.saturating_add(x1);
            if let Some(row) = self.buffer.get_mut(start..end) {
                if be {
                    for px in row {
                        let bg = Rgb565(px.swap_bytes());
                        *px = Rgb565::blend(bg, fg, alpha).0.swap_bytes();
                    }
                } else {
                    for px in row {
                        *px = Rgb565::blend(Rgb565(*px), fg, alpha).0;
                    }
                }
            }
        }
        self.mark_dirty_rect(clipped);
        Ok(())
    }

    fn blit_rgb565_row(&mut self, origin: Point, pixels_be: &[u8]) -> Result<(), Self::Error> {
        let touched = blit_rgb565_row_buf(
            self.buffer,
            self.size.width as usize,
            0,
            self.size.height,
            self.big_endian,
            origin,
            pixels_be,
        );
        if !touched.is_empty() {
            self.mark_dirty_rect(touched);
        }
        Ok(())
    }

    fn draw_grayscale_glyph_clipped(
        &mut self,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        let touched = blit_grayscale_glyph_rgb565(
            self.buffer,
            self.size.width as usize,
            0,
            self.size.height,
            self.big_endian,
            origin,
            glyph,
            color,
            clip,
        );
        if !touched.is_empty() {
            self.mark_dirty_rect(touched);
        }
        Ok(())
    }

    fn draw_text_clipped(
        &mut self,
        origin: Point,
        text: &str,
        font: FontId,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        if let Some(touched) = blit_text_8x8_rgb565(
            self.buffer,
            self.size.width as usize,
            0,
            self.size.height,
            self.big_endian,
            origin,
            text,
            font,
            color,
            clip,
        ) {
            if !touched.is_empty() {
                self.mark_dirty_rect(touched);
            }
            Ok(())
        } else {
            self.draw_text(origin, text, font, color)
        }
    }
}
