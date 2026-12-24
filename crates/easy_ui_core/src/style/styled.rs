//! Unified `Styled`, `ContainerStyled`, and `ScrollStyled` traits + declarative impl macros.

use crate::geometry::{Edges, Length, Px};
use crate::style::types::{
    Anchor, Axis, Background, Border, BorderSides, CrossAlign, FontId, GradientDir, LayoutStyle,
    MainAlign, Overflow, Position, Style, TextAlign, Visibility,
};
use crate::theme::{ColorToken, ColorValue};

/// Provides a unified API for replacing (`.style()`) and partially modifying visual & box styles
/// across all widgets.
pub trait Styled: Sized {
    /// Returns a mutable reference to the inner style.
    fn style_mut(&mut self) -> &mut Style;

    /// Returns an immutable reference to the inner style.
    fn style_ref(&self) -> &Style;

    /// Replaces the entire widget style.
    #[must_use]
    fn style(mut self, style: Style) -> Self {
        *self.style_mut() = style;
        self
    }

    /// Merges `override_style` on top of the current style (only explicit fields override).
    #[must_use]
    fn merge_style(mut self, override_style: Style) -> Self {
        let merged = self.style_ref().merge(override_style);
        *self.style_mut() = merged;
        self
    }

    /// Sets the width.
    #[must_use]
    fn width(mut self, width: impl Into<Length>) -> Self {
        self.style_mut().width = width.into();
        self
    }

    /// Sets the height.
    #[must_use]
    fn height(mut self, height: impl Into<Length>) -> Self {
        self.style_mut().height = height.into();
        self
    }

    /// Sets a fixed pixel width and height.
    #[must_use]
    fn size(mut self, width: Px, height: Px) -> Self {
        let s = self.style_mut();
        s.width = Length::Px(width.0);
        s.height = Length::Px(height.0);
        self
    }

    /// Sets top-left absolute positioning.
    #[must_use]
    fn absolute(mut self, x: i32, y: i32) -> Self {
        let cx = x.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let cy = y.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        self.style_mut().position = Position::Absolute {
            anchor: Anchor::TopLeft,
            x: cx,
            y: cy,
        };
        self
    }

    /// Sets anchored absolute positioning.
    #[must_use]
    fn absolute_anchored(mut self, anchor: Anchor, x: i16, y: i16) -> Self {
        self.style_mut().position = Position::Absolute { anchor, x, y };
        self
    }

    /// Sets the flex grow weight (adds remaining parent space on top of measured size).
    #[must_use]
    fn flex_grow(mut self, grow: u8) -> Self {
        self.style_mut().flex_grow = grow;
        self
    }

    /// Sets flex grow weight with a zero main-axis basis (CSS `flex: <grow>` shorthand).
    ///
    /// Distributes parent main-axis space proportionally across siblings without requiring
    /// `.width(0.px())` in a `Row` or `.height(0.px())` in a `Column`.
    #[must_use]
    fn flex(mut self, grow: u8) -> Self {
        let s = self.style_mut();
        s.flex_grow = grow;
        s.flex_basis_zero = grow > 0;
        self
    }

    /// Sets the inner padding.
    #[must_use]
    fn padding(mut self, padding: Edges) -> Self {
        self.style_mut().padding = padding;
        self
    }

    /// Sets the background fill (accepts `ColorToken`, `Color`, `ColorValue`, or `Background`).
    #[must_use]
    fn bg(mut self, background: impl Into<Background>) -> Self {
        self.style_mut().bg = Some(background.into());
        self
    }

    /// Sets a two-color linear gradient background.
    #[must_use]
    fn bg_gradient(
        mut self,
        start: impl Into<ColorValue>,
        end: impl Into<ColorValue>,
        dir: GradientDir,
    ) -> Self {
        self.style_mut().bg = Some(Background::Gradient {
            start: start.into(),
            end: end.into(),
            dir,
        });
        self
    }

    /// Sets the corner border radius.
    #[must_use]
    fn radius(mut self, radius: u16) -> Self {
        self.style_mut().radius = radius;
        self
    }

    /// Sets a four-sided border style.
    #[must_use]
    fn border(mut self, width: u16, color: impl Into<ColorValue>) -> Self {
        self.style_mut().border = Some(Border::new(width, color.into()));
        self
    }

    /// Sets a border restricted to specific [`BorderSides`].
    #[must_use]
    fn border_sides(
        mut self,
        width: u16,
        color: impl Into<ColorValue>,
        sides: BorderSides,
    ) -> Self {
        self.style_mut().border = Some(Border::with_sides(width, color.into(), sides));
        self
    }

    /// Sets a bottom-only border.
    #[must_use]
    fn border_bottom(mut self, width: u16, color: impl Into<ColorValue>) -> Self {
        self.style_mut().border = Some(Border::with_sides(width, color.into(), BorderSides::BOTTOM));
        self
    }

