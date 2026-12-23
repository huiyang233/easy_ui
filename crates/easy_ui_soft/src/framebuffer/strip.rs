//! Low-RAM horizontal strip/band RGB565 framebuffer renderer (`Rgb565StripFramebuffer`)
//! and banded frame driver (`render_rgb565_strips`).

use core::convert::Infallible;

use easy_ui_core::app::App;
use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::{FontProvider, GrayscaleGlyph, Renderer};
use easy_ui_core::style::FontId;
use easy_ui_core::widget::Widget;

use super::{blit_grayscale_glyph_rgb565, blit_text_8x8_rgb565, fill_u16_fast};

/// Low-RAM horizontal strip/band RGB565 framebuffer renderer (`no_std`, zero heap).
///
/// Reports the full display `viewport()` to `App` while backing only a horizontal strip
/// `[y_offset .. y_offset + band_height)` in RAM (e.g., `240 * 30 * 2 = 14.4 KB` instead of
/// `112.5 KB` for a 240x240 display), enabling large resolutions on small-RAM MCUs and
/// Ping-Pong DMA streaming.
pub struct Rgb565StripFramebuffer<'a> {
    buffer: &'a mut [u16],
    screen_size: Size,
    y_offset: u32,
    band_height: u32,
    big_endian: bool,
    dirty_min_x: i32,
    dirty_min_y: i32,
    dirty_max_x: i32,
    dirty_max_y: i32,
}

impl<'a> Rgb565StripFramebuffer<'a> {
    /// Creates a little-endian strip renderer covering `[y_offset .. y_offset + band_height)` of `screen_size`.
    #[must_use]
    pub fn new(
        buffer: &'a mut [u16],
        screen_width: u32,
        screen_height: u32,
        y_offset: u32,
        band_height: u32,
    ) -> Self {
        Self::with_endian(buffer, screen_width, screen_height, y_offset, band_height, false)
    }

    /// Creates a big-endian (byte-swapped) strip renderer for zero-swap SPI/FSMC DMA streaming.
    #[must_use]
    pub fn new_be(
        buffer: &'a mut [u16],
        screen_width: u32,
        screen_height: u32,
        y_offset: u32,
        band_height: u32,
    ) -> Self {
        Self::with_endian(buffer, screen_width, screen_height, y_offset, band_height, true)
    }

    fn with_endian(
        buffer: &'a mut [u16],
        screen_width: u32,
        screen_height: u32,
        y_offset: u32,
        band_height: u32,
        big_endian: bool,
    ) -> Self {
        let clamped_y = y_offset.min(screen_height);
        let max_h = screen_height.saturating_sub(clamped_y);
        Self {
            buffer,
            screen_size: Size::new(screen_width, screen_height),
            y_offset: clamped_y,
            band_height: band_height.min(max_h),
            big_endian,
            dirty_min_x: i32::MAX,
            dirty_min_y: i32::MAX,
            dirty_max_x: i32::MIN,
            dirty_max_y: i32::MIN,
        }
    }

    /// Moves the strip window to a new vertical band and clears its dirty rect.
    pub fn set_band(&mut self, y_offset: u32, band_height: u32) {
        let clamped_y = y_offset.min(self.screen_size.height);
        let max_h = self.screen_size.height.saturating_sub(clamped_y);
        self.y_offset = clamped_y;
        self.band_height = band_height.min(max_h);
        self.dirty_min_x = i32::MAX;
        self.dirty_min_y = i32::MAX;
        self.dirty_max_x = i32::MIN;
        self.dirty_max_y = i32::MIN;
    }

    /// Returns the screen-space rectangle of the active strip band.
    #[must_use]
    pub const fn band_rect(&self) -> Rect {
        Rect::new(
            0,
            self.y_offset as i32,
            self.screen_size.width,
            self.band_height,
        )
    }

    /// Returns the active slice of pixels for the current band (`width * band_height`).
    #[must_use]
    pub fn pixels(&self) -> &[u16] {
        let len = (self.screen_size.width as usize)
            .saturating_mul(self.band_height as usize)
            .min(self.buffer.len());
        self.buffer.get(..len).unwrap_or(&[])
    }

    /// Returns the minimal screen-space dirty bounding box modified within this band.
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

    #[inline]
    const fn encode(&self, px: Rgb565) -> u16 {
        if self.big_endian {
            px.0.swap_bytes()
        } else {
            px.0
        }
    }
}

