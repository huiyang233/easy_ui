//! Core style struct and inheritable style definitions (no color generics; supports `const fn` and zero-cost `Copy` reuse).

use crate::color::Color;
use crate::geometry::{Edges, Length, Px};
use crate::theme::{ColorToken, ColorValue, Theme};

/// Font identifier (the core crate does not bind to a specific font implementation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FontId(pub u16);

impl FontId {
    /// Small body font.
    pub const SMALL: Self = Self(0);
    /// Medium heading font.
    pub const MEDIUM: Self = Self(1);
}

/// Scroll axis direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Vertical scrolling only.
    #[default]
    Vertical,
    /// Horizontal scrolling only.
    Horizontal,
    /// Both vertical and horizontal scrolling.
    Both,
}

impl Axis {
    /// Returns whether vertical scrolling is allowed.
    #[must_use]
    pub const fn allows_vertical(self) -> bool {
        matches!(self, Self::Vertical | Self::Both)
    }

    /// Returns whether horizontal scrolling is allowed.
    #[must_use]
    pub const fn allows_horizontal(self) -> bool {
        matches!(self, Self::Horizontal | Self::Both)
    }
}

/// CSS-style overflow and scrolling policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Overflow {
    /// Clips content exceeding the container and disables scrolling.
    #[default]
    Hidden,
    /// Forces scrolling along the specified axis.
    Scroll(Axis),
    /// Automatically enables scrolling when content exceeds the viewport, disabling it when content fits.
    Auto(Axis),
}

impl Overflow {
    /// Returns the axis allowed for scrolling, if any.
    #[must_use]
    pub const fn axis(self) -> Option<Axis> {
        match self {
            Self::Hidden => None,
            Self::Scroll(axis) | Self::Auto(axis) => Some(axis),
        }
    }
}

/// Positioning mode (Flex flow or absolute positioning).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Position {
    /// Participates in the parent container's Flex flow layout.
    #[default]
    Flow,
    /// Positioned absolutely relative to the top-left of the parent's content area.
    Absolute {
        /// Relative X offset.
        x: i32,
        /// Relative Y offset.
        y: i32,
    },
}

/// Flex main-axis alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MainAlign {
    /// Align to the start.
    #[default]
    Start,
    /// Center along the main axis.
    Center,
    /// Align to the end.
    End,
    /// Align edges and distribute remaining space evenly between items.
    SpaceBetween,
}

/// Flex cross-axis alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CrossAlign {
    /// Align to the start.
    #[default]
    Start,
    /// Center along the cross axis.
    Center,
    /// Align to the end.
    End,
    /// Stretch to fill the cross axis.
    Stretch,
}

/// Border style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Border {
    /// Border width in pixels.
    pub width: u16,
    /// Border color.
    pub color: ColorValue,
}

impl Border {
    /// Constructs a border style.
    #[must_use]
    pub const fn new(width: u16, color: ColorValue) -> Self {
        Self { width, color }
    }
}

/// Common widget style (implements `Copy` and `const fn`; can be stored directly in Flash and shared across widgets).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    /// Width.
    pub width: Length,
    /// Height.
    pub height: Length,
    /// Positioning mode (flow or absolute).
    pub position: Position,
    /// Flex grow weight (`0` means no automatic expansion).
    pub flex_grow: u8,
    /// Inner padding.
    pub padding: Edges,
    /// Spacing between child items (applies to containers).
    pub gap: u16,
    /// Main-axis alignment (applies to containers).
    pub main_align: MainAlign,
    /// Cross-axis alignment (applies to containers).
    pub cross_align: CrossAlign,
    /// Overflow clipping and scrolling policy.
    pub overflow: Overflow,
    /// Background fill color (`None` means transparent).
    pub bg: Option<ColorValue>,
    /// Corner radius in pixels.
    pub radius: u16,
    /// Border style.
    pub border: Option<Border>,
    /// Text color (`None` inherits from parent).
    pub text_color: Option<ColorValue>,
    /// Font (`None` inherits from parent).
    pub font: Option<FontId>,
    /// Whether interaction is disabled (`Some(true)` inherits downward).
    pub disabled: Option<bool>,
}

impl Default for Style {
    fn default() -> Self {
        Self::new()
    }
}