    /// Sets the text color (inherited by child widgets).
    #[must_use]
    fn text_color(mut self, color: impl Into<ColorValue>) -> Self {
        self.style_mut().text_color = Some(color.into());
        self
    }

    /// Convenience helper to bind a semantic theme text color token.
    #[must_use]
    fn text_token(mut self, token: ColorToken) -> Self {
        self.style_mut().text_color = Some(ColorValue::Token(token));
        self
    }

    /// Sets the font (inherited by child widgets).
    #[must_use]
    fn font(mut self, font: FontId) -> Self {
        self.style_mut().font = Some(font);
        self
    }

    /// Sets the disabled state (inherited by child widgets).
    #[must_use]
    fn disabled(mut self, disabled: bool) -> Self {
        self.style_mut().disabled = Some(disabled);
        self
    }

    /// Sets widget visibility (`Visible`, `Hidden`, or `Gone`).
    #[must_use]
    fn visibility(mut self, visibility: Visibility) -> Self {
        self.style_mut().visibility = visibility;
        self
    }

    /// Sets horizontal text alignment (inherited by child widgets).
    #[must_use]
    fn text_align(mut self, align: TextAlign) -> Self {
        self.style_mut().text_align = Some(align);
        self
    }

    /// Sets extra vertical spacing between wrapped text lines in pixels (inherited by child widgets).
    #[must_use]
    fn line_spacing(mut self, spacing: u8) -> Self {
        self.style_mut().line_spacing = Some(spacing);
        self
    }

    /// Overrides the parent Flex container's `cross_align` for this child.
    #[must_use]
    fn align_self(mut self, align: CrossAlign) -> Self {
        self.style_mut().align_self = Some(align);
        self
    }
}

/// Scrolling configuration trait implemented only by scrollable containers (`Flex`, `ListView`, `CustomListView`).
pub trait ScrollStyled: Sized {
    /// Returns a mutable reference to the overflow policy.
    fn overflow_mut(&mut self) -> &mut Overflow;

    /// Returns the current overflow policy.
    fn overflow_ref(&self) -> Overflow;

    /// Sets the overflow clipping and scrolling policy.
    #[must_use]
    fn overflow(mut self, overflow: Overflow) -> Self {
        *self.overflow_mut() = overflow;
        self
    }

    /// Convenience toggle: enables or disables vertical scrolling.
    #[must_use]
    fn scrollable(mut self, enabled: bool) -> Self {
        *self.overflow_mut() = if enabled {
            Overflow::Auto(Axis::Vertical)
        } else {
            Overflow::Hidden
        };
        self
    }
}

/// Flex container layout trait implemented only by layout containers (`Flex` / `Column` / `Row` / `Container`).
pub trait ContainerStyled: Sized {
    /// Returns a mutable reference to the container layout style.
    fn layout_style_mut(&mut self) -> &mut LayoutStyle;

    /// Returns an immutable reference to the container layout style.
    fn layout_style_ref(&self) -> &LayoutStyle;

    /// Replaces the entire container layout style.
    #[must_use]
    fn layout_style(mut self, layout: LayoutStyle) -> Self {
        *self.layout_style_mut() = layout;
        self
    }

    /// Sets spacing between child items.
    #[must_use]
    fn gap(mut self, gap: Px) -> Self {
        self.layout_style_mut().gap = gap.0;
        self
    }

    /// Sets main-axis alignment.
    #[must_use]
    fn main_align(mut self, align: MainAlign) -> Self {
        self.layout_style_mut().main_align = align;
        self
    }

    /// Sets cross-axis alignment.
    #[must_use]
    fn cross_align(mut self, align: CrossAlign) -> Self {
        self.layout_style_mut().cross_align = align;
        self
    }
}

/// Implements the `Styled` trait for a custom widget in one line, immediately exposing all chained style methods.
#[macro_export]
macro_rules! impl_styled {
    ($name:ident, $field:ident) => {
        impl $crate::style::Styled for $name {
            #[inline]
            fn style_mut(&mut self) -> &mut $crate::style::Style {
                &mut self.$field
            }

            #[inline]
            fn style_ref(&self) -> &$crate::style::Style {
                &self.$field
            }
        }
    };
    ($name:ident < $($gen:tt),* >, $field:ident $(where $($wh:tt)*)?) => {
        impl<$($gen),*> $crate::style::Styled for $name<$($gen),*>
        $(where $($wh)*)?
        {
            #[inline]
            fn style_mut(&mut self) -> &mut $crate::style::Style {
                &mut self.$field
            }

            #[inline]
            fn style_ref(&self) -> &$crate::style::Style {
                &self.$field
            }
        }
    };
}
