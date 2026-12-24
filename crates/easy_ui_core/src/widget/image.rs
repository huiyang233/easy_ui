//! `Image` widget (zero-copy pixel buffers for RGBA8 / RGB565 / Alpha8 / Mono with scaling and rounded clipping).

use crate::color::{Color, Rgb565, mul_alpha_fast};
use crate::geometry::{Point, Rect, Size};
use crate::layout::{LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Raw image pixel format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// 4 bytes per pixel: `[R, G, B, A]`.
    Rgba8,
    /// 2 bytes per pixel: big-endian `RGB565` (ideal for static icons/wallpapers in Flash).
    Rgb565,
    /// 1 byte per pixel: 256-level anti-aliased alpha mask (75% smaller than RGBA8, supports theme tinting via `.tint()`).
    Alpha8,
    /// 4 bits per pixel (2 pixels per byte, high nibble first): 16-level anti-aliased alpha mask (50% smaller than `Alpha8`, supports `.tint()`).
    Alpha4,
    /// 1 bit per pixel (MSB first, byte-aligned rows `width.div_ceil(8)`); foreground uses `tint` or theme text color.
    Mono,
}

/// Image scaling and fit mode within its container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ImageFit {
    /// Centers the image at its original 1:1 pixel dimensions.
    Original,
    /// Scales proportionally to fit entirely inside the container (default).
    #[default]
    Contain,
    /// Stretches to fill the entire content area.
    Fill,
}

/// Zero-copy static or dynamic image data descriptor.
#[derive(Clone, Copy, Debug)]
pub struct ImageData<'a> {
    /// Image width in pixels.
    pub width: u16,
    /// Image height in pixels.
    pub height: u16,
    /// Pixel encoding format.
    pub format: ImageFormat,
    /// Raw pixel byte slice (zero-copy borrow).
    pub pixels: &'a [u8],
}

impl<'a> ImageData<'a> {
    /// Constructs RGBA8888 image data.
    #[must_use]
    pub const fn from_rgba8(width: u16, height: u16, pixels: &'a [u8]) -> Self {
        Self {
            width,
            height,
            format: ImageFormat::Rgba8,
            pixels,
        }
    }

    /// Constructs big-endian RGB565 image data.
    #[must_use]
    pub const fn from_rgb565(width: u16, height: u16, pixels: &'a [u8]) -> Self {
        Self {
            width,
            height,
            format: ImageFormat::Rgb565,
            pixels,
        }
    }

    /// Constructs 8-bit anti-aliased alpha mask image data (for tintable vector icons).
    #[must_use]
    pub const fn from_alpha8(width: u16, height: u16, pixels: &'a [u8]) -> Self {
        Self {
            width,
            height,
            format: ImageFormat::Alpha8,
            pixels,
        }
    }

    /// Constructs 4-bit packed anti-aliased alpha mask image data (2 pixels per byte, high nibble first; 50% smaller than `Alpha8`).
    #[must_use]
    pub const fn from_alpha4(width: u16, height: u16, pixels: &'a [u8]) -> Self {
        Self {
            width,
            height,
            format: ImageFormat::Alpha4,
            pixels,
        }
    }

    /// Constructs 1-bit monochrome bitmap data.
    #[must_use]
    pub const fn from_mono(width: u16, height: u16, pixels: &'a [u8]) -> Self {
        Self {
            width,
            height,
            format: ImageFormat::Mono,
            pixels,
        }
    }

