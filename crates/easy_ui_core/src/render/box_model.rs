//! Unified box-model rendering helper: shared background, border radius, border, and padding calculation for all built-in and custom widgets.

use crate::geometry::Rect;
use crate::render::renderer::Renderer;
use crate::style::Style;
use crate::theme::Theme;

/// Renders the generic box model (background + radius + border) and returns the inner content `Rect` after subtracting `padding`.
pub fn render_box<R: Renderer>(
    renderer: &mut R,
    rect: Rect,
    style: &Style,
    theme: &Theme,
) -> Result<Rect, R::Error> {
    let fill = style.bg.map(|c| c.resolve(theme));
    let border = style.border.map(|b| (b.width, b.color.resolve(theme)));

    if fill.is_some() || border.is_some() {
        renderer.draw_rounded_rect(rect, style.radius, fill, border)?;
    }

    Ok(rect.inset(style.padding))
}
