//! Core style structs, container layout style, visual state overrides, and zero-cost `StyleRef` abstraction.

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
    /// Large display / title font.
    pub const LARGE: Self = Self(2);
    /// Extra-large hero / numeric readout font.
    pub const XLARGE: Self = Self(3);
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

/// Anchor point used by [`Position::Absolute`] for resolution-independent overlays and badges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Anchor {
    /// Relative to top-left corner of parent content box.
    #[default]
    TopLeft,
    /// Horizontally centered along the top edge.
    TopCenter,
    /// Relative to top-right corner.
    TopRight,
    /// Vertically centered along the left edge.
    CenterLeft,
    /// Centered in both axes.
    Center,
    /// Vertically centered along the right edge.
    CenterRight,
    /// Relative to bottom-left corner.
    BottomLeft,
    /// Horizontally centered along the bottom edge.
    BottomCenter,
    /// Relative to bottom-right corner.
    BottomRight,
}

/// Positioning mode (Flex flow or anchored absolute positioning using compact `i16` offsets).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Position {
    /// Participates in the parent container's Flex flow layout.
    #[default]
    Flow,
    /// Positioned absolutely relative to an [`Anchor`] inside the parent's content box.
    Absolute {
        /// Reference anchor inside the parent content box.
        anchor: Anchor,
        /// Relative X offset in pixels.
        x: i16,
        /// Relative Y offset in pixels.
        y: i16,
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
    /// Distribute remaining space around each item (half-sized outer margins).
    SpaceAround,
    /// Distribute remaining space equally between items and outer edges.
    SpaceEvenly,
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

/// Widget visibility and layout participation mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Visibility {
    /// Normal layout, rendering, and input interaction.
    #[default]
    Visible,
    /// Keeps its layout box, but skips rendering and input/focus.
    Hidden,
    /// Excluded from layout, rendering, and input/focus (takes zero space).
    Gone,
}

/// Horizontal text alignment within a widget's content box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// Left / start aligned.
    #[default]
    Start,
    /// Horizontally centered.
    Center,
    /// Right / end aligned.
    End,
}

/// Direction of a two-stop linear gradient background.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GradientDir {
    /// Left to right.
    Horizontal,
    /// Top to bottom.
    #[default]
    Vertical,
}

/// Widget background fill: either a solid color or a pure-integer two-stop linear gradient.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Background {
    /// Single solid fill color.
    Solid(ColorValue),
    /// Linear two-color gradient interpolated in pure integer math.
    Gradient {
        /// Start color (left for horizontal, top for vertical).
        start: ColorValue,
        /// End color (right for horizontal, bottom for vertical).
        end: ColorValue,
        /// Gradient axis direction.
        dir: GradientDir,
    },
}

impl Background {
    /// Creates a solid background fill.
    #[must_use]
    pub const fn solid(color: ColorValue) -> Self {
        Self::Solid(color)
    }

    /// Creates a linear two-color gradient background.
    #[must_use]
    pub const fn gradient(start: ColorValue, end: ColorValue, dir: GradientDir) -> Self {
        Self::Gradient { start, end, dir }
    }

    /// Resolves a representative solid color (for overlays/fallbacks, uses `start` for gradients).
    #[must_use]
    pub const fn resolve_primary_color(self, theme: &Theme) -> Color {
        match self {
            Self::Solid(c) => c.resolve(theme),
            Self::Gradient { start, .. } => start.resolve(theme),
        }
    }

    /// Alias for [`Background::resolve_primary_color`].
    #[must_use]
    pub const fn resolve(self, theme: &Theme) -> Color {
        self.resolve_primary_color(theme)
    }
}

impl From<ColorValue> for Background {
    #[inline]
    fn from(value: ColorValue) -> Self {
        Self::Solid(value)
    }
}

impl From<ColorToken> for Background {
    #[inline]
    fn from(token: ColorToken) -> Self {
        Self::Solid(ColorValue::Token(token))
    }
}

impl From<Color> for Background {
    #[inline]
    fn from(color: Color) -> Self {
        Self::Solid(ColorValue::Custom(color))
    }
}

/// Compact 1-byte bitmask selecting which sides of a [`Border`] are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BorderSides(u8);

impl BorderSides {
    /// No border sides.
    pub const NONE: Self = Self(0);
    /// Top edge.
    pub const TOP: Self = Self(0b0001);
    /// Right edge.
    pub const RIGHT: Self = Self(0b0010);
    /// Bottom edge.
    pub const BOTTOM: Self = Self(0b0100);
    /// Left edge.
    pub const LEFT: Self = Self(0b1000);
    /// Top and bottom edges.
    pub const HORIZONTAL: Self = Self(0b0101);
    /// Left and right edges.
    pub const VERTICAL: Self = Self(0b1010);
    /// All four edges.
    pub const ALL: Self = Self(0b1111);

