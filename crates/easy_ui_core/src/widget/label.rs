//! Zero-copy text label widgets (static `&'a str`, `DynamicLabel`, `FormatLabel`, plus multi-line wrapping, ellipsis, and zero-cost optional marquee scrolling).

use crate::geometry::{CompactRect, Point, Rect, Size};
use crate::layout::{LayoutCtx, RenderCtx};
use crate::render::{
    BuiltinFontMeasurer, DirtyRegion, FontProvider, Renderer, measure_text_with, render_box,
};
use crate::style::{FontId, Style, StyleRef, Styled, TextAlign};
use crate::widget::text_input::TextBuf;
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

/// Zero-sized marquee slot for non-scrolling labels (0 bytes RAM overhead).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoMarquee;

/// Compact marquee scroll state (18 bytes RAM, allocated only when `.marquee()` is called).
#[derive(Clone, Copy, Debug)]
pub struct MarqueeState {
    offset_px: u16,
    max_scroll: u16,
    accum_ms: u16,
    pause_ms: u16,
    speed_px_s: u16,
    last_rect: CompactRect,
}

impl Default for MarqueeState {
    fn default() -> Self {
        Self::new()
    }
}

impl MarqueeState {
    const PAUSE_DURATION_MS: u16 = 800;

    /// Creates a new marquee animation state (default speed `36` px/s).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            offset_px: 0,
            max_scroll: 0,
            accum_ms: 0,
            pause_ms: Self::PAUSE_DURATION_MS,
            speed_px_s: 36,
            last_rect: CompactRect::ZERO,
        }
    }

    fn update_bounds(&mut self, text_w: u32, view_w: u32, rect: Rect) {
        self.last_rect = CompactRect::from_rect(rect);
        let next_max = text_w.saturating_sub(view_w).min(u32::from(u16::MAX)) as u16;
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
        let dt = dt_ms.min(u32::from(u16::MAX)) as u16;
        if self.pause_ms > 0 {
            self.pause_ms = self.pause_ms.saturating_sub(dt);
            return false;
        }
        let accum = u32::from(self.accum_ms).saturating_add(dt_ms);
        let step_ms = (1000u32 / u32::from(self.speed_px_s).max(1)).max(1);
        if accum < step_ms {
            self.accum_ms = accum.min(u32::from(u16::MAX)) as u16;
            return false;
        }
        let delta_px = (accum / step_ms).min(u32::from(u16::MAX)) as u16;
        self.accum_ms = (accum % step_ms) as u16;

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

    const fn next_tick_in_ms(&self) -> Option<u32> {
        if self.max_scroll == 0 || self.speed_px_s == 0 {
            return None;
        }
        if self.pause_ms > 0 {
            return Some(self.pause_ms as u32);
        }
        let step_ms = 1000u32 / (self.speed_px_s as u32);
        let step_ms = if step_ms == 0 { 1 } else { step_ms };
        let rem = step_ms.saturating_sub(self.accum_ms as u32);
        Some(if rem == 0 { 1 } else { rem })
    }
}

/// Optional marquee state slot implemented by [`NoMarquee`] (0 B) and [`MarqueeState`] (18 B).
pub trait MarqueeSlot: Copy + core::fmt::Debug {
    /// Borrows the marquee state mutably if enabled.
    fn as_marquee_mut(&mut self) -> Option<&mut MarqueeState>;
    /// Borrows the marquee state immutably if enabled.
    fn as_marquee_ref(&self) -> Option<&MarqueeState>;
    /// Converts into an active [`MarqueeState`] preserving speed if already active.
    fn into_marquee(self) -> MarqueeState;
}

impl MarqueeSlot for NoMarquee {
    #[inline]
    fn as_marquee_mut(&mut self) -> Option<&mut MarqueeState> {
        None
    }

    #[inline]
    fn as_marquee_ref(&self) -> Option<&MarqueeState> {
        None
    }

    #[inline]
    fn into_marquee(self) -> MarqueeState {
        MarqueeState::new()
    }
}

impl MarqueeSlot for MarqueeState {
    #[inline]
    fn as_marquee_mut(&mut self) -> Option<&mut MarqueeState> {
        Some(self)
    }

    #[inline]
    fn as_marquee_ref(&self) -> Option<&MarqueeState> {
        Some(self)
    }

    #[inline]
    fn into_marquee(self) -> MarqueeState {
        self
    }
}

/// Type alias for a marquee-scrolling static [`Label`].
pub type MarqueeLabel<'a, S = Style> = Label<'a, S, MarqueeState>;

/// Type alias for a marquee-scrolling [`DynamicLabel`].
pub type DynamicMarqueeLabel<State, S = Style> = DynamicLabel<State, S, MarqueeState>;

