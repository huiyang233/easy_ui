//! Runtime dynamic image decoding (requires the `runtime` feature; supports decoding PNG / JPG / BMP from an SD card or network).

use alloc::vec::Vec;

use easy_ui_core::widget::{ImageData, ImageFormat};

/// Runtime image decoding error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageDecodeError {
    /// Unsupported image format or corrupted byte stream.
    DecodeFailed,
    /// Image dimensions exceed `u16::MAX`.
    DimensionsTooLarge,
}

/// Runtime-decoded image owning its pixel buffer (can be borrowed as [`ImageData`] for `Image::new`).
#[derive(Clone, Debug)]
pub struct OwnedImage {
    width: u16,
    height: u16,
    format: ImageFormat,
    pixels: Vec<u8>,
}

impl OwnedImage {
    /// Image width in pixels.
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Image height in pixels.
    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// Pixel format.
    #[must_use]
    pub const fn format(&self) -> ImageFormat {
        self.format
    }

    /// Zero-copy borrow as [`ImageData`] for rendering with `easy_ui_core::widget::Image`.
    #[must_use]
    pub fn as_image_data(&self) -> ImageData<'_> {
        ImageData {
            width: self.width,
            height: self.height,
            format: self.format,
            pixels: &self.pixels,
        }
    }
}

/// Decodes a PNG / JPG / BMP byte stream at runtime into an `RGBA8` [`OwnedImage`].
pub fn decode_image(bytes: &[u8]) -> Result<OwnedImage, ImageDecodeError> {
    let img = image::load_from_memory(bytes).map_err(|_| ImageDecodeError::DecodeFailed)?;
    let rgba = img.to_rgba8();
    let width = u16::try_from(rgba.width()).map_err(|_| ImageDecodeError::DimensionsTooLarge)?;
    let height = u16::try_from(rgba.height()).map_err(|_| ImageDecodeError::DimensionsTooLarge)?;
    Ok(OwnedImage {
        width,
        height,
        format: ImageFormat::Rgba8,
        pixels: rgba.into_raw(),
    })
}

/// Decodes a PNG / JPG / BMP byte stream at runtime into a memory-compact `RGB565` [`OwnedImage`].
pub fn decode_image_rgb565(bytes: &[u8]) -> Result<OwnedImage, ImageDecodeError> {
    let img = image::load_from_memory(bytes).map_err(|_| ImageDecodeError::DecodeFailed)?;
    let rgb = img.to_rgb8();
    let width = u16::try_from(rgb.width()).map_err(|_| ImageDecodeError::DimensionsTooLarge)?;
    let height = u16::try_from(rgb.height()).map_err(|_| ImageDecodeError::DimensionsTooLarge)?;

    let mut out = Vec::with_capacity(usize::from(width).saturating_mul(usize::from(height)).saturating_mul(2));
    for px in rgb.pixels() {
        let r = px.0[0];
        let g = px.0[1];
        let b = px.0[2];
        let raw: u16 =
            ((u16::from(r) & 0xF8) << 8) | ((u16::from(g) & 0xFC) << 3) | (u16::from(b) >> 3);
        out.extend_from_slice(&raw.to_be_bytes());
    }
    Ok(OwnedImage {
        width,
        height,
        format: ImageFormat::Rgb565,
        pixels: out,
    })
}
