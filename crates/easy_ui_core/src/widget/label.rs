//! Zero-copy text label widgets (static `&'a str`, `DynamicLabel`, plus multi-line wrapping, ellipsis, and marquee scrolling).

use crate::geometry::{Point, Rect, Size};
use crate::layout::{LayoutCtx, RenderCtx};
use crate::render::{BuiltinFontMeasurer, FontProvider, Renderer, measure_text_with, render_box};
use crate::style::{FontId, Style, StyleRef, Styled, TextAlign};
use crate::widget::traits::Widget;

/// Text overflow and multi-line layout strategy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextOverflow {
    /// Clips single-line text at the container boundary (default).
    #[default]
    Clip,
    /// Truncates overflowing single-line text with `"..."`.
    Ellipsis,
    /// Wraps text across multiple lines to fit container width (supports `\n`, word-boundary wrapping for ASCII, and per-char wrapping for CJK).
    Wrap,
    /// Scrolls overflowing single-line text horizontally with brief pauses at both ends.
    Marquee,
}

#[derive(Clone, Copy, Debug)]
struct MarqueeState {
    offset_px: u32,
    max_scroll: u32,
    accum_ms: u32,
    pause_ms: u32,
    speed_px_s: u16,
}

impl MarqueeState {
    const PAUSE_DURATION_MS: u32 = 800;

    const fn new() -> Self {
        Self {
            offset_px: 0,
            max_scroll: 0,
            accum_ms: 0,
            pause_ms: Self::PAUSE_DURATION_MS,
            speed_px_s: 36,
        }
    }

    fn update_bounds(&mut self, text_w: u32, view_w: u32) {
        let next_max = text_w.saturating_sub(view_w);
        if next_max == 0 {
            self.max_scroll = 0;
            self.offset_px = 0;
            self.pause_ms = Self::PAUSE_DURATION_MS;
        } else {
            self.max_scroll = next_max;
            if self.offset_px > next_max {
                self.offset_px = 0;
            }
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        if self.max_scroll == 0 || dt_ms == 0 || self.speed_px_s == 0 {
            return false;
        }
        if self.pause_ms > 0 {
            self.pause_ms = self.pause_ms.saturating_sub(dt_ms);
            return false;
        }
        self.accum_ms = self.accum_ms.saturating_add(dt_ms);
        let step_ms = 1000u32 / u32::from(self.speed_px_s).max(1);
        let step_ms = step_ms.max(1);
        if self.accum_ms < step_ms {
            return false;
        }
        let delta_px = self.accum_ms / step_ms;
        self.accum_ms %= step_ms;

        if self.offset_px >= self.max_scroll {
            self.offset_px = 0;
            self.pause_ms = Self::PAUSE_DURATION_MS;
        } else {
            self.offset_px = self.offset_px.saturating_add(delta_px).min(self.max_scroll);
            if self.offset_px >= self.max_scroll {
                self.pause_ms = Self::PAUSE_DURATION_MS;
            }
        }
        true
    }
}

/// Computes the horizontal pixel advance of a single character in the given font.
#[inline]
fn char_advance(fonts: &dyn FontProvider, font: FontId, ch: char) -> u32 {
    let fallback = 8u32.saturating_mul(BuiltinFontMeasurer::scale(font));
    fonts.advance_x(font, ch).map_or(fallback, u32::from)
}

/// Zero-copy line wrapper that splits `text` into `&str` slices within `max_w` and invokes `emit` per line.
fn for_each_wrapped_line(
    fonts: &dyn FontProvider,
    font: FontId,
    text: &str,
    max_w: u32,
    mut emit: impl FnMut(&str),
) {
    if text.is_empty() {
        emit("");
        return;
    }
    let max_w = max_w.max(1);

    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            emit("");
            continue;
        }
        let mut line_start = 0usize;
        let mut line_w = 0u32;
        let mut last_space_byte: Option<usize> = None;

        for (byte_idx, ch) in raw_line.char_indices() {
            let cw = char_advance(fonts, font, ch);
            if line_w > 0 && line_w.saturating_add(cw) > max_w {
                // Break back to the last space only inside ASCII alphanumeric words; wrap CJK/punctuation in place
                if ch.is_ascii_alphanumeric()
                    && let Some(sp_idx) = last_space_byte
                    && sp_idx > line_start
                {
                    if let Some(slice) = raw_line.get(line_start..sp_idx) {
                        emit(slice);
                    }
                    line_start = sp_idx.saturating_add(1);
                    line_w = raw_line
                        .get(line_start..byte_idx)
                        .map_or(0, |s| measure_text_with(fonts, s, font).width);
                    last_space_byte = None;
                } else {
                    if let Some(slice) = raw_line.get(line_start..byte_idx) {
                        emit(slice);
                    }
                    line_start = byte_idx;
                    line_w = 0;
                    last_space_byte = None;
                }
            }
            if ch == ' ' {
                last_space_byte = Some(byte_idx);
            } else if !ch.is_ascii_alphanumeric() {
                // Clear previous ASCII space anchor on non-ASCII characters to avoid jumping across mixed CJK/English text
                last_space_byte = None;
            }
            line_w = line_w.saturating_add(cw);
        }

