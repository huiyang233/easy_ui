//! `Divider` horizontal/vertical separator widget.

use crate::geometry::{Rect, Size};
use crate::layout::{LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::{Axis, Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Horizontal or vertical divider widget (supports `.static_style(&'static Style)`).
pub struct Divider<S: StyleRef = Style> {
    axis: Axis,
    thickness: u16,
    color: Option<ColorValue>,
    style: S,
}

impl Divider<Style> {
    /// Creates a horizontal divider (spans parent width by default, `1px` thick).
    #[must_use]
    pub const fn horizontal() -> Self {
        Self {
            axis: Axis::Horizontal,
            thickness: 1,
            color: None,
            style: Style::new(),
        }
    }

    /// Creates a vertical divider (spans parent height by default, `1px` thick).
    #[must_use]
    pub const fn vertical() -> Self {
        Self {
            axis: Axis::Vertical,
            thickness: 1,
            color: None,
            style: Style::new(),
        }
    }
}

impl<S: StyleRef> Divider<S> {
    /// Replaces the divider's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Divider<&'static Style> {
        Divider {
            axis: self.axis,
            thickness: self.thickness,
            color: self.color,
            style,
        }
    }

    /// Sets the divider thickness in pixels.
    #[must_use]
    pub const fn thickness(mut self, px: u16) -> Self {
        self.thickness = if px == 0 { 1 } else { px };
        self
    }

    /// Sets the divider color (defaults to `ColorToken::Border`).
    #[must_use]
    pub fn color(mut self, color: impl Into<ColorValue>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl Styled for Divider<Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Divider<S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let t = u32::from(self.thickness);
        match self.axis {
            Axis::Horizontal | Axis::Both => Size::new(
                style
                    .width
                    .resolve(available.width)
                    .unwrap_or(available.width),
                style
                    .height
                    .resolve(available.height)
                    .unwrap_or(t.saturating_add(style.padding.vertical())),
            ),
            Axis::Vertical => Size::new(
                style
                    .width
                    .resolve(available.width)
                    .unwrap_or(t.saturating_add(style.padding.horizontal())),
                style
                    .height
                    .resolve(available.height)
                    .unwrap_or(available.height),
            ),
        }
    }

    fn render<R: Renderer>(
        &mut self,
        _state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let content = rect.inset(self.style.as_style().padding);
        let color = self
            .color
            .map(|c| c.resolve(ctx.theme))
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Border));
        let t = u32::from(self.thickness);

        let line_rect = match self.axis {
            Axis::Horizontal | Axis::Both => {
                let y = content
                    .top()
                    .saturating_add((content.size.height.saturating_sub(t) / 2) as i32);
                Rect::new(content.left(), y, content.size.width, t)
            }
            Axis::Vertical => {
                let x = content
                    .left()
                    .saturating_add((content.size.width.saturating_sub(t) / 2) as i32);
                Rect::new(x, content.top(), t, content.size.height)
            }
        };

        ctx.renderer.fill_rect_alpha(line_rect, color)
    }
}
