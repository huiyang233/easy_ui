//! 1-bit vertical page-packed monochrome framebuffer renderer (`MonoPageFramebuffer`)
//! natively matching SSD1306 / SH1106 / UC1701 OLED GDDRAM layout (`width * ceil(height / 8)` bytes).

use core::convert::Infallible;

use easy_ui_core::color::{Color, Mono};
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::Renderer;

/// 1-bit monochrome vertical-page framebuffer (`no_std`, zero heap).
///
/// Each byte encodes 8 vertical pixels in a column (`bit 0` = top row `page * 8`, `bit 7` = row `page * 8 + 7`),
/// matching SSD1306 / SH1106 page addressing directly so modified pages can be streamed straight over I2C/SPI
/// (`128 * 64` display uses only `1024 B` RAM).
pub struct MonoPageFramebuffer<'a> {
    buffer: &'a mut [u8],
    size: Size,
    inverted: bool,
    dirty_pages: u32,
    dirty_min_x: i32,
    dirty_min_y: i32,
    dirty_max_x: i32,
    dirty_max_y: i32,
}

impl<'a> MonoPageFramebuffer<'a> {
    /// Binds an external page-packed byte buffer (`buffer.len() >= width * height.div_ceil(8)`).
    #[must_use]
    pub fn new(buffer: &'a mut [u8], width: u32, height: u32) -> Self {
        Self {
            buffer,
            size: Size::new(width, height),
            inverted: false,
            dirty_pages: 0,
            dirty_min_x: i32::MAX,
            dirty_min_y: i32::MAX,
            dirty_max_x: i32::MIN,
            dirty_max_y: i32::MIN,
        }
    }

    /// Binds an external page-packed byte buffer with inverted polarity (`Mono::Off` sets bit `1`, useful for dark-on-light LCDs).
    #[must_use]
    pub fn new_inverted(buffer: &'a mut [u8], width: u32, height: u32) -> Self {
        let mut fb = Self::new(buffer, width, height);
        fb.inverted = true;
        fb
    }

    /// Returns the total number of 8-pixel-tall horizontal pages (`height.div_ceil(8)`).
    #[must_use]
    pub const fn page_count(&self) -> usize {
        self.size.height.div_ceil(8) as usize
    }

    /// Returns the underlying page-packed byte buffer.
    #[must_use]
    pub fn buffer(&self) -> &[u8] {
        self.buffer
    }

    /// Returns the byte slice for a single 8-row page (`0..page_count()`), ready for direct SSD1306/SH1106 I2C/SPI flush.
    #[must_use]
    pub fn page_slice(&self, page: usize) -> Option<&[u8]> {
        if page >= self.page_count() {
            return None;
        }
        let stride = self.size.width as usize;
        let start = page.saturating_mul(stride);
        let end = start.saturating_add(stride);
        self.buffer.get(start..end)
    }

    /// Returns a bitmask of modified pages since the last [`Self::clear_dirty`] (`bit p == 1` means page `p` changed, up to 32 pages / 256 px tall).
    #[must_use]
    pub const fn dirty_pages_mask(&self) -> u32 {
        self.dirty_pages
    }

    /// Returns the minimal screen-space bounding box of pixels modified since the last [`Self::clear_dirty`].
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

    /// Clears the dirty-page bitmask and dirty bounding box.
    pub fn clear_dirty(&mut self) {
        self.dirty_pages = 0;
        self.dirty_min_x = i32::MAX;
        self.dirty_min_y = i32::MAX;
        self.dirty_max_x = i32::MIN;
        self.dirty_max_y = i32::MIN;
    }

    #[inline]
    const fn is_lit(&self, color: Color) -> bool {
        let on = matches!(color.to_mono(), Mono::On);
        if self.inverted { !on } else { on }
    }

    #[inline]
    fn mark_page_dirty(&mut self, page: u32) {
        if page < 32 {
            self.dirty_pages |= 1u32 << page;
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
}

impl Renderer for MonoPageFramebuffer<'_> {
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
        let page = y >> 3;
        let bit = 1u8 << (y & 7);
        let idx = (page as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize);
        let lit = self.is_lit(color);
        if let Some(byte) = self.buffer.get_mut(idx) {
            let next = if lit { *byte | bit } else { *byte & !bit };
            if next != *byte {
                *byte = next;
                self.mark_page_dirty(page);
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
        let lit = self.is_lit(color);
        let stride = self.size.width as usize;
        let x0 = clipped.left() as usize;
        let x1 = clipped.right() as usize;
        let y0 = clipped.top() as u32;
        let y1 = clipped.bottom() as u32; // exclusive, > y0

        let first_page = y0 >> 3;
        let last_page = (y1 - 1) >> 3;
        let mut any_changed = false;

        for page in first_page..=last_page {
            let page_top = page << 3;
            let page_bot = page_top + 8;
            let lo_bit = y0.saturating_sub(page_top).min(7);
            let hi_bit = y1.min(page_bot).saturating_sub(page_top); // 1..=8
            let mask: u8 = if hi_bit >= 8 {
                0xFFu8 << lo_bit
            } else {
                ((1u8 << hi_bit) - 1) & (0xFFu8 << lo_bit)
            };
            let start = (page as usize).saturating_mul(stride).saturating_add(x0);
            let end = (page as usize).saturating_mul(stride).saturating_add(x1);
            if let Some(row) = self.buffer.get_mut(start..end) {
                let mut page_changed = false;
                if mask == 0xFF {
                    let fill_val = if lit { 0xFF } else { 0x00 };
                    for b in row {
                        if *b != fill_val {
                            *b = fill_val;
                            page_changed = true;
                        }
                    }
                } else if lit {
                    for b in row {
                        let next = *b | mask;
                        if next != *b {
                            *b = next;
                            page_changed = true;
                        }
                    }
                } else {
                    let inv_mask = !mask;
                    for b in row {
                        let next = *b & inv_mask;
                        if next != *b {
                            *b = next;
                            page_changed = true;
                        }
                    }
                }
                if page_changed {
                    self.mark_page_dirty(page);
                    any_changed = true;
                }
            }
        }
        if any_changed {
            self.mark_dirty_rect(clipped);
        }
        Ok(())
    }
}