/// Computes the horizontal pixel advance of a single character in the given font.
#[inline]
fn char_advance(fonts: &dyn FontProvider, font: FontId, ch: char) -> u32 {
    let fallback = 8u32.saturating_mul(BuiltinFontMeasurer::scale(font));
    fonts.advance_x(font, ch).map_or(fallback, u32::from)
}

/// Zero-copy line wrapper that splits `text` into `&str` slices within `max_w` and invokes `emit` per line.
pub(crate) fn for_each_wrapped_line(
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
                last_space_byte = None;
            }
            line_w = line_w.saturating_add(cw);
        }

        if let Some(rest) = raw_line.get(line_start..) {
            emit(rest);
        }
    }
}

/// Measures text dimensions under the specified `TextOverflow` policy (outlined to avoid Flash bloat).
#[inline(never)]
fn measure_label_box(
    style: &Style,
    text: &str,
    overflow: TextOverflow,
    line_spacing_opt: Option<u8>,
    available: Size,
    ctx: &LayoutCtx<'_>,
) -> Size {
    let inherited = ctx.inherited.inherit(style);
    let spacing = u16::from(line_spacing_opt.unwrap_or(inherited.line_spacing));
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
        overflow,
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
                    .saturating_add(
                        line_count
                            .saturating_sub(1)
                            .saturating_mul(u32::from(line_spacing)),
                    )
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
    outer_rect: Rect,
    content: Rect,
    font: FontId,
    color: crate::color::Color,
    text_align: TextAlign,
    overflow: TextOverflow,
    line_spacing: u16,
    marquee: Option<&mut MarqueeState>,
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
            let offset_px = if let Some(m) = marquee {
                m.update_bounds(ts.width, content.size.width, outer_rect);
                i32::from(m.offset_px)
            } else {
                0
            };
            let ty = content
                .top()
                .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
            let tx = if ts.width <= content.size.width {
                align_text_x(content, ts.width, text_align)
            } else {
                content.left().saturating_sub(offset_px)
            };
            ctx.draw_text(Point::new(tx, ty), text, font, color)?;
        }
    }

    if pushed {
        ctx.renderer.pop_clip();
    }
    Ok(())
}

/// Static text label borrowing `&'a str` without copying, supporting wrapping, ellipsis,
/// zero-cost optional marquee scrolling, and Flash-resident `&'static Style` (`Label::new_static`).
#[derive(Clone, Debug)]
pub struct Label<'a, S: StyleRef = Style, M: MarqueeSlot = NoMarquee> {
    text: &'a str,
    text_overflow: TextOverflow,
    line_spacing: Option<u8>,
    marquee: M,
    style: S,
}

impl<'a> Label<'a, Style, NoMarquee> {
    /// Creates a static text label with an inline mutable [`Style`] (0 B marquee RAM tax).
    #[must_use]
    pub const fn new(text: &'a str) -> Self {
        Self {
            text,
            text_overflow: TextOverflow::Clip,
            line_spacing: None,
            marquee: NoMarquee,
            style: Style::new(),
        }
    }
}

impl<'a> Label<'a, &'static Style, NoMarquee> {
    /// Creates a static text label backed by a Flash-resident `&'static Style` pointer (16 B RAM on 32-bit MCUs).
    #[must_use]
    pub const fn new_static(text: &'a str, style: &'static Style) -> Self {
        Self {
            text,
            text_overflow: TextOverflow::Clip,
            line_spacing: None,
            marquee: NoMarquee,
            style,
        }
    }
}

impl<'a, S: StyleRef, M: MarqueeSlot> Label<'a, S, M> {
    /// Replaces the label's style with a Flash-resident `&'static Style` pointer (saves ~58 B RAM on 32-bit MCUs).
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Label<'a, &'static Style, M> {
        Label {
            text: self.text,
            text_overflow: self.text_overflow,
            line_spacing: self.line_spacing,
            marquee: self.marquee,
            style,
        }
    }

    /// Sets the text overflow policy (`Clip` / `Ellipsis` / `Wrap`; use [`.marquee()`](Self::marquee) to enable marquee scrolling).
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

    /// Enables horizontal marquee scrolling, upgrading the label with compact [`MarqueeState`].
    #[must_use]
    pub fn marquee(self) -> Label<'a, S, MarqueeState> {
        Label {
            text: self.text,
            text_overflow: TextOverflow::Marquee,
            line_spacing: self.line_spacing,
            marquee: self.marquee.into_marquee(),
            style: self.style,
        }
    }

    /// Sets the line spacing in pixels for multi-line mode (overrides inherited `line_spacing`; clamped to `255`).
    #[must_use]
    pub const fn line_spacing(mut self, px: u16) -> Self {
        self.line_spacing = Some(if px > u8::MAX as u16 {
            u8::MAX
        } else {
            px as u8
        });
        self
    }

    /// Sets the marquee scroll speed in pixels per second (default `36`); also upgrades to [`MarqueeState`] if needed.
    #[must_use]
    pub fn marquee_speed(self, px_per_sec: u16) -> Label<'a, S, MarqueeState> {
        let mut m = self.marquee.into_marquee();
        m.speed_px_s = if px_per_sec == 0 { 1 } else { px_per_sec };
        Label {
            text: self.text,
            text_overflow: self.text_overflow,
            line_spacing: self.line_spacing,
            marquee: m,
            style: self.style,
        }
    }
}