    /// Samples a unified [`Color`] at source coordinates `(sx, sy)`.
    #[inline]
    fn sample(&self, sx: u32, sy: u32, mono_fg: Color) -> Option<Color> {
        let w = u32::from(self.width);
        let h = u32::from(self.height);
        if sx >= w || sy >= h {
            return None;
        }
        match self.format {
            ImageFormat::Rgba8 => {
                let idx = (sy.saturating_mul(w).saturating_add(sx) as usize).checked_mul(4)?;
                let r = *self.pixels.get(idx)?;
                let g = *self.pixels.get(idx.checked_add(1)?)?;
                let b = *self.pixels.get(idx.checked_add(2)?)?;
                let a = *self.pixels.get(idx.checked_add(3)?)?;
                Some(Color::rgba(r, g, b, a))
            }
            ImageFormat::Rgb565 => {
                let idx = (sy.saturating_mul(w).saturating_add(sx) as usize).checked_mul(2)?;
                let hi = *self.pixels.get(idx)?;
                let lo = *self.pixels.get(idx.checked_add(1)?)?;
                let raw = u16::from_be_bytes([hi, lo]);
                Some(Color::from_rgb565(Rgb565(raw)))
            }
            ImageFormat::Alpha8 => {
                let idx = sy.saturating_mul(w).saturating_add(sx) as usize;
                let a = *self.pixels.get(idx)?;
                let eff_a = mul_alpha_fast(mono_fg.a, a);
                Some(Color::rgba(mono_fg.r, mono_fg.g, mono_fg.b, eff_a))
            }
            ImageFormat::Alpha4 => {
                let px_idx = sy.saturating_mul(w).saturating_add(sx) as usize;
                let byte = *self.pixels.get(px_idx / 2)?;
                let nib = if (px_idx & 1) == 0 {
                    (byte >> 4) & 0x0F
                } else {
                    byte & 0x0F
                };
                let eff_a = mul_alpha_fast(mono_fg.a, nib.saturating_mul(17));
                Some(Color::rgba(mono_fg.r, mono_fg.g, mono_fg.b, eff_a))
            }
            ImageFormat::Mono => {
                let stride = (w as usize).div_ceil(8);
                let byte_idx = (sy as usize).checked_mul(stride)?.checked_add((sx as usize) / 8)?;
                let bit = 7u32.saturating_sub(sx % 8);
                let byte = *self.pixels.get(byte_idx)?;
                if ((byte >> bit) & 1) != 0 {
                    Some(mono_fg)
                } else {
                    Some(Color::TRANSPARENT)
                }
            }
        }
    }
}

/// Computes the target draw rectangle for the given `ImageFit` mode.
fn compute_target_rect(data: ImageData<'_>, fit: ImageFit, content: Rect) -> Rect {
    let sw = u32::from(data.width);
    let sh = u32::from(data.height);
    if sw == 0 || sh == 0 || content.is_empty() {
        return Rect::ZERO;
    }
    match fit {
        ImageFit::Fill => content,
        ImageFit::Original => {
            let dw = sw.min(content.size.width);
            let dh = sh.min(content.size.height);
            let dx = content
                .left()
                .saturating_add((content.size.width.saturating_sub(dw) / 2) as i32);
            let dy = content
                .top()
                .saturating_add((content.size.height.saturating_sub(dh) / 2) as i32);
            Rect::new(dx, dy, dw, dh)
        }
        ImageFit::Contain => {
            let cw = u64::from(content.size.width);
            let ch = u64::from(content.size.height);
            let (dw, dh) = if u64::from(sw) * ch >= u64::from(sh) * cw {
                let w = content.size.width;
                let h = ((u64::from(sh) * cw) / u64::from(sw)).max(1) as u32;
                (w, h.min(content.size.height))
            } else {
                let h = content.size.height;
                let w = ((u64::from(sw) * ch) / u64::from(sh)).max(1) as u32;
                (w.min(content.size.width), h)
            };
            let dx = content
                .left()
                .saturating_add((content.size.width.saturating_sub(dw) / 2) as i32);
            let dy = content
                .top()
                .saturating_add((content.size.height.saturating_sub(dh) / 2) as i32);
            Rect::new(dx, dy, dw, dh)
        }
    }
}