    /// Combines two side bitmasks.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `true` if all bits in `other` are set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns `true` when all four sides are enabled.
    #[must_use]
    pub const fn is_all(self) -> bool {
        self.0 == Self::ALL.0
    }

    /// Returns `true` when no sides are enabled.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl Default for BorderSides {
    fn default() -> Self {
        Self::ALL
    }
}

/// Border style supporting full rounded outlines as well as individual edge borders (`BorderSides`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Border {
    /// Border width in pixels (`0..=255`).
    pub width: u8,
    /// Border color.
    pub color: ColorValue,
    /// Which sides of the border to render (defaults to [`BorderSides::ALL`]).
    pub sides: BorderSides,
}

impl Border {
    /// Constructs a four-sided border style (clamps widths above `u8::MAX`).
    #[must_use]
    pub const fn new(width: u16, color: ColorValue) -> Self {
        Self {
            width: if width > u8::MAX as u16 {
                u8::MAX
            } else {
                width as u8
            },
            color,
            sides: BorderSides::ALL,
        }
    }

    /// Constructs a border restricted to specific [`BorderSides`].
    #[must_use]
    pub const fn with_sides(width: u16, color: ColorValue, sides: BorderSides) -> Self {
        Self {
            width: if width > u8::MAX as u16 {
                u8::MAX
            } else {
                width as u8
            },
            color,
            sides,
        }
    }
}

/// Container-only Flex layout and scrolling configuration (Plan A two-layer separation).
///
/// Kept out of [`Style`] so leaf widgets (`Label`, `Image`, `Button`, etc.) neither pay
/// RAM for container layout fields nor expose meaningless `.gap()` / `.overflow()` methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayoutStyle {
    /// Spacing between child items in pixels.
    pub gap: u16,
    /// Main-axis alignment.
    pub main_align: MainAlign,
    /// Cross-axis alignment.
    pub cross_align: CrossAlign,
    /// Overflow clipping and scrolling policy.
    pub overflow: Overflow,
}

impl Default for LayoutStyle {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutStyle {
    /// Creates the default container layout style.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            gap: 0,
            main_align: MainAlign::Start,
            cross_align: CrossAlign::Start,
            overflow: Overflow::Hidden,
        }
    }

    /// Sets spacing between child items.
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

    /// Sets overflow and scrolling policy.
    #[must_use]
    pub const fn overflow(mut self, overflow: Overflow) -> Self {
        self.overflow = overflow;
        self
    }
}

/// Lightweight visual override applied during interactive states (`focused`, `pressed`, `disabled`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VisualOverride {
    /// Optional background color / state-layer overlay override.
    pub bg: Option<ColorValue>,
    /// Optional text color override.
    pub text_color: Option<ColorValue>,
    /// Optional border override.
    pub border: Option<Border>,
}

impl VisualOverride {
    /// Empty override (inherits base widget style unchanged).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bg: None,
            text_color: None,
            border: None,
        }
    }

    /// Extracts visual fields (`bg`, `text_color`, `border`) from a [`Style`].
    #[must_use]
    pub const fn from_style(style: Style) -> Self {
        Self {
            bg: match style.bg {
                Some(Background::Solid(c)) => Some(c),
                Some(Background::Gradient { start, .. }) => Some(start),
                None => None,
            },
            text_color: style.text_color,
            border: style.border,
        }
    }

    /// Sets the background color / overlay override.
    #[must_use]
    pub const fn bg(mut self, color: ColorValue) -> Self {
        self.bg = Some(color);
        self
    }

    /// Sets the text color override.
    #[must_use]
    pub const fn text_color(mut self, color: ColorValue) -> Self {
        self.text_color = Some(color);
        self
    }

    /// Sets the border override.
    #[must_use]
    pub const fn border(mut self, border: Border) -> Self {
        self.border = Some(border);
        self
    }

    /// Returns `true` if no fields are overridden.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.bg.is_none() && self.text_color.is_none() && self.border.is_none()
    }
}

/// Flash-friendly (`const`) bundle of visual state overrides for interactive widgets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateStyles {
    /// Visual override when focused.
    pub focused: VisualOverride,
    /// Visual override when pressed.
    pub pressed: VisualOverride,
    /// Visual override when disabled.
    pub disabled: VisualOverride,
}

