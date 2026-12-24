//! `easy_ui_image_macros` — Compile-time image baking proc macro (supports PNG / JPG / BMP / SVG).
//!
//! Performs image decoding, anti-aliased SVG rasterization, resizing, and format conversion at compile time on the host,
//! emitting 100% `#![no_std]`, zero-copy, 0-RAM static `easy_ui_core::widget::ImageData<'static>`.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use proc_macro::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{Ident, LitInt, LitStr, Token, parenthesized, parse_macro_input};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TargetFormat {
    Auto,
    Rgba8,
    Rgb565,
    Alpha8,
    Alpha4,
    Mono,
}

struct ImageMacroInput {
    path: LitStr,
    format: TargetFormat,
    size: Option<(u16, u16)>,
}

impl Parse for ImageMacroInput {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let path: LitStr = input.parse()?;
        let mut format = TargetFormat::Auto;
        let mut size = None;

        while input.peek(Token![,]) {
            let _comma: Token![,] = input.parse()?;
            if input.is_empty() {
                break;
            }
            let key: Ident = input.parse()?;
            let _eq: Token![=] = input.parse()?;
            match key.to_string().as_str() {
                "format" => {
                    let val: Ident = input.parse()?;
                    format = match val.to_string().as_str() {
                        "auto" => TargetFormat::Auto,
                        "rgba8" => TargetFormat::Rgba8,
                        "rgb565" => TargetFormat::Rgb565,
                        "alpha8" => TargetFormat::Alpha8,
                        "alpha4" => TargetFormat::Alpha4,
                        "mono" => TargetFormat::Mono,
                        other => {
                            return Err(syn::Error::new(
                                val.span(),
                                format!(
                                    "不支持的图片格式 `{other}`，可选值: auto / rgb565 / rgba8 / alpha8 / alpha4 / mono"
                                ),
                            ));
                        }
                    };
                }
                "size" => {
                    let content;
                    let _paren = parenthesized!(content in input);
                    let w: LitInt = content.parse()?;
                    let _c: Token![,] = content.parse()?;
                    let h: LitInt = content.parse()?;
                    let w_val: u16 = w.base10_parse()?;
                    let h_val: u16 = h.base10_parse()?;
                    if w_val == 0 || h_val == 0 {
                        return Err(syn::Error::new(key.span(), "size 宽高必须大于 0"));
                    }
                    size = Some((w_val, h_val));
                }
                other => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!("未知参数 `{other}`，支持参数: format / size"),
                    ));
                }
            }
        }

        Ok(Self { path, format, size })
    }
}

fn load_rgba_image(path: &Path, target_size: Option<(u16, u16)>) -> Result<(u16, u16, Vec<u8>), String> {
    let bytes = fs::read(path).map_err(|e| format!("无法读取图片文件 {}: {e}", path.display()))?;
    let is_svg = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));

    if is_svg {
        let opt = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data(&bytes, &opt)
            .map_err(|e| format!("解析 SVG 失败 {}: {e}", path.display()))?;
        let svg_size = tree.size();
        let (out_w, out_h) = match target_size {
            Some((w, h)) => (u32::from(w), u32::from(h)),
            None => (
                (svg_size.width().ceil() as u32).clamp(1, u32::from(u16::MAX)),
                (svg_size.height().ceil() as u32).clamp(1, u32::from(u16::MAX)),
            ),
        };
        let mut pixmap = tiny_skia::Pixmap::new(out_w, out_h)
            .ok_or_else(|| format!("创建 SVG 光栅画布失败 ({out_w}x{out_h})"))?;
        let sx = out_w as f32 / svg_size.width().max(1.0);
        let sy = out_h as f32 / svg_size.height().max(1.0);
        let transform = tiny_skia::Transform::from_scale(sx, sy);
        resvg::render(&tree, transform, &mut pixmap.as_mut());

        // tiny-skia outputs premultiplied RGBA; un-premultiply back to straight RGBA8
        let mut rgba = Vec::with_capacity((out_w as usize) * (out_h as usize) * 4);
        for px in pixmap.pixels() {
            let a = px.alpha();
            if a == 0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == 255 {
                rgba.extend_from_slice(&[px.red(), px.green(), px.blue(), 255]);
            } else {
                let r = ((u16::from(px.red()) * 255) / u16::from(a)).min(255) as u8;
                let g = ((u16::from(px.green()) * 255) / u16::from(a)).min(255) as u8;
                let b = ((u16::from(px.blue()) * 255) / u16::from(a)).min(255) as u8;
                rgba.extend_from_slice(&[r, g, b, a]);
            }
        }
        Ok((out_w as u16, out_h as u16, rgba))
    } else {
        let mut img = image::load_from_memory(&bytes)
            .map_err(|e| format!("解码图片失败 {}: {e}", path.display()))?;
        if let Some((w, h)) = target_size {
            img = img.resize_exact(u32::from(w), u32::from(h), FilterType::Triangle);
        }
        let rgba_img = img.to_rgba8();
        let w = rgba_img.width().min(u32::from(u16::MAX)) as u16;
        let h = rgba_img.height().min(u32::from(u16::MAX)) as u16;
        Ok((w, h, rgba_img.into_raw()))
    }
}