/// Renders `ImageData` into the content area with `raster_clip` culling, fast 1:1 row blitting,
/// 16.16 fixed-point DDA scaling (zero per-pixel division), tinting, and rounded-corner clipping.
pub(crate) fn render_image_data<R: Renderer>(
    data: ImageData<'_>,
    fit: ImageFit,
    tint: Option<ColorValue>,
    style: &Style,
    rect: Rect,
    ctx: &mut RenderCtx<'_, '_, R>,
) -> Result<(), R::Error> {
    if rect.intersect(ctx.renderer.raster_clip()).is_empty() {
        return Ok(());
    }
    let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
    let dst = compute_target_rect(data, fit, content);
    if dst.is_empty() {
        return Ok(());
    }

    let pushed = ctx.renderer.push_clip(content);
    let visible = dst.intersect(ctx.renderer.raster_clip());
    if visible.is_empty() {
        if pushed {
            ctx.renderer.pop_clip();
        }
        return Ok(());
    }

    let row_start = visible.top().saturating_sub(dst.top()).max(0) as u32;
    let row_end = visible.bottom().saturating_sub(dst.top()).max(0) as u32;
    let col_start = visible.left().saturating_sub(dst.left()).max(0) as u32;
    let col_end = visible.right().saturating_sub(dst.left()).max(0) as u32;

    let sw = u32::from(data.width);
    let sh = u32::from(data.height);
    let dw = dst.size.width.max(1);
    let dh = dst.size.height.max(1);
    let max_r = (dst.size.width.min(dst.size.height) / 2) as i32;
    let r = i32::from(style.radius).min(max_r);

    // 1. Ultra-fast path: 1:1 unscaled rectangular RGB565 direct row blit (zero Color roundtrip, zero division)
    if data.format == ImageFormat::Rgb565 && sw == dw && sh == dh && r == 0 {
        let src_row_bytes = (sw as usize).saturating_mul(2);
        let x_byte_start = (col_start as usize).saturating_mul(2);
        let x_byte_end = (col_end as usize).saturating_mul(2);
        let dst_x = dst.left().saturating_add(col_start as i32);
        for row in row_start..row_end {
            let base = (row as usize).saturating_mul(src_row_bytes);
            if let Some(span) = data
                .pixels
                .get(base.saturating_add(x_byte_start)..base.saturating_add(x_byte_end))
            {
                let py = dst.top().saturating_add(row as i32);
                ctx.renderer.blit_rgb565_row(Point::new(dst_x, py), span)?;
            }
        }
        if pushed {
            ctx.renderer.pop_clip();
        }
        return Ok(());
    }

    let mono_fg = tint
        .map(|c| c.resolve(ctx.theme))
        .unwrap_or_else(|| ctx.theme.color(ColorToken::Text));

    let r_sq = r.saturating_mul(r);
    let w_i = dst.size.width as i32;
    let h_i = dst.size.height as i32;

    // 2. Fast 1:1 unscaled path (zero division, pre-clipped to visible band)
    if sw == dw && sh == dh {
        for row in row_start..row_end {
            let py = dst.top().saturating_add(row as i32);
            let ry = row as i32;
            let corner_dy = if r > 0 {
                if ry < r {
                    r - 1 - ry
                } else if ry >= h_i - r {
                    ry - (h_i - r)
                } else {
                    0
                }
            } else {
                0
            };
            let dy_sq = corner_dy.saturating_mul(corner_dy);
            for col in col_start..col_end {
                if corner_dy > 0 {
                    let rx = col as i32;
                    let corner_dx = if rx < r {
                        r - 1 - rx
                    } else if rx >= w_i - r {
                        rx - (w_i - r)
                    } else {
                        0
                    };
                    if corner_dx > 0 && corner_dx.saturating_mul(corner_dx) + dy_sq > r_sq {
                        continue;
                    }
                }
                if let Some(pixel) = data.sample(col, row, mono_fg) {
                    let a = pixel.alpha();
                    let pt = Point::new(dst.left().saturating_add(col as i32), py);
                    if a == 255 {
                        ctx.renderer.draw_pixel(pt, pixel)?;
                    } else if a > 0 {
                        ctx.renderer.blend_pixel(pt, pixel, a)?;
                    }
                }
            }
        }
    } else {
        // 3. Scaled path using 16.16 fixed-point DDA stepping (zero division inside pixel loops)
        let step_x = (sw << 16) / dw;
        let step_y = (sh << 16) / dh;
        let mut sy_fp = row_start.saturating_mul(step_y);
        let init_sx_fp = col_start.saturating_mul(step_x);
        for row in row_start..row_end {
            let sy = (sy_fp >> 16).min(sh.saturating_sub(1));
            sy_fp = sy_fp.saturating_add(step_y);
            let py = dst.top().saturating_add(row as i32);
            let ry = row as i32;
            let corner_dy = if r > 0 {
                if ry < r {
                    r - 1 - ry
                } else if ry >= h_i - r {
                    ry - (h_i - r)
                } else {
                    0
                }
            } else {
                0
            };
            let dy_sq = corner_dy.saturating_mul(corner_dy);
            let mut sx_fp = init_sx_fp;
            for col in col_start..col_end {
                let sx = (sx_fp >> 16).min(sw.saturating_sub(1));
                sx_fp = sx_fp.saturating_add(step_x);
                if corner_dy > 0 {
                    let rx = col as i32;
                    let corner_dx = if rx < r {
                        r - 1 - rx
                    } else if rx >= w_i - r {
                        rx - (w_i - r)
                    } else {
                        0
                    };
                    if corner_dx > 0 && corner_dx.saturating_mul(corner_dx) + dy_sq > r_sq {
                        continue;
                    }
                }
                if let Some(pixel) = data.sample(sx, sy, mono_fg) {
                    let a = pixel.alpha();
                    let pt = Point::new(dst.left().saturating_add(col as i32), py);
                    if a == 255 {
                        ctx.renderer.draw_pixel(pt, pixel)?;
                    } else if a > 0 {
                        ctx.renderer.blend_pixel(pt, pixel, a)?;
                    }
                }
            }
        }
    }

    if pushed {
        ctx.renderer.pop_clip();
    }
    Ok(())
}