impl StateStyles {
    /// Creates an empty state-style bundle.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            focused: VisualOverride::new(),
            pressed: VisualOverride::new(),
            disabled: VisualOverride::new(),
        }
    }

    /// Sets the focused-state visual override.
    #[must_use]
    pub const fn focused(mut self, v: VisualOverride) -> Self {
        self.focused = v;
        self
    }

    /// Sets the pressed-state visual override.
    #[must_use]
    pub const fn pressed(mut self, v: VisualOverride) -> Self {
        self.pressed = v;
        self
    }

    /// Sets the disabled-state visual override.
    #[must_use]
    pub const fn disabled(mut self, v: VisualOverride) -> Self {
        self.disabled = v;
        self
    }
}

/// Zero-overhead abstraction allowing widgets to hold either an inline [`Style`] or a
/// Flash-resident `&'static Style` pointer (4 bytes in RAM on 32-bit MCUs).
pub trait StyleRef {
    /// Borrows the underlying [`Style`].
    fn as_style(&self) -> &Style;
}

impl StyleRef for Style {
    #[inline]
    fn as_style(&self) -> &Style {
        self
    }
}

impl StyleRef for &'static Style {
    #[inline]
    fn as_style(&self) -> &Style {
        self
    }
}

#[inline]
const fn clamp_i16(v: i32) -> i16 {
    if v > i16::MAX as i32 {
        i16::MAX
    } else if v < i16::MIN as i32 {
        i16::MIN
    } else {
        v as i16
    }
}