        if let Some(rest) = raw_line.get(line_start..) {
            emit(rest);
        }
    }
}

/// Measures text dimensions under the specified `TextOverflow` policy.
fn measure_with_overflow(
    fonts: &dyn FontProvider,
    font: FontId,
    text: &str,
    overflow: TextOverflow,
    available_w: u32,
    line_spacing: u16,
) -> Size {
    match overflow {
        TextOverflow::Clip | TextOverflow::Ellipsis | TextOverflow::Marquee => {
            let ts = measure_text_with(fonts, text, font);
            let w = if matches!(overflow, TextOverflow::Ellipsis | TextOverflow::Marquee) {
                ts.width.min(available_w)
            } else {
                ts.width
            };
            Size::new(w, ts.height)
        }
        TextOverflow::Wrap => {
            let line_h = u32::from(fonts.line_height(font));
            let mut max_line_w = 0u32;
            let mut line_count = 0u32;
            for_each_wrapped_line(fonts, font, text, available_w, |line| {
                let lw = measure_text_with(fonts, line, font).width;
                if lw > max_line_w {
                    max_line_w = lw;
                }
                line_count = line_count.saturating_add(1);
            });
            let total_h = if line_count == 0 {
                line_h
            } else {
                line_count
                    .saturating_mul(line_h)
                    .saturating_add(line_count.saturating_sub(1).saturating_mul(u32::from(line_spacing)))
            };
            Size::new(max_line_w.min(available_w), total_h)
        }
    }
}

#[inline]
const fn align_text_x(content: Rect, text_w: u32, align: TextAlign) -> i32 {
    let rem = content.size.width.saturating_sub(text_w);
    match align {
        TextAlign::Start => content.left(),
        TextAlign::Center => content.left().saturating_add((rem / 2) as i32),
        TextAlign::End => content.left().saturating_add(rem as i32),
    }
}

/// Unified text rendering helper supporting clipping, ellipsis, wrapping, marquee scrolling, and horizontal alignment.
#[allow(clippy::too_many_arguments)]
fn render_text_with_overflow<R: Renderer>(
    text: &str,
    content: Rect,
    font: FontId,
    color: crate::color::Color,
    text_align: TextAlign,
    overflow: TextOverflow,
    line_spacing: u16,
    marquee: &mut MarqueeState,
    ctx: &mut RenderCtx<'_, '_, R>,
) -> Result<(), R::Error> {
    if content.is_empty() {
        return Ok(());
    }
    let pushed = ctx.renderer.push_clip(content);

    match overflow {
        TextOverflow::Clip => {
            let ts = ctx.measure_text(text, font);
            let tx = align_text_x(content, ts.width, text_align);
            let ty = content
                .top()
                .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
            ctx.draw_text(Point::new(tx, ty), text, font, color)?;
        }
        TextOverflow::Ellipsis => {
            let ts = ctx.measure_text(text, font);
            let ty = content
                .top()
                .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
            if ts.width <= content.size.width {
                let tx = align_text_x(content, ts.width, text_align);
                ctx.draw_text(Point::new(tx, ty), text, font, color)?;
            } else {
                let dots = "...";
                let dots_w = ctx.measure_text(dots, font).width;
                let budget = content.size.width.saturating_sub(dots_w);
                let mut acc_w = 0u32;
                let mut cut_byte = 0usize;
                for (byte_idx, ch) in text.char_indices() {
                    let cw = char_advance(ctx.fonts, font, ch);
                    if acc_w.saturating_add(cw) > budget {
                        break;
                    }
                    acc_w = acc_w.saturating_add(cw);
                    cut_byte = byte_idx.saturating_add(ch.len_utf8());
                }
                if let Some(prefix) = text.get(..cut_byte) {
                    ctx.draw_text(Point::new(content.left(), ty), prefix, font, color)?;
                }
                ctx.draw_text(
                    Point::new(content.left().saturating_add(acc_w as i32), ty),
                    dots,
                    font,
                    color,
                )?;
            }
        }
        TextOverflow::Wrap => {
            let line_h = u32::from(ctx.fonts.line_height(font));
            let stride = line_h.saturating_add(u32::from(line_spacing));
            let mut cursor_y = content.top();
            let mut draw_err: Option<R::Error> = None;

            for_each_wrapped_line(ctx.fonts, font, text, content.size.width, |line| {
                if draw_err.is_some() || cursor_y >= content.bottom() {
                    return;
                }
                let tx = if text_align == TextAlign::Start {
                    content.left()
                } else {
                    let lw = ctx.measure_text(line, font).width;
                    align_text_x(content, lw, text_align)
                };
                if let Err(e) = ctx.draw_text(Point::new(tx, cursor_y), line, font, color) {
                    draw_err = Some(e);
                }
                cursor_y = cursor_y.saturating_add(stride as i32);
            });

            if let Some(e) = draw_err {
                if pushed {
                    ctx.renderer.pop_clip();
                }
                return Err(e);
            }
        }
        TextOverflow::Marquee => {
            let ts = ctx.measure_text(text, font);
            marquee.update_bounds(ts.width, content.size.width);
            let ty = content
                .top()
                .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
            let tx = if ts.width <= content.size.width {
                align_text_x(content, ts.width, text_align)
            } else {
                content.left().saturating_sub(marquee.offset_px as i32)
            };
            ctx.draw_text(Point::new(tx, ty), text, font, color)?;
        }
    }

    if pushed {
        ctx.renderer.pop_clip();
    }
    Ok(())
}

