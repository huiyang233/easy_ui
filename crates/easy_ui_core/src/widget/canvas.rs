//! `Canvas` widget and local-coordinate drawing API (circles, lines, polylines, rounded rects, text, pixels, and pointer interaction).

use core::marker::PhantomData;

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{FontProvider, Renderer, draw_text_with, measure_text_with, render_box};
use crate::style::{FontId, Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue, Theme};
use crate::widget::traits::Widget;

/// Canvas drawing context (all coordinates are relative to the content top-left `(0, 0)` and clipped to bounds).
pub struct CanvasPainter<'a, R: Renderer> {
    origin: Point,
    size: Size,
    theme: &'a Theme,
    fonts: &'a dyn FontProvider,
    renderer: &'a mut R,
}

impl<'a, R: Renderer> CanvasPainter<'a, R> {
    /// Internal constructor shared by `Canvas` and `CustomListView`.
    pub(crate) fn new(
        origin: Point,
        size: Size,
        theme: &'a Theme,
        fonts: &'a dyn FontProvider,
        renderer: &'a mut R,
    ) -> Self {
        Self {
            origin,
            size,
            theme,
            fonts,
            renderer,
        }
    }

    /// Returns the width and height of the drawable canvas area.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }

    /// Returns the active theme for reading semantic color tokens.
    #[must_use]
    pub const fn theme(&self) -> &Theme {
        self.theme
    }

    /// Converts local canvas coordinates to screen coordinates.
    #[inline]
    const fn to_screen(&self, local: Point) -> Point {
        self.origin.offset(local.x, local.y)
    }

    /// Clears the entire canvas with the specified color.
    pub fn clear(&mut self, color: Color) -> Result<(), R::Error> {
        self.renderer
            .fill_rect_alpha(Rect::from_origin_size(self.origin, self.size), color)
    }

    /// Draws a single pixel.
    pub fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), R::Error> {
        self.renderer.draw_pixel(self.to_screen(pos), color)
    }

    /// Blends a single pixel with the specified alpha (`0..=255`).
    pub fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), R::Error> {
        self.renderer.blend_pixel(self.to_screen(pos), color, alpha)
    }

    /// Fills a rectangle (supports semi-transparent colors).
    pub fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), R::Error> {
        self.renderer
            .fill_rect_alpha(rect.translate(self.origin.x, self.origin.y), color)
    }

    /// Draws a hollow rectangle border.
    pub fn draw_border(&mut self, rect: Rect, width: u16, color: Color) -> Result<(), R::Error> {
        self.renderer
            .draw_border(rect.translate(self.origin.x, self.origin.y), width, color)
    }

    /// Draws a 256-level anti-aliased rounded rectangle with optional fill and border.
    pub fn draw_rounded_rect(
        &mut self,
        rect: Rect,
        radius: u16,
        fill: Option<Color>,
        border: Option<(u16, Color)>,
    ) -> Result<(), R::Error> {
        self.renderer.draw_rounded_rect(
            rect.translate(self.origin.x, self.origin.y),
            radius,
            fill,
            border,
        )
    }

    /// Draws a 256-level anti-aliased circle with optional fill and border.
    pub fn draw_circle(
        &mut self,
        center: Point,
        radius: u16,
        fill: Option<Color>,
        border: Option<(u16, Color)>,
    ) -> Result<(), R::Error> {
        self.renderer
            .draw_circle(self.to_screen(center), radius, fill, border)
    }

    /// Draws a 256-level anti-aliased line segment with arbitrary width and optional alpha.
    pub fn draw_line(
        &mut self,
        p0: Point,
        p1: Point,
        width: u16,
        color: Color,
    ) -> Result<(), R::Error> {
        self.renderer
            .draw_line(self.to_screen(p0), self.to_screen(p1), width, color)
    }

    /// Draws a continuous polyline (ideal for handwriting strokes, waveforms, and line charts).
    pub fn draw_polyline(
        &mut self,
        points: &[Point],
        width: u16,
        color: Color,
    ) -> Result<(), R::Error> {
        for pair in points.windows(2) {
            if let (Some(&a), Some(&b)) = (pair.first(), pair.get(1)) {
                self.draw_line(a, b, width, color)?;
            }
        }
        Ok(())
    }

    /// Measures text dimensions in pixels.
    #[must_use]
    pub fn measure_text(&self, text: &str, font: FontId) -> Size {
        measure_text_with(self.fonts, text, font)
    }

    /// Draws anti-aliased text (supports CJK fonts and transparent colors).
    pub fn draw_text(
        &mut self,
        pos: Point,
        text: &str,
        font: FontId,
        color: Color,
    ) -> Result<(), R::Error> {
        draw_text_with(
            self.renderer,
            self.fonts,
            self.to_screen(pos),
            text,
            font,
            color,
        )
    }
}

