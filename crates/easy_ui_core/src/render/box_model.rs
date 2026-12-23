//! Unified box-model rendering helper: shared background (solid or linear gradient),
//! border radius, full or single-side borders, and padding calculation for all widgets.

use crate::geometry::Rect;
use crate::render::renderer::Renderer;
use crate::style::{Background, Style};
use crate::theme::Theme;

/// Renders the generic box model (background + radius + border) and returns the inner content `Rect` after subtracting `padding`.
pub fn render_box<R: Renderer>(
    renderer: &mut R,
    rect: Rect,
    style: &Style,
    theme: &Theme,
) -> Result<Rect, R::Error> {
    let full_border = style.border.and_then(|b| {
        if b.width > 0 && b.sides.is_all() {
            Some((u16::from(b.width), b.color.resolve(theme)))
        } else {
            None
        }
    });

    match style.bg {
        Some(Background::Solid(c)) => {
            renderer.draw_rounded_rect(rect, style.radius, Some(c.resolve(theme)), full_border)?;
        }
        Some(Background::Gradient { start, end, dir }) => {
            renderer.draw_gradient_rounded_rect(
                rect,
                style.radius,
                start.resolve(theme),
                end.resolve(theme),
                dir,
                full_border,
            )?;
        }
        None => {
            if full_border.is_some() {
                renderer.draw_rounded_rect(rect, style.radius, None, full_border)?;
            }
        }
    }

    if let Some(b) = style.border
        && b.width > 0
        && !b.sides.is_all()
        && !b.sides.is_empty()
    {
        renderer.draw_border_sides(rect, u16::from(b.width), b.color.resolve(theme), b.sides)?;
    }

    Ok(rect.inset(style.padding))
}