impl Style {
    /// Creates a default empty style (usable in `const` declarations).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            width: Length::Auto,
            height: Length::Auto,
            position: Position::Flow,
            flex_grow: 0,
            padding: Edges::ZERO,
            gap: 0,
            main_align: MainAlign::Start,
            cross_align: CrossAlign::Start,
            overflow: Overflow::Hidden,
            bg: None,
            radius: 0,
            border: None,
            text_color: None,
            font: None,
            disabled: None,
        }
    }

    /// Sets the width.
    #[must_use]
    pub const fn width(mut self, width: Length) -> Self {
        self.width = width;
        self
    }

    /// Sets the height.
    #[must_use]
    pub const fn height(mut self, height: Length) -> Self {
        self.height = height;
        self
    }

    /// Sets a fixed pixel size.
    #[must_use]
    pub const fn size(mut self, width: Px, height: Px) -> Self {
        self.width = Length::Px(width.0);
        self.height = Length::Px(height.0);
        self
    }

    /// Sets absolute coordinates.
    #[must_use]
    pub const fn absolute(mut self, x: i32, y: i32) -> Self {
        self.position = Position::Absolute { x, y };
        self
    }

    /// Sets the flex grow weight.
    #[must_use]
    pub const fn flex_grow(mut self, grow: u8) -> Self {
        self.flex_grow = grow;
        self
    }

    /// Sets the inner padding.
    #[must_use]
    pub const fn padding(mut self, padding: Edges) -> Self {
        self.padding = padding;
        self
    }

    /// Sets spacing between child items in a container.
    #[must_use]
    pub const fn gap(mut self, gap: Px) -> Self {
        self.gap = gap.0;
        self
    }

    /// Sets main-axis alignment.
    #[must_use]
    pub const fn main_align(mut self, align: MainAlign) -> Self {
        self.main_align = align;
        self
    }

    /// Sets cross-axis alignment.
    #[must_use]
    pub const fn cross_align(mut self, align: CrossAlign) -> Self {
        self.cross_align = align;
        self
    }

    /// Sets the overflow and scrolling policy.
    #[must_use]
    pub const fn overflow(mut self, overflow: Overflow) -> Self {
        self.overflow = overflow;
        self
    }

    /// Sets the background color.
    #[must_use]
    pub const fn bg(mut self, color: ColorValue) -> Self {
        self.bg = Some(color);
        self
    }

    /// Sets a semantic theme background color token.
    #[must_use]
    pub const fn bg_token(mut self, token: ColorToken) -> Self {
        self.bg = Some(ColorValue::Token(token));
        self
    }

    /// Sets the corner radius.
    #[must_use]
    pub const fn radius(mut self, radius: u16) -> Self {
        self.radius = radius;
        self
    }

    /// Sets the border.
    #[must_use]
    pub const fn border(mut self, width: u16, color: ColorValue) -> Self {
        self.border = Some(Border::new(width, color));
        self
    }

    /// Sets the text color (inherited by child widgets).
    #[must_use]
    pub const fn text_color(mut self, color: ColorValue) -> Self {
        self.text_color = Some(color);
        self
    }

    /// Sets the font (inherited by child widgets).
    #[must_use]
    pub const fn font(mut self, font: FontId) -> Self {
        self.font = Some(font);
        self
    }

    /// Sets the disabled state (inherited by child widgets).
    #[must_use]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = Some(disabled);
        self
    }
}

/// Lightweight inheritable style passed down the call stack (zero heap allocation, zero-copy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InheritedStyle {
    /// Currently effective text color.
    pub text_color: ColorValue,
    /// Currently effective font.
    pub font: FontId,
    /// Whether interaction is currently disabled.
    pub disabled: bool,
}

impl Default for InheritedStyle {
    fn default() -> Self {
        Self::root()
    }
}

impl InheritedStyle {
    /// Default inherited style at the root node.
    #[must_use]
    pub const fn root() -> Self {
        Self {
            text_color: ColorValue::Token(ColorToken::Text),
            font: FontId::SMALL,
            disabled: false,
        }
    }

    /// Merges the current node's local style to produce the inherited style passed to children.
    #[must_use]
    pub const fn inherit(self, style: &Style) -> Self {
        Self {
            text_color: match style.text_color {
                Some(c) => c,
                None => self.text_color,
            },
            font: match style.font {
                Some(f) => f,
                None => self.font,
            },
            disabled: match style.disabled {
                Some(d) => d,
                None => self.disabled,
            },
        }
    }

    /// Resolves the final text color against the current theme.
    #[must_use]
    pub const fn resolved_text_color(self, theme: &Theme) -> Color {
        if self.disabled {
            theme.color(ColorToken::TextMuted)
        } else {
            self.text_color.resolve(theme)
        }
    }
}