/// Image widget supporting zero-copy rendering of `RGBA8` / `RGB565` / `Alpha8` / `Mono` buffers and `.static_style(&'static Style)`.
pub struct Image<'a, S: StyleRef = Style> {
    data: ImageData<'a>,
    fit: ImageFit,
    tint: Option<ColorValue>,
    style: S,
}

impl<'a> Image<'a, Style> {
    /// Creates an image widget.
    #[must_use]
    pub const fn new(data: ImageData<'a>) -> Self {
        Self {
            data,
            fit: ImageFit::Contain,
            tint: None,
            style: Style::new(),
        }
    }
}

impl<'a, S: StyleRef> Image<'a, S> {
    /// Replaces the image's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Image<'a, &'static Style> {
        Image {
            data: self.data,
            fit: self.fit,
            tint: self.tint,
            style,
        }
    }

    /// Sets the scaling fit mode (`Original` / `Contain` / `Fill`).
    #[must_use]
    pub const fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    /// Sets the foreground tint for monochrome/alpha images (supports semantic `ColorToken` or custom `Color`).
    #[must_use]
    pub fn tint(mut self, color: impl Into<ColorValue>) -> Self {
        self.tint = Some(color.into());
        self
    }
}

impl Styled for Image<'_, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Image<'_, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let default_w = u32::from(self.data.width).saturating_add(style.padding.horizontal());
        let default_h = u32::from(self.data.height).saturating_add(style.padding.vertical());
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(default_w.min(available.width)),
            style
                .height
                .resolve(available.height)
                .unwrap_or(default_h.min(available.height)),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        _state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        render_image_data(self.data, self.fit, self.tint, self.style.as_style(), rect, ctx)
    }
}

/// Dynamic image widget borrowing `Option<ImageData<'_>>` from `&State` each frame (supports `.static_style(&'static Style)`).
pub struct DynamicImage<State, S: StyleRef = Style> {
    getter: fn(&State) -> Option<ImageData<'_>>,
    fit: ImageFit,
    tint: Option<ColorValue>,
    style: S,
}

impl<State> DynamicImage<State, Style> {
    /// Creates a dynamic image widget.
    #[must_use]
    pub const fn new(getter: fn(&State) -> Option<ImageData<'_>>) -> Self {
        Self {
            getter,
            fit: ImageFit::Contain,
            tint: None,
            style: Style::new(),
        }
    }
}

impl<State, S: StyleRef> DynamicImage<State, S> {
    /// Replaces the dynamic image's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> DynamicImage<State, &'static Style> {
        DynamicImage {
            getter: self.getter,
            fit: self.fit,
            tint: self.tint,
            style,
        }
    }

    /// Sets the scaling fit mode (`Original` / `Contain` / `Fill`).
    #[must_use]
    pub const fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    /// Sets the foreground tint for monochrome/alpha images.
    #[must_use]
    pub fn tint(mut self, color: impl Into<ColorValue>) -> Self {
        self.tint = Some(color.into());
        self
    }
}

impl<State> Styled for DynamicImage<State, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for DynamicImage<State, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let (dw, dh) = (self.getter)(state).map_or((32u32, 32u32), |d| {
            (
                u32::from(d.width).saturating_add(style.padding.horizontal()),
                u32::from(d.height).saturating_add(style.padding.vertical()),
            )
        });
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(dw.min(available.width)),
            style
                .height
                .resolve(available.height)
                .unwrap_or(dh.min(available.height)),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = self.style.as_style();
        if let Some(data) = (self.getter)(state) {
            render_image_data(data, self.fit, self.tint, style, rect, ctx)
        } else {
            let _ = render_box(ctx.renderer, rect, style, ctx.theme)?;
            Ok(())
        }
    }
}
