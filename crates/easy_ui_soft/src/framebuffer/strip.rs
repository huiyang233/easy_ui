//! Low-RAM horizontal strip/band RGB565 framebuffer renderer (`Rgb565StripFramebuffer`)
//! and banded frame driver (`render_rgb565_strips`).

use core::convert::Infallible;

use easy_ui_core::app::App;
use easy_ui_core::color::{Color, Rgb565};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::{FontProvider, Renderer};
use easy_ui_core::widget::Widget;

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
    dirty_rect: Rect,
}

impl<'a> Rgb565StripFramebuffer<'a> {
    /// Creates a strip renderer covering `[y_offset .. y_offset + band_height)` of `screen_size`.
    #[must_use]
    pub fn new(
        buffer: &'a mut [u16],
        screen_width: u32,
        screen_height: u32,
        y_offset: u32,
        band_height: u32,
    ) -> Self {
        let clamped_y = y_offset.min(screen_height);
        let max_h = screen_height.saturating_sub(clamped_y);
        Self {
            buffer,
            screen_size: Size::new(screen_width, screen_height),
            y_offset: clamped_y,
            band_height: band_height.min(max_h),
            dirty_rect: Rect::ZERO,
        }
    }

    /// Moves the strip window to a new vertical band and clears its dirty rect.
    pub fn set_band(&mut self, y_offset: u32, band_height: u32) {
        let clamped_y = y_offset.min(self.screen_size.height);
        let max_h = self.screen_size.height.saturating_sub(clamped_y);
        self.y_offset = clamped_y;
        self.band_height = band_height.min(max_h);
        self.dirty_rect = Rect::ZERO;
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
        self.dirty_rect
    }
}

impl Renderer for Rgb565StripFramebuffer<'_> {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.screen_size
    }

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
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let next = color.to_rgb565().0;
            *pixel = next;
            self.dirty_rect = self.dirty_rect.union(Rect::new(pos.x, pos.y, 1, 1));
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
        if let Some(pixel) = self.buffer.get_mut(idx) {
            let bg = Rgb565(*pixel);
            let next = Rgb565::blend(bg, color.to_rgb565(), alpha).0;
            *pixel = next;
            self.dirty_rect = self.dirty_rect.union(Rect::new(pos.x, pos.y, 1, 1));
        }
        Ok(())
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let band = self.band_rect();
        let clipped = rect.intersect(band);
        if clipped.is_empty() {
            return Ok(());
        }
        let raw = color.to_rgb565().0;
        let stride = self.screen_size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        for y in clipped.top()..clipped.bottom() {
            let local_y = (y as u32).saturating_sub(self.y_offset) as usize;
            let row_start = local_y.saturating_mul(stride);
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