impl<M: MarqueeSlot> Styled for Label<'_, Style, M> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef, M: MarqueeSlot> Widget<State, Msg> for Label<'_, S, M> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        measure_label_box(
            self.style.as_style(),
            self.text,
            self.text_overflow,
            self.line_spacing,
            available,
            ctx,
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
        let spacing = u16::from(self.line_spacing.unwrap_or(inherited.line_spacing));
        let color = inherited.resolved_text_color(ctx.theme);
        render_text_with_overflow(
            self.text,
            rect,
            content,
            inherited.font,
            color,
            inherited.text_align,
            self.text_overflow,
            spacing,
            self.marquee.as_marquee_mut(),
            ctx,
        )
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        if self.text_overflow == TextOverflow::Marquee
            && let Some(m) = self.marquee.as_marquee_mut()
        {
            m.tick(dt_ms)
        } else {
            false
        }
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        if self.text_overflow == TextOverflow::Marquee
            && let Some(m) = self.marquee.as_marquee_mut()
            && m.tick(dt_ms)
        {
            if m.last_rect.is_empty() {
                dirty.mark_full();
            } else {
                dirty.mark_rect(m.last_rect.to_rect());
            }
            return true;
        }
        false
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        if self.text_overflow == TextOverflow::Marquee {
            self.marquee.as_marquee_ref().and_then(MarqueeState::next_tick_in_ms)
        } else {
            None
        }
    }
}

/// Dynamic data-bound label borrowing `&str` from `&State` (zero-copy, supports wrapping/ellipsis/marquee and `static_style`).
#[derive(Clone, Debug)]
pub struct DynamicLabel<State, S: StyleRef = Style, M: MarqueeSlot = NoMarquee> {
    getter: fn(&State) -> &str,
    text_overflow: TextOverflow,
    line_spacing: Option<u8>,
    marquee: M,
    style: S,
}

impl<State> DynamicLabel<State, Style, NoMarquee> {
    /// Creates a dynamic data-bound label (0 B marquee RAM tax).
    #[must_use]
    pub const fn new(getter: fn(&State) -> &str) -> Self {
        Self {
            getter,
            text_overflow: TextOverflow::Clip,
            line_spacing: None,
            marquee: NoMarquee,
            style: Style::new(),
        }
    }
}

impl<State, S: StyleRef, M: MarqueeSlot> DynamicLabel<State, S, M> {
    /// Replaces the label's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> DynamicLabel<State, &'static Style, M> {
        DynamicLabel {
            getter: self.getter,
            text_overflow: self.text_overflow,
            line_spacing: self.line_spacing,
            marquee: self.marquee,
            style,
        }
    }

    /// Sets the text overflow policy (`Clip` / `Ellipsis` / `Wrap`).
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

    /// Enables horizontal marquee scrolling, upgrading the label with compact [`MarqueeState`].
    #[must_use]
    pub fn marquee(self) -> DynamicLabel<State, S, MarqueeState> {
        DynamicLabel {
            getter: self.getter,
            text_overflow: TextOverflow::Marquee,
            line_spacing: self.line_spacing,
            marquee: self.marquee.into_marquee(),
            style: self.style,
        }
    }

    /// Sets the line spacing in pixels for multi-line mode (overrides inherited `line_spacing`; clamped to `255`).
    #[must_use]
    pub const fn line_spacing(mut self, px: u16) -> Self {
        self.line_spacing = Some(if px > u8::MAX as u16 {
            u8::MAX
        } else {
            px as u8
        });
        self
    }

    /// Sets the marquee scroll speed in pixels per second (default `36`).
    #[must_use]
    pub fn marquee_speed(self, px_per_sec: u16) -> DynamicLabel<State, S, MarqueeState> {
        let mut m = self.marquee.into_marquee();
        m.speed_px_s = if px_per_sec == 0 { 1 } else { px_per_sec };
        DynamicLabel {
            getter: self.getter,
            text_overflow: self.text_overflow,
            line_spacing: self.line_spacing,
            marquee: m,
            style: self.style,
        }
    }
}