/// Static text label borrowing `&'a str` without copying, supporting wrapping, ellipsis, marquee,
/// and optional Flash-resident `&'static Style` (`Label::new_static`).
#[derive(Clone, Debug)]
pub struct Label<'a, S: StyleRef = Style> {
    text: &'a str,
    text_overflow: TextOverflow,
    line_spacing: Option<u16>,
    marquee: MarqueeState,
    style: S,
}

impl<'a> Label<'a, Style> {
    /// Creates a static text label with an inline mutable [`Style`].
    #[must_use]
    pub const fn new(text: &'a str) -> Self {
        Self {
            text,
            text_overflow: TextOverflow::Clip,
            line_spacing: None,
            marquee: MarqueeState::new(),
            style: Style::new(),
        }
    }
}

impl<'a> Label<'a, &'static Style> {
    /// Creates a static text label backed by a Flash-resident `&'static Style` pointer (saves ~56 B RAM per label on 32-bit MCUs).
    #[must_use]
    pub const fn new_static(text: &'a str, style: &'static Style) -> Self {
        Self {
            text,
            text_overflow: TextOverflow::Clip,
            line_spacing: None,
            marquee: MarqueeState::new(),
            style,
        }
    }
}

impl<'a, S: StyleRef> Label<'a, S> {
    /// Replaces the label's style with a Flash-resident `&'static Style` pointer (saves ~58 B RAM on 32-bit MCUs).
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Label<'a, &'static Style> {
        Label {
            text: self.text,
            text_overflow: self.text_overflow,
            line_spacing: self.line_spacing,
            marquee: self.marquee,
            style,
        }
    }

    /// Sets the text overflow policy (`Clip` / `Ellipsis` / `Wrap` / `Marquee`).
    #[must_use]
    pub const fn text_overflow(mut self, overflow: TextOverflow) -> Self {
        self.text_overflow = overflow;
        self
    }

    /// Shorthand to enable multi-line word/character wrapping.
    #[must_use]
    pub const fn wrap(mut self) -> Self {
        self.text_overflow = TextOverflow::Wrap;
        self
    }

    /// Shorthand to enable single-line ellipsis truncation (`...`).
    #[must_use]
    pub const fn ellipsis(mut self) -> Self {
        self.text_overflow = TextOverflow::Ellipsis;
        self
    }

    /// Shorthand to enable horizontal marquee scrolling.
    #[must_use]
    pub const fn marquee(mut self) -> Self {
        self.text_overflow = TextOverflow::Marquee;
        self
    }

    /// Sets the line spacing in pixels for multi-line mode (overrides inherited `line_spacing`).
    #[must_use]
    pub const fn line_spacing(mut self, px: u16) -> Self {
        self.line_spacing = Some(px);
        self
    }

    /// Sets the marquee scroll speed in pixels per second (default `36`).
    #[must_use]
    pub const fn marquee_speed(mut self, px_per_sec: u16) -> Self {
        self.marquee.speed_px_s = if px_per_sec == 0 { 1 } else { px_per_sec };
        self
    }
}