fn encode_pixels(w: u16, h: u16, rgba: &[u8], fmt: TargetFormat) -> (TargetFormat, Vec<u8>) {
    let resolved = match fmt {
        TargetFormat::Auto => {
            let has_alpha = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&[_, _, _, a]| a < 255);
            if has_alpha {
                TargetFormat::Rgba8
            } else {
                TargetFormat::Rgb565
            }
        }
        other => other,
    };

    match resolved {
        TargetFormat::Rgba8 | TargetFormat::Auto => (TargetFormat::Rgba8, rgba.to_vec()),
        TargetFormat::Rgb565 => {
            let mut out = Vec::with_capacity(usize::from(w) * usize::from(h) * 2);
            for &[r, g, b, _] in rgba.as_chunks::<4>().0 {
                let raw: u16 = ((u16::from(r) & 0xF8) << 8)
                    | ((u16::from(g) & 0xFC) << 3)
                    | (u16::from(b) >> 3);
                out.extend_from_slice(&raw.to_be_bytes());
            }
            (TargetFormat::Rgb565, out)
        }
        TargetFormat::Alpha8 => {
            let mut out = Vec::with_capacity(usize::from(w) * usize::from(h));
            let has_alpha = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&[_, _, _, a]| a < 255);
            for &[r, g, b, a] in rgba.as_chunks::<4>().0 {
                let cov = if has_alpha {
                    a
                } else {
                    ((u16::from(r) * 77 + u16::from(g) * 150 + u16::from(b) * 29) >> 8) as u8
                };
                out.push(cov);
            }
            (TargetFormat::Alpha8, out)
        }
        TargetFormat::Alpha4 => {
            let total_px = usize::from(w) * usize::from(h);
            let mut out = Vec::with_capacity(total_px.div_ceil(2));
            let has_alpha = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&[_, _, _, a]| a < 255);
            let mut iter = rgba.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| {
                let cov = if has_alpha {
                    a
                } else {
                    ((u16::from(r) * 77 + u16::from(g) * 150 + u16::from(b) * 29) >> 8) as u8
                };
                ((u16::from(cov) * 15 + 127) / 255) as u8
            });
            while let Some(hi) = iter.next() {
                let lo = iter.next().unwrap_or(0);
                out.push(((hi & 0x0F) << 4) | (lo & 0x0F));
            }
            (TargetFormat::Alpha4, out)
        }
        TargetFormat::Mono => {
            let stride = usize::from(w).div_ceil(8);
            let mut out = vec![0u8; stride * usize::from(h)];
            for y in 0..usize::from(h) {
                for x in 0..usize::from(w) {
                    let base = (y * usize::from(w) + x) * 4;
                    let r = rgba.get(base).copied().unwrap_or(0);
                    let g = rgba.get(base + 1).copied().unwrap_or(0);
                    let b = rgba.get(base + 2).copied().unwrap_or(0);
                    let a = rgba.get(base + 3).copied().unwrap_or(255);
                    // Threshold by alpha if translucent, otherwise by luminance
                    let luma = ((u16::from(r) * 77 + u16::from(g) * 150 + u16::from(b) * 29) >> 8) as u8;
                    let on = if a < 255 { a >= 128 } else { luma >= 128 };
                    if on {
                        let byte_idx = y * stride + (x / 8);
                        let bit = 7 - (x % 8);
                        if let Some(slot) = out.get_mut(byte_idx) {
                            *slot |= 1u8 << bit;
                        }
                    }
                }
            }
            (TargetFormat::Mono, out)
        }
    }
}

/// Statically bakes PNG / JPG / BMP / SVG at compile time into zero-copy `easy_ui_core::widget::ImageData<'static>`.
///
/// Usage:
/// - `image!("assets/logo.png")` (auto format: `rgba8` if translucent, `rgb565` if opaque)
/// - `image!("assets/wifi.svg", size = (24, 24))` (compile-time anti-aliased SVG rasterization)
/// - `image!("assets/bg.jpg", format = rgb565, size = (240, 320))`
/// - `image!("assets/bat.svg", format = mono, size = (16, 16))`
#[proc_macro]
pub fn image(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as ImageMacroInput);
    let rel_path = parsed.path.value();
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
    let full_path = PathBuf::from(&manifest_dir).join(&rel_path);
    let full_path_str = full_path.to_string_lossy().into_owned();

    let (w, h, rgba) = match load_rgba_image(&full_path, parsed.size) {
        Ok(res) => res,
        Err(msg) => {
            return syn::Error::new(parsed.path.span(), msg)
                .to_compile_error()
                .into();
        }
    };

    let (final_fmt, data) = encode_pixels(w, h, &rgba, parsed.format);
    let byte_lit = syn::LitByteStr::new(&data, parsed.path.span());

    let ctor = match final_fmt {
        TargetFormat::Rgba8 | TargetFormat::Auto => {
            quote! { ::easy_ui_core::widget::ImageData::from_rgba8(#w, #h, PIXELS) }
        }
        TargetFormat::Rgb565 => {
            quote! { ::easy_ui_core::widget::ImageData::from_rgb565(#w, #h, PIXELS) }
        }
        TargetFormat::Alpha8 => {
            quote! { ::easy_ui_core::widget::ImageData::from_alpha8(#w, #h, PIXELS) }
        }
        TargetFormat::Alpha4 => {
            quote! { ::easy_ui_core::widget::ImageData::from_alpha4(#w, #h, PIXELS) }
        }
        TargetFormat::Mono => {
            quote! { ::easy_ui_core::widget::ImageData::from_mono(#w, #h, PIXELS) }
        }
    };

    let expanded = quote! {{
        // Dependency tracking anchor: Cargo automatically re-runs macro baking when the source image changes
        const _EASY_UI_IMAGE_DEP: &[u8] = include_bytes!(#full_path_str);
        const PIXELS: &[u8] = #byte_lit;
        #ctor
    }};

    expanded.into()
}
