//! Real-time `Chart` (line/area chart with grid & auto-scale) and compact `Sparkline` widgets (`no_std`, zero-copy).

use crate::color::Color;
use crate::geometry::{Edges, Point, Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Real-time line/area chart widget reading `&[i32]` samples directly from `State` (zero-copy, supports `.static_style(&'static Style)`).
pub struct Chart<State, S: StyleRef = Style> {
    data_fn: fn(&State) -> &[i32],
    min_val: Option<i32>,
    max_val: Option<i32>,
    line_color: Option<Color>,
    line_width: u16,
    show_grid: bool,
    show_dots: bool,
    fill_area: bool,
    style: S,
}

impl<State> Chart<State, Style> {
    /// Creates a new line chart bound to a zero-copy sample slice in `State`.
    #[must_use]
    pub const fn new(data_fn: fn(&State) -> &[i32]) -> Self {
        Self {
            data_fn,
            min_val: None,
            max_val: None,
            line_color: None,
            line_width: 2,
            show_grid: true,
            show_dots: false,
            fill_area: true,
            style: Style::new()
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6)
                .padding(Edges::all(6)),
        }
    }
}

impl<State, S: StyleRef> Chart<State, S> {
    /// Replaces the chart's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Chart<State, &'static Style> {
        Chart {
            data_fn: self.data_fn,
            min_val: self.min_val,
            max_val: self.max_val,
            line_color: self.line_color,
            line_width: self.line_width,
            show_grid: self.show_grid,
            show_dots: self.show_dots,
            fill_area: self.fill_area,
            style,
        }
    }

    /// Sets a fixed Y-axis range `[min, max]` (when unset, auto-scales to current data).
    #[must_use]
    pub const fn range(mut self, min: i32, max: i32) -> Self {
        self.min_val = Some(min);
        self.max_val = Some(max);
        self
    }

    /// Sets a custom curve color (defaults to `ColorToken::Primary`).
    #[must_use]
    pub const fn line_color(mut self, color: Color) -> Self {
        self.line_color = Some(color);
        self
    }

    /// Sets the stroke width in pixels (default `2`).
    #[must_use]
    pub const fn line_width(mut self, width: u16) -> Self {
        self.line_width = width;
        self
    }

    /// Toggles subtle horizontal reference grid lines (default `true`).
    #[must_use]
    pub const fn show_grid(mut self, show: bool) -> Self {
        self.show_grid = show;
        self
    }

    /// Toggles circular markers at each sample point (default `false`).
    #[must_use]
    pub const fn show_dots(mut self, show: bool) -> Self {
        self.show_dots = show;
        self
    }

    /// Toggles translucent area shading beneath the curve (default `true`).
    #[must_use]
    pub const fn fill_area(mut self, fill: bool) -> Self {
        self.fill_area = fill;
        self
    }
}

impl<State> Styled for Chart<State, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

#[derive(Clone, Copy)]
struct ChartDrawOpts {
    min_opt: Option<i32>,
    max_opt: Option<i32>,
    line_color: Color,
    line_width: u16,
    show_grid: bool,
    show_dots: bool,
    fill_area: bool,
}

