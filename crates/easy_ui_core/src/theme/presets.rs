//! Semantic color tokens and built-in light/dark/monochrome theme presets (generic-free, cross-display).

use crate::color::Color;

/// Semantic theme color palette identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorToken {
    /// Page background color.
    Background,
    /// Card / container surface color.
    Surface,
    /// Secondary / recessed surface color (input tracks, nested cards, table headers).
    SurfaceAlt,
    /// Primary accent color (primary buttons, selected items).
    Primary,
    /// Foreground text color on `Primary`.
    OnPrimary,
    /// Default body text color.
    Text,
    /// Secondary/muted hint text color.
    TextMuted,
    /// Border line color.
    Border,
    /// Focus highlight ring color.
    FocusRing,
    /// Positive / online / healthy status color.
    Success,
    /// Caution / warning / high-temp status color.
    Warning,
    /// Error / fault / danger status color.
    Danger,
}

/// Style color value: supports semantic theme tokens, fixed colors, or translucent state-layer overlays over a base color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorValue {
    /// Binds to a semantic theme color token.
    Token(ColorToken),
    /// Fixed custom color (supports alpha channel).
    Custom(Color),
    /// Overlays a translucent color onto a base color (e.g., highlight on focus / darken on press, adapting to any background and theme).
    Overlay {
        /// Foreground overlay color.
        color: Color,
        /// Overlay opacity (`0..=255`).
        alpha: u8,
    },
}

impl ColorValue {
    /// Convenience constructor for a translucent overlay color.
    #[must_use]
    pub const fn overlay(color: Color, alpha: u8) -> Self {
        Self::Overlay { color, alpha }
    }

    /// Resolves to a concrete `Color`.
    #[must_use]
    pub const fn resolve(self, theme: &Theme) -> Color {
        match self {
            Self::Token(token) => theme.color(token),
            Self::Custom(c) => c,
            Self::Overlay { color, alpha } => {
                Color::blend(theme.color(ColorToken::Surface), color, alpha)
            }
        }
    }

    /// Resolves against the specified `base` color (`Overlay` blends directly over `base`).
    #[must_use]
    pub const fn resolve_over(self, base: Color, theme: &Theme) -> Color {
        match self {
            Self::Token(token) => theme.color(token),
            Self::Custom(c) => {
                let a = c.alpha();
                if a == 255 {
                    c
                } else {
                    Color::blend(base, c, a)
                }
            }
            Self::Overlay { color, alpha } => Color::blend(base, color, alpha),
        }
    }
}

impl From<ColorToken> for ColorValue {
    fn from(token: ColorToken) -> Self {
        Self::Token(token)
    }
}

impl From<Color> for ColorValue {
    fn from(color: Color) -> Self {
        Self::Custom(color)
    }
}

/// Unified theme configuration (generic-free; directly compatible with desktop, RGB565 color LCDs, and monochrome OLEDs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Page background color.
    pub background: Color,
    /// Container surface color.
    pub surface: Color,
    /// Secondary / recessed surface color.
    pub surface_alt: Color,
    /// Primary accent color.
    pub primary: Color,
    /// Foreground text on primary accent.
    pub on_primary: Color,
    /// Default body text color.
    pub text: Color,
    /// Secondary/muted text color.
    pub text_muted: Color,
    /// Border color.
    pub border: Color,
    /// Focus highlight ring color.
    pub focus_ring: Color,
    /// Success / healthy status color.
    pub success: Color,
    /// Warning / caution status color.
    pub warning: Color,
    /// Danger / error status color.
    pub danger: Color,
    /// Translucent overlay tint rendered while an interactive widget/item is actively pressed.
    pub pressed_overlay: Color,
}

impl Theme {
    /// Returns the concrete color for a semantic token.
    #[must_use]
    pub const fn color(&self, token: ColorToken) -> Color {
        match token {
            ColorToken::Background => self.background,
            ColorToken::Surface => self.surface,
            ColorToken::SurfaceAlt => self.surface_alt,
            ColorToken::Primary => self.primary,
            ColorToken::OnPrimary => self.on_primary,
            ColorToken::Text => self.text,
            ColorToken::TextMuted => self.text_muted,
            ColorToken::Border => self.border,
            ColorToken::FocusRing => self.focus_ring,
            ColorToken::Success => self.success,
            ColorToken::Warning => self.warning,
            ColorToken::Danger => self.danger,
        }
    }

    /// Light theme (for desktop and RGB565 color displays).
    #[must_use]
    pub const fn light() -> Self {
        Self {
            background: Color::rgb(244, 246, 250),
            surface: Color::rgb(255, 255, 255),
            surface_alt: Color::rgb(235, 239, 246),
            primary: Color::rgb(37, 99, 235),
            on_primary: Color::WHITE,
            text: Color::rgb(24, 32, 46),
            text_muted: Color::rgb(107, 114, 128),
            border: Color::rgb(209, 217, 226),
            focus_ring: Color::rgb(249, 115, 22),
            success: Color::rgb(22, 163, 74),
            warning: Color::rgb(217, 119, 6),
            danger: Color::rgb(220, 38, 38),
            pressed_overlay: Color::rgba(0, 0, 0, 28),
        }
    }

    /// Dark theme (for desktop and RGB565 color displays).
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            background: Color::rgb(17, 24, 39),
            surface: Color::rgb(31, 41, 55),
            surface_alt: Color::rgb(42, 54, 72),
            primary: Color::rgb(59, 130, 246),
            on_primary: Color::WHITE,
            text: Color::rgb(243, 244, 246),
            text_muted: Color::rgb(156, 163, 175),
            border: Color::rgb(55, 65, 81),
            focus_ring: Color::rgb(56, 189, 248),
            success: Color::rgb(34, 197, 94),
            warning: Color::rgb(245, 158, 11),
            danger: Color::rgb(239, 68, 68),
            pressed_overlay: Color::rgba(255, 255, 255, 32),
        }
    }

    /// High-contrast monochrome theme (for 128x64 monochrome OLEDs).
    #[must_use]
    pub const fn mono() -> Self {
        Self {
            background: Color::BLACK,
            surface: Color::BLACK,
            surface_alt: Color::BLACK,
            primary: Color::WHITE,
            on_primary: Color::BLACK,
            text: Color::WHITE,
            text_muted: Color::WHITE,
            border: Color::WHITE,
            focus_ring: Color::WHITE,
            success: Color::WHITE,
            warning: Color::WHITE,
            danger: Color::WHITE,
            pressed_overlay: Color::WHITE,
        }
    }
}
