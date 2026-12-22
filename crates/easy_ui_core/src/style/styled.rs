//! Unified `Styled` trait and `impl_styled!` macro to avoid handwriting style setters on every widget.

use crate::geometry::{Edges, Length, Px};
use crate::style::types::{
    Axis, Border, CrossAlign, FontId, MainAlign, Overflow, Position, Style,
};
use crate::theme::{ColorToken, ColorValue};

/// Provides a unified API for replacing (`.style()`) and partially modifying (`.overflow()`, `.bg()`, etc.) styles across all widgets.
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

    /// Sets absolute positioning.
    #[must_use]
    fn absolute(mut self, x: i32, y: i32) -> Self {
        self.style_mut().position = Position::Absolute { x, y };
        self
    }

    /// Sets the flex grow weight.
    #[must_use]
    fn flex_grow(mut self, grow: u8) -> Self {
        self.style_mut().flex_grow = grow;
        self
    }

    /// Sets the inner padding.
    #[must_use]
    fn padding(mut self, padding: Edges) -> Self {
        self.style_mut().padding = padding;
        self
    }

    /// Sets the spacing between child items.
    #[must_use]
    fn gap(mut self, gap: Px) -> Self {
        self.style_mut().gap = gap.0;
        self
    }

    /// Sets main-axis alignment.
    #[must_use]
    fn main_align(mut self, align: MainAlign) -> Self {
        self.style_mut().main_align = align;
        self
    }

    /// Sets cross-axis alignment.
    #[must_use]
    fn cross_align(mut self, align: CrossAlign) -> Self {
        self.style_mut().cross_align = align;
        self
    }

    /// Sets the overflow clipping and scrolling policy (CSS `overflow` style).
    #[must_use]
    fn overflow(mut self, overflow: Overflow) -> Self {
        self.style_mut().overflow = overflow;
        self
    }

    /// Convenience toggle: enables or disables vertical scrolling.
    #[must_use]
    fn scrollable(mut self, enabled: bool) -> Self {
        self.style_mut().overflow = if enabled {
            Overflow::Auto(Axis::Vertical)
        } else {
            Overflow::Hidden
        };
        self
    }

    /// Sets the background color (accepts `ColorToken`, `Color`, or `ColorValue::overlay`).
    #[must_use]
    fn bg(mut self, color: impl Into<ColorValue>) -> Self {
        self.style_mut().bg = Some(color.into());
        self
    }

    /// Sets the corner border radius.
    #[must_use]
    fn radius(mut self, radius: u16) -> Self {
        self.style_mut().radius = radius;
        self
    }

    /// Sets the border style.
    #[must_use]
    fn border(mut self, width: u16, color: impl Into<ColorValue>) -> Self {
        self.style_mut().border = Some(Border::new(width, color.into()));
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