/// Common widget style (implements `Copy` and `const fn`; compact `<= 64` bytes, storable in Flash).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    /// Width.
    pub width: Length,
    /// Height.
    pub height: Length,
    /// Inner padding.
    pub padding: Edges,
    /// Positioning mode (flow or anchored absolute).
    pub position: Position,
    /// Background fill (solid color or two-stop linear gradient; `None` = transparent).
    pub bg: Option<Background>,
    /// Border style (supports full rounded border or single-side [`BorderSides`]).
    pub border: Option<Border>,
    /// Text color (`None` inherits from parent).
    pub text_color: Option<ColorValue>,
    /// Font (`None` inherits from parent).
    pub font: Option<FontId>,
    /// Corner radius in pixels.
    pub radius: u16,
    /// Flex grow weight (`0` means no automatic expansion).
    pub flex_grow: u8,
    /// When `true` and `flex_grow > 0`, treats main-axis flex basis as `0` (CSS `flex: <grow>`).
    pub flex_basis_zero: bool,
    /// Whether interaction is disabled (`Some(true)` inherits downward).
    pub disabled: Option<bool>,
    /// Visibility and layout participation (`Visible` / `Hidden` / `Gone`).
    pub visibility: Visibility,
    /// Horizontal text alignment (`None` inherits from parent).
    pub text_align: Option<TextAlign>,
    /// Extra vertical spacing between wrapped text lines in pixels (`None` inherits from parent).
    pub line_spacing: Option<u8>,
    /// Per-child cross-axis alignment override inside a Flex container.
    pub align_self: Option<CrossAlign>,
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
            padding: Edges::ZERO,
            position: Position::Flow,
            bg: None,
            border: None,
            text_color: None,
            font: None,
            radius: 0,
            flex_grow: 0,
            flex_basis_zero: false,
            disabled: None,
            visibility: Visibility::Visible,
            text_align: None,
            line_spacing: None,
            align_self: None,
        }
    }

    /// Merges `other` on top of `self` (`const fn`): any non-default / `Some` field in `other`
    /// overrides the corresponding field in `self`, enabling composable `const` style presets.
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        Self {
            width: match other.width {
                Length::Auto => self.width,
                w => w,
            },
            height: match other.height {
                Length::Auto => self.height,
                h => h,
            },
            padding: if other.padding.top == 0
                && other.padding.right == 0
                && other.padding.bottom == 0
                && other.padding.left == 0
            {
                self.padding
            } else {
                other.padding
            },
            position: match other.position {
                Position::Flow => self.position,
                p => p,
            },
            bg: match other.bg {
                Some(b) => Some(b),
                None => self.bg,
            },
            border: match other.border {
                Some(b) => Some(b),
                None => self.border,
            },
            text_color: match other.text_color {
                Some(c) => Some(c),
                None => self.text_color,
            },
            font: match other.font {
                Some(f) => Some(f),
                None => self.font,
            },
            radius: if other.radius != 0 {
                other.radius
            } else {
                self.radius
            },
            flex_grow: if other.flex_grow != 0 {
                other.flex_grow
            } else {
                self.flex_grow
            },
            flex_basis_zero: if other.flex_grow != 0 {
                other.flex_basis_zero
            } else if other.flex_basis_zero {
                true
            } else {
                self.flex_basis_zero
            },
            disabled: match other.disabled {
                Some(d) => Some(d),
                None => self.disabled,
            },
            visibility: match other.visibility {
                Visibility::Visible => self.visibility,
                v => v,
            },
            text_align: match other.text_align {
                Some(a) => Some(a),
                None => self.text_align,
            },
            line_spacing: match other.line_spacing {
                Some(s) => Some(s),
                None => self.line_spacing,
            },
            align_self: match other.align_self {
                Some(a) => Some(a),
                None => self.align_self,
            },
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

    /// Sets top-left absolute coordinates (clamped to `i16`).
    #[must_use]
    pub const fn absolute(mut self, x: i32, y: i32) -> Self {
        self.position = Position::Absolute {
            anchor: Anchor::TopLeft,
            x: clamp_i16(x),
            y: clamp_i16(y),
        };
        self
    }

    /// Sets anchored absolute positioning.
    #[must_use]
    pub const fn absolute_anchored(mut self, anchor: Anchor, x: i16, y: i16) -> Self {
        self.position = Position::Absolute { anchor, x, y };
        self
    }

    /// Sets the flex grow weight (adds remaining parent space on top of measured size).
    #[must_use]
    pub const fn flex_grow(mut self, grow: u8) -> Self {
        self.flex_grow = grow;
        self
    }

    /// Sets the flex grow weight with a zero main-axis basis (CSS `flex: <grow>` shorthand).
    ///
    /// Splits parent main-axis space strictly in proportion to each sibling's `flex` weight
    /// without needing `.width(0.px())` in a `Row` or `.height(0.px())` in a `Column`.
    #[must_use]
    pub const fn flex(mut self, grow: u8) -> Self {
        self.flex_grow = grow;
        self.flex_basis_zero = grow > 0;
        self
    }

    /// Sets the inner padding.
    #[must_use]
    pub const fn padding(mut self, padding: Edges) -> Self {
        self.padding = padding;
        self
    }

    /// Sets a solid background color.
    #[must_use]
    pub const fn bg(mut self, color: ColorValue) -> Self {
        self.bg = Some(Background::Solid(color));
        self
    }

    /// Sets a semantic theme background color token.
    #[must_use]
    pub const fn bg_token(mut self, token: ColorToken) -> Self {
        self.bg = Some(Background::Solid(ColorValue::Token(token)));
        self
    }

    /// Sets a two-color linear gradient background.
    #[must_use]
    pub const fn bg_gradient(
        mut self,
        start: ColorValue,
        end: ColorValue,
        dir: GradientDir,
    ) -> Self {
        self.bg = Some(Background::Gradient { start, end, dir });
        self
    }

    /// Sets the corner radius.
    #[must_use]
    pub const fn radius(mut self, radius: u16) -> Self {
        self.radius = radius;
        self
    }

    /// Sets a four-sided border.
    #[must_use]
    pub const fn border(mut self, width: u16, color: ColorValue) -> Self {
        self.border = Some(Border::new(width, color));
        self
    }

    /// Sets a border restricted to specific [`BorderSides`].
    #[must_use]
    pub const fn border_sides(mut self, width: u16, color: ColorValue, sides: BorderSides) -> Self {
        self.border = Some(Border::with_sides(width, color, sides));
        self
    }

    /// Sets a bottom-only border (convenient for list separators and active tab bars).
    #[must_use]
    pub const fn border_bottom(mut self, width: u16, color: ColorValue) -> Self {
        self.border = Some(Border::with_sides(width, color, BorderSides::BOTTOM));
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

    /// Sets widget visibility (`Visible` / `Hidden` / `Gone`).
    #[must_use]
    pub const fn visibility(mut self, visibility: Visibility) -> Self {
        self.visibility = visibility;
        self
    }

    /// Sets horizontal text alignment (inherited by child widgets).
    #[must_use]
    pub const fn text_align(mut self, align: TextAlign) -> Self {
        self.text_align = Some(align);
        self
    }

    /// Sets extra line spacing for wrapped text in pixels (inherited by child widgets).
    #[must_use]
    pub const fn line_spacing(mut self, spacing: u8) -> Self {
        self.line_spacing = Some(spacing);
        self
    }

    /// Overrides the parent Flex container's `cross_align` for this child.
    #[must_use]
    pub const fn align_self(mut self, align: CrossAlign) -> Self {
        self.align_self = Some(align);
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
    /// Currently effective horizontal text alignment.
    pub text_align: TextAlign,
    /// Extra line spacing in pixels for multi-line wrapped text.
    pub line_spacing: u8,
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
            text_align: TextAlign::Start,
            line_spacing: 2,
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
            text_align: match style.text_align {
                Some(a) => a,
                None => self.text_align,
            },
            line_spacing: match style.line_spacing {
                Some(s) => s,
                None => self.line_spacing,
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