/// Custom canvas painting trait generic over renderer backend `R` for zero-cost abstraction.
pub trait CanvasPaint<State> {
    /// Performs custom drawing within the canvas content area.
    fn paint<R: Renderer>(
        &self,
        state: &State,
        painter: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error>;
}

/// Interactive canvas widget supporting custom drawing, local-coordinate pointer callbacks, and `.static_style(&'static Style)`.
pub struct Canvas<State, Msg, P, S: StyleRef = Style> {
    painter: P,
    on_pointer: Option<fn(PointerEvent) -> Option<Msg>>,
    style: S,
    _marker: PhantomData<fn(&State) -> Msg>,
}

impl<State, Msg, P> Canvas<State, Msg, P, Style> {
    /// Creates a canvas widget with default card border and corner radius.
    #[must_use]
    pub const fn new(painter: P) -> Self {
        Self {
            painter,
            on_pointer: None,
            style: Style::new()
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(8),
            _marker: PhantomData,
        }
    }
}

impl<State, Msg, P, S: StyleRef> Canvas<State, Msg, P, S> {
    /// Replaces the canvas's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Canvas<State, Msg, P, &'static Style> {
        Canvas {
            painter: self.painter,
            on_pointer: self.on_pointer,
            style,
            _marker: PhantomData,
        }
    }

    /// Binds a pointer callback with `PointerEvent` coordinates automatically translated to local `(0, 0)`.
    #[must_use]
    pub const fn on_pointer(mut self, f: fn(PointerEvent) -> Option<Msg>) -> Self {
        self.on_pointer = Some(f);
        self
    }
}

impl<State, Msg, P> Styled for Canvas<State, Msg, P, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, P, S: StyleRef> Widget<State, Msg> for Canvas<State, Msg, P, S>
where
    P: CanvasPaint<State>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        Size::new(
            style.width.resolve(available.width).unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(120),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let content = render_box(ctx.renderer, rect, self.style.as_style(), ctx.theme)?;
        let pushed = ctx.renderer.push_clip(content);

        let mut painter =
            CanvasPainter::new(content.origin, content.size, ctx.theme, ctx.fonts, ctx.renderer);
        self.painter.paint(state, &mut painter)?;

        if pushed {
            ctx.renderer.pop_clip();
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        _state: &mut State,
        rect: Rect,
        event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let Some(handler) = self.on_pointer else {
            return EventResult::Ignored;
        };
        let UiEvent::Pointer(pe) = event else {
            return EventResult::Ignored;
        };
        let content = rect.inset(self.style.as_style().padding);
        let to_local = |p: Point| {
            Point::new(
                p.x.saturating_sub(content.left()),
                p.y.saturating_sub(content.top()),
            )
        };

        let (local_event, consume) = match pe {
            PointerEvent::PressDown(p) if content.contains(p) => {
                (PointerEvent::PressDown(to_local(p)), true)
            }
            PointerEvent::PressUp(p) if content.contains(p) => {
                (PointerEvent::PressUp(to_local(p)), false)
            }
            PointerEvent::Click(p) if content.contains(p) => {
                (PointerEvent::Click(to_local(p)), false)
            }
            PointerEvent::LongPress(p) if content.contains(p) => {
                (PointerEvent::LongPress(to_local(p)), false)
            }
            PointerEvent::LongPressRepeat(p) if content.contains(p) => {
                (PointerEvent::LongPressRepeat(to_local(p)), false)
            }
            PointerEvent::DragStart { start, current } if content.contains(start) => (
                PointerEvent::DragStart {
                    start: to_local(start),
                    current: to_local(current),
                },
                true,
            ),
            PointerEvent::DragMove {
                start,
                current,
                delta,
            } if content.contains(start) => (
                PointerEvent::DragMove {
                    start: to_local(start),
                    current: to_local(current),
                    delta,
                },
                true,
            ),
            PointerEvent::DragEnd {
                start,
                end,
                total_delta,
            } if content.contains(start) => (
                PointerEvent::DragEnd {
                    start: to_local(start),
                    end: to_local(end),
                    total_delta,
                },
                true,
            ),
            PointerEvent::Cancel => (PointerEvent::Cancel, false),
            _ => return EventResult::Ignored,
        };

        match handler(local_event) {
            Some(msg) => EventResult::Emit(msg),
            None if consume => EventResult::Consumed,
            None => EventResult::Ignored,
        }
    }
}
