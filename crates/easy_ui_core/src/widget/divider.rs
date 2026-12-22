//! `Divider` horizontal/vertical separator widget.

use crate::geometry::{Rect, Size};
use crate::impl_styled;
use crate::layout::{LayoutCtx, RenderCtx};
use crate::render::Renderer;
use crate::style::{Axis, Style};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Horizontal or vertical divider widget.
pub struct Divider {
    axis: Axis,
    thickness: u16,
    color: Option<ColorValue>,
    style: Style,
}

impl Divider {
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

impl_styled!(Divider, style);

impl<State, Msg> Widget<State, Msg> for Divider {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let t = u32::from(self.thickness);
        match self.axis {
            Axis::Horizontal | Axis::Both => Size::new(
                self.style
                    .width
                    .resolve(available.width)
                    .unwrap_or(available.width),
                self.style
                    .height
                    .resolve(available.height)
                    .unwrap_or(t.saturating_add(self.style.padding.vertical())),
            ),
            Axis::Vertical => Size::new(
                self.style
                    .width
                    .resolve(available.width)
                    .unwrap_or(t.saturating_add(self.style.padding.horizontal())),
                self.style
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
        let content = rect.inset(self.style.padding);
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
