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
    ///
    /// Uses the exact division-free `/ 255` identity `((x + 128) + ((x + 128) >> 8)) >> 8`,
    /// bit-identical to `(x + 127) / 255` for all `0..=65025`.
    #[must_use]
    #[inline]
    pub const fn blend(bg: Self, fg: Self, alpha: u8) -> Self {
        if alpha == 0 {
            return bg;
        }
        if alpha == 255 {
            return Self::rgb(fg.r, fg.g, fg.b);
        }
        let a = alpha as u32;
        let inv = 255u32 - a;
        let r = div255_round(fg.r as u32 * a + bg.r as u32 * inv);
        let g = div255_round(fg.g as u32 * a + bg.g as u32 * inv);
        let b = div255_round(fg.b as u32 * a + bg.b as u32 * inv);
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

    /// Converts from 16-bit `Rgb565` back to `Color` using zero-division bit replication.
    #[must_use]
    #[inline]
    pub const fn from_rgb565(c: Rgb565) -> Self {
        let r5 = c.r5();
        let g6 = c.g6();
        let b5 = c.b5();
        let r = (r5 << 3) | (r5 >> 2);
        let g = (g6 << 2) | (g6 >> 4);
        let b = (b5 << 3) | (b5 >> 2);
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

    /// Pure integer alpha blending directly in 16-bit RGB565 using 32-bit SWAR packing
    /// (`00000gggggg00000rrrrr000000bbbbb`, zero branches, blends all 3 channels in parallel).
    #[must_use]
    #[inline]
    pub const fn blend(bg: Self, fg: Self, alpha: u8) -> Self {
        if alpha == 0 {
            return bg;
        }
        if alpha == 255 {
            return fg;
        }
        let a = (alpha as u32 + 4) >> 3; // 0..=32
        let inv = 32 - a;
        let bg32 = ((bg.0 as u32) | ((bg.0 as u32) << 16)) & 0x07E0_F81F;
        let fg32 = ((fg.0 as u32) | ((fg.0 as u32) << 16)) & 0x07E0_F81F;
        let res = ((fg32 * a + bg32 * inv) >> 5) & 0x07E0_F81F;
        Self((res | (res >> 16)) as u16)
    }
}

impl From<Rgb565> for Color {
    fn from(c: Rgb565) -> Self {
        Self::from_rgb565(c)
    }
}

/// Exact division-free rounding division by `255` for `x <= 65025`.
#[inline]
pub(crate) const fn div255_round(x: u32) -> u8 {
    let t = x + 128;
    ((t + (t >> 8)) >> 8) as u8
}

/// Exact division-free alpha multiplication `(a * b + 127) / 255`.
#[inline]
pub(crate) const fn mul_alpha_fast(a: u8, b: u8) -> u8 {
    if b == 255 {
        a
    } else if a == 255 {
        b
    } else {
        div255_round((a as u32) * (b as u32))
    }
}
