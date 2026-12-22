//! Runtime `#![no_std]` + `alloc` image (BMP / JPG / PNG) and text decoder
//! tailored for STM32F407ZGT6 (with 60 KiB CCMRAM heap).

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

use easy_ui_core::widget::{ImageData, ImageFormat};
use easy_ui_image::bmp::decode_bmp;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::drivers::sd_card::FileKind;

/// Maximum preview image dimensions rendered inside the 240x240 Album viewer
/// (below the 24px persistent taskbar and 24px bottom info bar).
pub const PREVIEW_MAX_W: u16 = 220;
pub const PREVIEW_MAX_H: u16 = 176;

/// Decoded image stored in compact big-endian RGB565 format (2 bytes/pixel).
pub struct DecodedImage {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u8>,
}

impl DecodedImage {
    #[allow(dead_code)]
    pub fn as_image_data(&self) -> ImageData<'_> {
        ImageData {
            width: self.width,
            height: self.height,
            format: ImageFormat::Rgb565,
            pixels: &self.pixels,
        }
    }
}

#[inline]
fn rgb888_to_rgb565_be(r: u8, g: u8, b: u8) -> [u8; 2] {
    let raw: u16 =
        ((u16::from(r) & 0xF8) << 8) | ((u16::from(g) & 0xFC) << 3) | (u16::from(b) >> 3);
    raw.to_be_bytes()
}

/// Computes aspect-preserving target dimensions fitting inside `(max_w, max_h)`.
fn fit_dimensions(src_w: u32, src_h: u32, max_w: u16, max_h: u16) -> (u16, u16) {
    if src_w == 0 || src_h == 0 {
        return (1, 1);
    }
    let mw = u32::from(max_w);
    let mh = u32::from(max_h);
    if src_w <= mw && src_h <= mh {
        return (src_w as u16, src_h as u16);
    }
    if src_w * mh >= src_h * mw {
        let dst_w = mw;
        let dst_h = ((src_h * mw) / src_w).max(1);
        (dst_w as u16, dst_h as u16)
    } else {
        let dst_h = mh;
        let dst_w = ((src_w * mh) / src_h).max(1);
        (dst_w as u16, dst_h as u16)
    }
}

/// Decodes a BMP, JPG, or PNG file from raw bytes into an aspect-fitted RGB565 `DecodedImage`.
pub fn decode_album_image(kind: FileKind, raw: &[u8]) -> Result<DecodedImage, &'static str> {
    match kind {
        FileKind::Bmp => decode_bmp_fitted(raw),
        FileKind::Jpg => decode_jpg_fitted(raw),
        FileKind::Png => decode_png_fitted(raw),
        _ => Err("Unsupported format"),
    }
}

fn decode_bmp_fitted(raw: &[u8]) -> Result<DecodedImage, &'static str> {
    let bmp = decode_bmp(raw).map_err(|_| "Invalid BMP file")?;
    let src_w = u32::from(bmp.width());
    let src_h = u32::from(bmp.height());
    let (dst_w, dst_h) = fit_dimensions(src_w, src_h, PREVIEW_MAX_W, PREVIEW_MAX_H);

    let out_bytes = usize::from(dst_w) * usize::from(dst_h) * 2;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(out_bytes).map_err(|_| "Out of RAM")?;

    for y in 0..u32::from(dst_h) {
        let sy = ((y * src_h) / u32::from(dst_h)) as u16;
        for x in 0..u32::from(dst_w) {
            let sx = ((x * src_w) / u32::from(dst_w)) as u16;
            let c = bmp.pixel(sx, sy).unwrap_or_default();
            pixels.extend_from_slice(&rgb888_to_rgb565_be(c.r, c.g, c.b));
        }
    }

    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        pixels,
    })
}

fn decode_jpg_fitted(raw: &[u8]) -> Result<DecodedImage, &'static str> {
    let opts = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(480)
        .set_max_height(480);
    let mut decoder = JpegDecoder::new_with_options(raw, opts);
    decoder.decode_headers().map_err(|_| "Invalid JPG header")?;
    let (src_w, src_h) = decoder.dimensions().ok_or("Missing JPG size")?;
    if src_w == 0 || src_h == 0 || src_w * src_h > 480 * 480 {
        return Err("JPG too large for RAM");
    }

    let rgb = decoder.decode().map_err(|_| "JPG decode failed")?;
    let (dst_w, dst_h) = fit_dimensions(src_w as u32, src_h as u32, PREVIEW_MAX_W, PREVIEW_MAX_H);

    let out_bytes = usize::from(dst_w) * usize::from(dst_h) * 2;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(out_bytes).map_err(|_| "Out of RAM")?;

    for y in 0..usize::from(dst_h) {
        let sy = (y * src_h) / usize::from(dst_h);
        for x in 0..usize::from(dst_w) {
            let sx = (x * src_w) / usize::from(dst_w);
            let idx = (sy * src_w + sx) * 3;
            let (r, g, b) = if idx + 2 < rgb.len() {
                (rgb[idx], rgb[idx + 1], rgb[idx + 2])
            } else {
                (0, 0, 0)
            };
            pixels.extend_from_slice(&rgb888_to_rgb565_be(r, g, b));
        }
    }

    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        pixels,
    })
}

fn decode_png_fitted(raw: &[u8]) -> Result<DecodedImage, &'static str> {
    let header = minipng::decode_png_header(raw).map_err(|_| "Invalid PNG header")?;
    let src_w = header.width();
    let src_h = header.height();
    let req = header.required_bytes_rgba8bpc();
    // Guard against OOM in our 60 KiB CCMRAM heap
    if src_w == 0 || src_h == 0 || req > 48 * 1024 {
        return Err("PNG too large for RAM");
    }

    let mut work = vec![0u8; req];
    let mut img = minipng::decode_png(raw, &mut work).map_err(|_| "PNG decode failed")?;
    img.convert_to_rgba8bpc().map_err(|_| "PNG convert failed")?;
    let rgba = img.pixels();

    let (dst_w, dst_h) = fit_dimensions(src_w, src_h, PREVIEW_MAX_W, PREVIEW_MAX_H);
    let out_bytes = usize::from(dst_w) * usize::from(dst_h) * 2;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(out_bytes).map_err(|_| "Out of RAM")?;

    for y in 0..u32::from(dst_h) {
        let sy = (y * src_h) / u32::from(dst_h);
        for x in 0..u32::from(dst_w) {
            let sx = (x * src_w) / u32::from(dst_w);
            let idx = ((sy * src_w + sx) * 4) as usize;
            let (r, g, b) = if idx + 2 < rgba.len() {
                (rgba[idx], rgba[idx + 1], rgba[idx + 2])
            } else {
                (0, 0, 0)
            };
            pixels.extend_from_slice(&rgb888_to_rgb565_be(r, g, b));
        }
    }

    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        pixels,
    })
}