impl Styled for Label<'_, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for Label<'_, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let spacing = self
            .line_spacing
            .unwrap_or_else(|| u16::from(inherited.line_spacing));
        let pad_h = style.padding.horizontal();
        let pad_v = style.padding.vertical();
        let avail_w = style
            .width
            .resolve(available.width)
            .unwrap_or(available.width)
            .saturating_sub(pad_h);
        let text_size = measure_with_overflow(
            ctx.fonts,
            inherited.font,
            self.text,
            self.text_overflow,
            avail_w,
            spacing,
        );
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or_else(|| text_size.width.saturating_add(pad_h)),
            style
                .height
                .resolve(available.height)
                .unwrap_or_else(|| text_size.height.saturating_add(pad_v)),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        _state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if rect.intersect(ctx.renderer.raster_clip()).is_empty() {
            return Ok(());
        }
        let style = self.style.as_style();
        let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
        let inherited = ctx.inherited.inherit(style);
        let spacing = self
            .line_spacing
            .unwrap_or_else(|| u16::from(inherited.line_spacing));
        let color = inherited.resolved_text_color(ctx.theme);
        render_text_with_overflow(
            self.text,
            content,
            inherited.font,
            color,
            inherited.text_align,
            self.text_overflow,
            spacing,
            &mut self.marquee,
            ctx,
        )
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        if self.text_overflow == TextOverflow::Marquee {
            self.marquee.tick(dt_ms)
        } else {
            false
        }
    }
}

/// Dynamic data-bound label borrowing `&str` from `&State` (zero-copy, supports wrapping/ellipsis/marquee and `static_style`).
#[derive(Clone, Debug)]
pub struct DynamicLabel<State, S: StyleRef = Style> {
    getter: fn(&State) -> &str,
    text_overflow: TextOverflow,
    line_spacing: Option<u16>,
    marquee: MarqueeState,
    style: S,
}

impl<State> DynamicLabel<State, Style> {
    /// Creates a dynamic data-bound label.
    #[must_use]
    pub const fn new(getter: fn(&State) -> &str) -> Self {
        Self {
            getter,
            text_overflow: TextOverflow::Clip,
            line_spacing: None,
            marquee: MarqueeState::new(),
            style: Style::new(),
        }
    }
}

impl<State, S: StyleRef> DynamicLabel<State, S> {
    /// Replaces the label's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> DynamicLabel<State, &'static Style> {
        DynamicLabel {
            getter: self.getter,
            text_overflow: self.text_overflow,
            line_spacing: self.line_spacing,
            marquee: self.marquee,
            style,
        }
    }

    /// Sets the text overflow policy (`Clip` / `Ellipsis` / `Wrap` / `Marquee`).
    #[must_use]
    pub const fn text_overflow(mut self, overflow: TextOverflow) -> Self {
        self.text_overflow = overflow;
        self
    }

    /// Shorthand to enable multi-line word/character wrapping.
    #[must_use]
    pub const fn wrap(mut self) -> Self {
        self.text_overflow = TextOverflow::Wrap;
        self
    }

    /// Shorthand to enable single-line ellipsis truncation (`...`).
    #[must_use]
    pub const fn ellipsis(mut self) -> Self {
        self.text_overflow = TextOverflow::Ellipsis;
        self
    }

    /// Shorthand to enable horizontal marquee scrolling.
    #[must_use]
    pub const fn marquee(mut self) -> Self {
        self.text_overflow = TextOverflow::Marquee;
        self
    }

    /// Sets the line spacing in pixels for multi-line mode (overrides inherited `line_spacing`).
    #[must_use]
    pub const fn line_spacing(mut self, px: u16) -> Self {
        self.line_spacing = Some(px);
        self
    }

    /// Sets the marquee scroll speed in pixels per second (default `36`).
    #[must_use]
    pub const fn marquee_speed(mut self, px_per_sec: u16) -> Self {
        self.marquee.speed_px_s = if px_per_sec == 0 { 1 } else { px_per_sec };
        self
    }
}

impl<State> Styled for DynamicLabel<State, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for DynamicLabel<State, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let text = (self.getter)(state);
        let inherited = ctx.inherited.inherit(style);
        let spacing = self
            .line_spacing
            .unwrap_or_else(|| u16::from(inherited.line_spacing));
        let pad_h = style.padding.horizontal();
        let pad_v = style.padding.vertical();
        let avail_w = style
            .width
            .resolve(available.width)
            .unwrap_or(available.width)
            .saturating_sub(pad_h);
        let text_size = measure_with_overflow(
            ctx.fonts,
            inherited.font,
            text,
            self.text_overflow,
            avail_w,
            spacing,
        );
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or_else(|| text_size.width.saturating_add(pad_h)),
            style
                .height
                .resolve(available.height)
                .unwrap_or_else(|| text_size.height.saturating_add(pad_v)),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = self.style.as_style();
        let text = (self.getter)(state);
        let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
        let inherited = ctx.inherited.inherit(style);
        let spacing = self
            .line_spacing
            .unwrap_or_else(|| u16::from(inherited.line_spacing));
        let color = inherited.resolved_text_color(ctx.theme);
        render_text_with_overflow(
            text,
            content,
            inherited.font,
            color,
            inherited.text_align,
            self.text_overflow,
            spacing,
            &mut self.marquee,
            ctx,
        )
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        if self.text_overflow == TextOverflow::Marquee {
            self.marquee.tick(dt_ms)
        } else {
            false
        }
    }
}