impl Renderer for Rgb565StripFramebuffer<'_> {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.screen_size
    }

    #[inline]
    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        if pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.screen_size.width
            || y < self.y_offset
            || y >= self.y_offset.saturating_add(self.band_height)
        {
            return Ok(());
        }
        let local_y = y.saturating_sub(self.y_offset);
        let idx = (local_y as usize)
            .saturating_mul(self.screen_size.width as usize)
            .saturating_add(x as usize);
        let next = self.encode(color.to_rgb565());
        if let Some(pixel) = self.buffer.get_mut(idx) {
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
        if x >= self.screen_size.width
            || y < self.y_offset
            || y >= self.y_offset.saturating_add(self.band_height)
        {
            return Ok(());
        }
        let local_y = y.saturating_sub(self.y_offset);
        let idx = (local_y as usize)
            .saturating_mul(self.screen_size.width as usize)
            .saturating_add(x as usize);
        let fg = color.to_rgb565();
        let be = self.big_endian;
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let bg = if be { Rgb565(pixel.swap_bytes()) } else { Rgb565(*pixel) };
            let blended = Rgb565::blend(bg, fg, alpha).0;
            let next = if be { blended.swap_bytes() } else { blended };
            *pixel = next;
            self.mark_dirty_point(pos.x, pos.y);
        }
        Ok(())
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let band = self.band_rect();
        let clipped = rect.intersect(band);
        if clipped.is_empty() {
            return Ok(());
        }
        let raw = self.encode(color.to_rgb565());
        let stride = self.screen_size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        for y in clipped.top()..clipped.bottom() {
            let local_y = (y as u32).saturating_sub(self.y_offset) as usize;
            let row_start = local_y.saturating_mul(stride);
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
        let band = self.band_rect();
        let clipped = rect.intersect(band);
        if clipped.is_empty() {
            return Ok(());
        }
        let fg = color.to_rgb565();
        let be = self.big_endian;
        let stride = self.screen_size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        for y in clipped.top()..clipped.bottom() {
            let local_y = (y as u32).saturating_sub(self.y_offset) as usize;
            let row_start = local_y.saturating_mul(stride);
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

    fn draw_grayscale_glyph_clipped(
        &mut self,
        origin: Point,
        glyph: GrayscaleGlyph<'_>,
        color: Color,
        clip: Rect,
    ) -> Result<(), Self::Error> {
        let touched = blit_grayscale_glyph_rgb565(
            self.buffer,
            self.screen_size.width as usize,
            self.y_offset,
            self.band_height,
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
            self.screen_size.width as usize,
            self.y_offset,
            self.band_height,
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

/// Renders an entire `App` frame in horizontal RGB565 strips using a small reusable RAM buffer,
/// invoking `flush_band(band_rect, pixels)` for each strip.
pub fn render_rgb565_strips<Root, Fonts, State, Msg, Flush, E>(
    app: &mut App<Root, Fonts>,
    state: &State,
    strip_buf: &mut [u16],
    screen_width: u32,
    screen_height: u32,
    strip_height: u32,
    mut flush_band: Flush,
) -> Result<(), E>
where
    Root: Widget<State, Msg>,
    Fonts: FontProvider,
    Flush: FnMut(Rect, &[u16]) -> Result<(), E>,
{
    if screen_width == 0 || screen_height == 0 || strip_height == 0 {
        return Ok(());
    }
    let mut y = 0u32;
    while y < screen_height {
        let h = strip_height.min(screen_height.saturating_sub(y));
        let is_last = y.saturating_add(h) >= screen_height;
        let mut strip = Rgb565StripFramebuffer::new(strip_buf, screen_width, screen_height, y, h);
        let band_rect = strip.band_rect();
        let Ok(()) = app.render_band(state, &mut strip, band_rect, is_last);
        let px_len = (screen_width as usize)
            .saturating_mul(h as usize)
            .min(strip_buf.len());
        if let Some(pixels) = strip_buf.get(..px_len) {
            flush_band(band_rect, pixels)?;
        }
        y = y.saturating_add(h);
    }
    Ok(())
}

/// Renders only the horizontal RGB565 strips that intersect `app.dirty_region()`,
/// skipping untouched bands completely for ultra-fast partial MCU updates.
///
/// Returns the number of bands rendered and flushed (0 if nothing was dirty).
pub fn render_rgb565_dirty_strips<Root, Fonts, State, Msg, Flush, E>(
    app: &mut App<Root, Fonts>,
    state: &State,
    strip_buf: &mut [u16],
    screen_width: u32,
    screen_height: u32,
    strip_height: u32,
    mut flush_band: Flush,
) -> Result<u32, E>
where
    Root: Widget<State, Msg>,
    Fonts: FontProvider,
    Flush: FnMut(Rect, &[u16]) -> Result<(), E>,
{
    if screen_width == 0 || screen_height == 0 || strip_height == 0 || !app.is_dirty() {
        return Ok(0);
    }
    let bbox = app
        .dirty_region()
        .bounding_box(Size::new(screen_width, screen_height));
    if bbox.is_empty() {
        return Ok(0);
    }

    let first_y = ((bbox.top().max(0) as u32) / strip_height).saturating_mul(strip_height);
    let end_y = (bbox.bottom().max(0) as u32).min(screen_height);
    let mut y = first_y;
    let mut flushed = 0u32;

    while y < end_y {
        let h = strip_height.min(screen_height.saturating_sub(y));
        let is_last = y.saturating_add(h) >= end_y;
        let mut strip = Rgb565StripFramebuffer::new(strip_buf, screen_width, screen_height, y, h);
        let band_rect = strip.band_rect();
        let Ok(()) = app.render_band(state, &mut strip, band_rect, is_last);
        let px_len = (screen_width as usize)
            .saturating_mul(h as usize)
            .min(strip_buf.len());
        if let Some(pixels) = strip_buf.get(..px_len) {
            flush_band(band_rect, pixels)?;
        }
        flushed = flushed.saturating_add(1);
        y = y.saturating_add(h);
    }
    Ok(flushed)
}
