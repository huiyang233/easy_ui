//! Unified core color type `Color` (4-byte RGBA8) and zero-overhead hardware conversions (`Rgb565` / `Mono` / `u32`).

use crate::anim::{Animatable, FIXED_ONE};

/// Unified framework color type (RGBA8).
///
/// All widgets and styles use `Color` uniformly, eliminating `<C>` generics so business UI code
/// can be ported across displays without changes; each rendering backend performs zero-overhead
/// conversion via `to_rgb565()` / `to_mono()` / `to_u32_rgb()` when writing to the framebuffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Opacity channel (`0..=255`, where `255` is fully opaque).
    pub a: u8,
}

impl Color {
    /// Opaque black.
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    /// Opaque white.
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    /// Fully transparent.
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    /// Constructs an opaque RGB color.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Constructs an RGBA color with an alpha channel.
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Returns the color's alpha opacity (`0..=255`).
    #[must_use]
    pub const fn alpha(self) -> u8 {
        self.a
    }

    /// Pure integer alpha blending: `alpha = 0` returns `bg`, `alpha = 255` returns `fg`.
    #[must_use]
    pub const fn blend(bg: Self, fg: Self, alpha: u8) -> Self {
        if alpha == 0 {
            return bg;
        }
        if alpha == 255 {
            return Self::rgb(fg.r, fg.g, fg.b);
        }
        let a = alpha as u16;
        let inv = 255u16.saturating_sub(a);
        let r = ((fg.r as u16 * a + bg.r as u16 * inv + 127) / 255) as u8;
        let g = ((fg.g as u16 * a + bg.g as u16 * inv + 127) / 255) as u8;
        let b = ((fg.b as u16 * a + bg.b as u16 * inv + 127) / 255) as u8;
        Self::rgb(r, g, b)
    }

    /// Converts to `0x00RRGGBB` (desktop `softbuffer` / 32-bit LCD format).
    #[must_use]
    pub const fn to_u32_rgb(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Constructs an opaque `Color` from `0x00RRGGBB`.
    #[must_use]
    pub const fn from_u32_rgb(raw: u32) -> Self {
        Self::rgb(
            ((raw >> 16) & 0xFF) as u8,
            ((raw >> 8) & 0xFF) as u8,
            (raw & 0xFF) as u8,
        )
    }

    /// Zero-overhead conversion to 16-bit `Rgb565` (3 bit shifts).
    #[must_use]
    pub const fn to_rgb565(self) -> Rgb565 {
        Rgb565::from_rgb8(self.r, self.g, self.b)
    }

    /// Converts from 16-bit `Rgb565` back to `Color`.
    #[must_use]
    pub const fn from_rgb565(c: Rgb565) -> Self {
        let r = ((c.r5() as u16 * 255) / 31) as u8;
        let g = ((c.g6() as u16 * 255) / 63) as u8;
        let b = ((c.b5() as u16 * 255) / 31) as u8;
        Self::rgb(r, g, b)
    }

    /// Converts to 1-bit monochrome `Mono` using a luminance threshold (for monochrome OLEDs).
    #[must_use]
    pub const fn to_mono(self) -> Mono {
        let luma = (self.r as u16)
            .saturating_add(self.g as u16)
            .saturating_add(self.b as u16);
        if luma >= 384 { Mono::On } else { Mono::Off }
    }
}

impl Animatable for Color {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        Self {
            r: u8::lerp(from.r, to.r, t),
            g: u8::lerp(from.g, to.g, t),
            b: u8::lerp(from.b, to.b, t),
            a: u8::lerp(from.a, to.a, t),
        }
    }
}

/// Monochrome display pixel format (e.g., 128x64 OLED backends and 1-bit image data).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mono {
    /// Pixel off (black).
    #[default]
    Off,
    /// Pixel on (white/lit).
    On,
}

impl Animatable for Mono {
    fn lerp(from: Self, to: Self, t: u16) -> Self {
        if t < FIXED_ONE / 2 { from } else { to }
    }
}

impl From<Mono> for Color {
    fn from(m: Mono) -> Self {
        match m {
            Mono::Off => Self::BLACK,
            Mono::On => Self::WHITE,
        }
    }
}

/// 16-bit RGB565 hardware pixel format (for SPI/RGB color display backends and RGB565 image data).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb565(pub u16);

impl Rgb565 {
    /// Pure black.
    pub const BLACK: Self = Self::from_rgb8(0, 0, 0);
    /// Pure white.
    pub const WHITE: Self = Self::from_rgb8(255, 255, 255);

    /// Constructs RGB565 from 8-bit R/G/B channels.
    #[must_use]
    pub const fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        let r5 = ((r as u16) >> 3) & 0x1F;
        let g6 = ((g as u16) >> 2) & 0x3F;
        let b5 = ((b as u16) >> 3) & 0x1F;
        Self((r5 << 11) | (g6 << 5) | b5)
    }

    /// Extracts the 5-bit red channel.
    #[must_use]
    pub const fn r5(self) -> u8 {
        ((self.0 >> 11) & 0x1F) as u8
    }

    /// Extracts the 6-bit green channel.
    #[must_use]
    pub const fn g6(self) -> u8 {
        ((self.0 >> 5) & 0x3F) as u8
    }

    /// Extracts the 5-bit blue channel.
    #[must_use]
    pub const fn b5(self) -> u8 {
        (self.0 & 0x1F) as u8
    }

    /// Pure integer alpha blending directly in 16-bit RGB565 (zero-division bitshift rounding for maximum MCU throughput).
    #[must_use]
    pub const fn blend(bg: Self, fg: Self, alpha: u8) -> Self {
        if alpha == 0 {
            return bg;
        }
        if alpha == 255 {
            return fg;
        }
        let a = alpha as u32;
        let inv = 255u32.saturating_sub(a);
        let rv = (fg.r5() as u32) * a + (bg.r5() as u32) * inv + 128;
        let gv = (fg.g6() as u32) * a + (bg.g6() as u32) * inv + 128;
        let bv = (fg.b5() as u32) * a + (bg.b5() as u32) * inv + 128;
        let r = ((rv + (rv >> 8)) >> 8) as u16;
        let g = ((gv + (gv >> 8)) >> 8) as u16;
        let b = ((bv + (bv >> 8)) >> 8) as u16;
        let r = if r > 31 { 31 } else { r };
        let g = if g > 63 { 63 } else { g };
        let b = if b > 31 { 31 } else { b };
        Self((r << 11) | (g << 5) | b)
    }
}

impl From<Rgb565> for Color {
    fn from(c: Rgb565) -> Self {
        Self::from_rgb565(c)
    }
}