impl<State, M: MarqueeSlot> Styled for DynamicLabel<State, Style, M> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef, M: MarqueeSlot> Widget<State, Msg> for DynamicLabel<State, S, M> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let text = (self.getter)(state);
        measure_label_box(
            self.style.as_style(),
            text,
            self.text_overflow,
            self.line_spacing,
            available,
            ctx,
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if rect.intersect(ctx.renderer.raster_clip()).is_empty() {
            return Ok(());
        }
        let style = self.style.as_style();
        let text = (self.getter)(state);
        let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
        let inherited = ctx.inherited.inherit(style);
        let spacing = u16::from(self.line_spacing.unwrap_or(inherited.line_spacing));
        let color = inherited.resolved_text_color(ctx.theme);
        render_text_with_overflow(
            text,
            rect,
            content,
            inherited.font,
            color,
            inherited.text_align,
            self.text_overflow,
            spacing,
            self.marquee.as_marquee_mut(),
            ctx,
        )
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        if self.text_overflow == TextOverflow::Marquee
            && let Some(m) = self.marquee.as_marquee_mut()
        {
            m.tick(dt_ms)
        } else {
            false
        }
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        if self.text_overflow == TextOverflow::Marquee
            && let Some(m) = self.marquee.as_marquee_mut()
            && m.tick(dt_ms)
        {
            if m.last_rect.is_empty() {
                dirty.mark_full();
            } else {
                dirty.mark_rect(m.last_rect.to_rect());
            }
            return true;
        }
        false
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        if self.text_overflow == TextOverflow::Marquee {
            self.marquee.as_marquee_ref().and_then(MarqueeState::next_tick_in_ms)
        } else {
            None
        }
    }
}

/// Zero-heap, zero-`core::fmt` formatted dynamic label (`no_std`).
///
/// Formats numeric telemetry (`25.4 C`, `12.34 V`, `08:30:05`, `0x1A2B`) directly into a
/// temporary stack [`TextBuf<N>`] during `measure` and `render`, keeping widget RAM minimal
/// (no persistent formatted buffer in `State`) and avoiding `core::fmt` Flash bloat.
#[derive(Clone, Debug)]
pub struct FormatLabel<State, const N: usize = 32, S: StyleRef = Style> {
    formatter: fn(&State, &mut TextBuf<N>),
    text_overflow: TextOverflow,
    line_spacing: Option<u8>,
    style: S,
}

impl<State, const N: usize> FormatLabel<State, N, Style> {
    /// Creates a zero-heap formatted label using a stack buffer of `N` bytes (default `32`).
    #[must_use]
    pub const fn new(formatter: fn(&State, &mut TextBuf<N>)) -> Self {
        Self {
            formatter,
            text_overflow: TextOverflow::Clip,
            line_spacing: None,
            style: Style::new(),
        }
    }
}

impl<State, const N: usize, S: StyleRef> FormatLabel<State, N, S> {
    /// Replaces the label's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> FormatLabel<State, N, &'static Style> {
        FormatLabel {
            formatter: self.formatter,
            text_overflow: self.text_overflow,
            line_spacing: self.line_spacing,
            style,
        }
    }

    /// Sets the text overflow policy (`Clip` / `Ellipsis` / `Wrap`).
    #[must_use]
    pub const fn text_overflow(mut self, overflow: TextOverflow) -> Self {
        self.text_overflow = overflow;
        self
    }

    /// Shorthand to enable multi-line wrapping.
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

    /// Sets extra vertical spacing between wrapped lines in pixels.
    #[must_use]
    pub const fn line_spacing(mut self, px: u16) -> Self {
        self.line_spacing = Some(if px > u8::MAX as u16 {
            u8::MAX
        } else {
            px as u8
        });
        self
    }
}

impl<State, const N: usize> Styled for FormatLabel<State, N, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, const N: usize, S: StyleRef> Widget<State, Msg> for FormatLabel<State, N, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let mut buf = TextBuf::<N>::new();
        (self.formatter)(state, &mut buf);
        measure_label_box(
            self.style.as_style(),
            buf.as_str(),
            self.text_overflow,
            self.line_spacing,
            available,
            ctx,
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if rect.intersect(ctx.renderer.raster_clip()).is_empty() {
            return Ok(());
        }
        let mut buf = TextBuf::<N>::new();
        (self.formatter)(state, &mut buf);
        let style = self.style.as_style();
        let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
        let inherited = ctx.inherited.inherit(style);
        let spacing = u16::from(self.line_spacing.unwrap_or(inherited.line_spacing));
        let color = inherited.resolved_text_color(ctx.theme);
        render_text_with_overflow(
            buf.as_str(),
            rect,
            content,
            inherited.font,
            color,
            inherited.text_align,
            self.text_overflow,
            spacing,
            None,
            ctx,
        )
    }
}