fn render_chart_series<R: Renderer>(
    samples: &[i32],
    content: Rect,
    opts: ChartDrawOpts,
    ctx: &mut RenderCtx<'_, '_, R>,
) -> Result<(), R::Error> {
    if content.size.width < 2 || content.size.height < 2 {
        return Ok(());
    }

    if opts.show_grid {
        let grid_col = ctx.theme.color(ColorToken::Border);
        let grid_alpha = Color::rgba(grid_col.r, grid_col.g, grid_col.b, 90);
        for i in 1..4i32 {
            let gy = content
                .top()
                .saturating_add(((content.size.height as i32) * i) / 4);
            ctx.renderer.fill_rect_alpha(
                Rect::new(content.left(), gy, content.size.width, 1),
                grid_alpha,
            )?;
        }
    }

    if samples.len() < 2 {
        return Ok(());
    }

    let (min_v, max_v) = match (opts.min_opt, opts.max_opt) {
        (Some(lo), Some(hi)) => (lo, hi),
        _ => {
            let mut lo = i32::MAX;
            let mut hi = i32::MIN;
            for &v in samples {
                if v < lo {
                    lo = v;
                }
                if v > hi {
                    hi = v;
                }
            }
            if lo == hi {
                (lo.saturating_sub(1), hi.saturating_add(1))
            } else {
                (lo, hi)
            }
        }
    };
    let span = i64::from(max_v).saturating_sub(i64::from(min_v)).max(1);
    let w_span = i64::from(content.size.width.saturating_sub(1));
    let h_span = i64::from(content.size.height.saturating_sub(1));
    let n_minus_1 = (samples.len().saturating_sub(1)) as i64;

    let sample_point = |idx: usize, val: i32| -> Point {
        let clamped = val.clamp(min_v, max_v);
        let x = content
            .left()
            .saturating_add(((idx as i64 * w_span) / n_minus_1) as i32);
        let norm_y = ((i64::from(clamped) - i64::from(min_v)) * h_span) / span;
        let y = content
            .bottom()
            .saturating_sub(1)
            .saturating_sub(norm_y as i32);
        Point::new(x, y)
    };

    let area_col = Color::rgba(opts.line_color.r, opts.line_color.g, opts.line_color.b, 42);
    let clip = ctx.renderer.raster_clip();
    let mut prev: Option<Point> = None;
    for (idx, &val) in samples.iter().enumerate() {
        let pt = sample_point(idx, val);
        if let Some(p0) = prev {
            if opts.fill_area && pt.x > p0.x {
                let dx = pt.x - p0.x;
                let dy = pt.y - p0.y;
                let x_start = p0.x.max(clip.left());
                let x_end = pt.x.min(clip.right());
                for x in x_start..x_end {
                    let y = p0.y + ((x - p0.x) * dy) / dx;
                    let fill_h = content.bottom().saturating_sub(y).max(0) as u32;
                    if fill_h > 0 {
                        ctx.renderer
                            .fill_rect_alpha(Rect::new(x, y, 1, fill_h), area_col)?;
                    }
                }
            }
            ctx.renderer
                .draw_line(p0, pt, opts.line_width, opts.line_color)?;
        }
        prev = Some(pt);
    }

    if opts.show_dots {
        let dot_r = opts.line_width.max(2);
        for (idx, &val) in samples.iter().enumerate() {
            let pt = sample_point(idx, val);
            ctx.renderer
                .draw_circle(pt, dot_r, Some(opts.line_color), None)?;
        }
    }
    Ok(())
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Chart<State, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(80),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let content = render_box(ctx.renderer, rect, self.style.as_style(), ctx.theme)?;
        let samples = (self.data_fn)(state);
        let color = self
            .line_color
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Primary));
        render_chart_series(
            samples,
            content,
            ChartDrawOpts {
                min_opt: self.min_val,
                max_opt: self.max_val,
                line_color: color,
                line_width: self.line_width,
                show_grid: self.show_grid,
                show_dots: self.show_dots,
                fill_area: self.fill_area,
            },
            ctx,
        )
    }

    fn handle_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }
}

/// Compact borderless inline mini-chart (`Sparkline`, supports `.static_style(&'static Style)`).
pub struct Sparkline<State, S: StyleRef = Style> {
    inner: Chart<State, S>,
}

impl<State> Sparkline<State, Style> {
    /// Creates a borderless compact sparkline bound to `&[i32]` samples in `State`.
    #[must_use]
    pub const fn new(data_fn: fn(&State) -> &[i32]) -> Self {
        Self {
            inner: Chart {
                data_fn,
                min_val: None,
                max_val: None,
                line_color: None,
                line_width: 2,
                show_grid: false,
                show_dots: false,
                fill_area: true,
                style: Style::new(),
            },
        }
    }
}

impl<State, S: StyleRef> Sparkline<State, S> {
    /// Replaces the sparkline's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Sparkline<State, &'static Style> {
        Sparkline {
            inner: self.inner.static_style(style),
        }
    }

    /// Sets a fixed Y-axis range `[min, max]`.
    #[must_use]
    pub const fn range(mut self, min: i32, max: i32) -> Self {
        self.inner.min_val = Some(min);
        self.inner.max_val = Some(max);
        self
    }

    /// Sets the curve color.
    #[must_use]
    pub const fn color(mut self, color: Color) -> Self {
        self.inner.line_color = Some(color);
        self
    }

    /// Sets the stroke width in pixels.
    #[must_use]
    pub const fn line_width(mut self, width: u16) -> Self {
        self.inner.line_width = width;
        self
    }

    /// Toggles translucent area shading beneath the sparkline.
    #[must_use]
    pub const fn fill_area(mut self, fill: bool) -> Self {
        self.inner.fill_area = fill;
        self
    }
}

impl<State> Styled for Sparkline<State, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.inner.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.inner.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Sparkline<State, S> {
    fn widget_style(&self) -> &Style {
        self.inner.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.inner.style.as_style();
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(28),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        <Chart<State, S> as Widget<State, Msg>>::render(&mut self.inner, state, rect, ctx)
    }

    fn handle_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }
}
