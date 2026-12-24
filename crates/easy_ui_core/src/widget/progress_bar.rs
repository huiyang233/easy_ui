//! `ProgressBar` widget (with smooth transition animation, customizable colors, and optional percentage text).

use crate::anim::{Animated, Easing};
use crate::geometry::{CompactRect, Point, Rect, Size};
use crate::layout::{LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer};
use crate::style::{FontId, Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Pure 32-bit ratio helper computing `min(val, max) * 1000 / max` (`0..=1000`, zero 64-bit division).
#[inline]
pub(crate) const fn ratio_permille_u16(val: u32, max: u32) -> u16 {
    let m = if max == 0 { 1 } else { max };
    let v = if val > m { m } else { val };
    let permille = if v <= u32::MAX / 1000 {
        (v * 1000) / m
    } else {
        let denom = m / 1000;
        match v.checked_div(denom) {
            Some(q) => q,
            None => 1000,
        }
    };
    if permille > 1000 {
        1000
    } else {
        permille as u16
    }
}

/// Horizontal progress bar widget (data-driven, with smooth interpolation animation and `.static_style(&'static Style)`).
pub struct ProgressBar<State, S: StyleRef = Style> {
    value_fn: fn(&State) -> u32,
    max: u32,
    show_percent: bool,
    bar_color: Option<ColorValue>,
    track_color: Option<ColorValue>,
    anim_permille: Animated<u16>,
    last_rect: CompactRect,
    initialized: bool,
    style: S,
}

impl<State> ProgressBar<State, Style> {
    /// Create a progress bar widget (`value_fn` returns a current value within `0..=max`).
    #[must_use]
    pub const fn new(value_fn: fn(&State) -> u32, max: u32) -> Self {
        Self {
            value_fn,
            max: if max == 0 { 100 } else { max },
            show_percent: false,
            bar_color: None,
            track_color: None,
            anim_permille: Animated::new(0, 200, Easing::EaseOutCubic),
            last_rect: CompactRect::ZERO,
            initialized: false,
            style: Style::new(),
        }
    }
}

impl<State, S: StyleRef> ProgressBar<State, S> {
    /// Replaces the progress bar's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> ProgressBar<State, &'static Style> {
        ProgressBar {
            value_fn: self.value_fn,
            max: self.max,
            show_percent: self.show_percent,
            bar_color: self.bar_color,
            track_color: self.track_color,
            anim_permille: self.anim_permille,
            last_rect: self.last_rect,
            initialized: self.initialized,
            style,
        }
    }

    /// Whether to display percentage text on the right (e.g., `75%`).
    #[must_use]
    pub const fn show_percent(mut self, enabled: bool) -> Self {
        self.show_percent = enabled;
        self
    }

    /// Customize the progress fill color.
    #[must_use]
    pub fn bar_color(mut self, color: impl Into<ColorValue>) -> Self {
        self.bar_color = Some(color.into());
        self
    }

    /// Customize the track background color.
    #[must_use]
    pub fn track_color(mut self, color: impl Into<ColorValue>) -> Self {
        self.track_color = Some(color.into());
        self
    }
}

impl<State> Styled for ProgressBar<State, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for ProgressBar<State, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let default_h = if self.show_percent {
            u32::from(ctx.fonts.line_height(FontId::SMALL)).max(14)
        } else {
            10
        }
        .saturating_add(style.padding.vertical());
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(default_h),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = self.style.as_style();
        self.last_rect = CompactRect::from_rect(rect);
        let val = (self.value_fn)(state).min(self.max);
        let target = ratio_permille_u16(val, self.max);
        if !self.initialized {
            self.anim_permille.snap(target);
            self.initialized = true;
        } else {
            self.anim_permille.animate_to(target);
        }

        if rect.intersect(ctx.renderer.raster_clip()).is_empty() {
            return Ok(());
        }

        let content = rect.inset(style.padding);
        let label_reserve = if self.show_percent { 38u32 } else { 0u32 };
        let bar_w = content.size.width.saturating_sub(label_reserve);
        let bar_h = if self.show_percent {
            8u32.min(content.size.height)
        } else {
            content.size.height.max(4)
        };
        let bar_y = content
            .top()
            .saturating_add((content.size.height.saturating_sub(bar_h) / 2) as i32);
        let track_rect = Rect::new(content.left(), bar_y, bar_w, bar_h);
        let radius = if style.radius > 0 {
            style.radius
        } else {
            (bar_h / 2) as u16
        };

        let track_c = self
            .track_color
            .map(|c| c.resolve(ctx.theme))
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Border));
        let bar_c = self
            .bar_color
            .map(|c| c.resolve(ctx.theme))
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Primary));

        ctx.renderer
            .draw_rounded_rect(track_rect, radius, Some(track_c), None)?;

        let cur_permille = u32::from(self.anim_permille.current());
        let fill_w = bar_w.saturating_mul(cur_permille) / 1000;
        if fill_w > 0 {
            let fill_rect = Rect::new(track_rect.left(), track_rect.top(), fill_w, bar_h);
            ctx.renderer
                .draw_rounded_rect(fill_rect, radius, Some(bar_c), None)?;
        }

        if self.show_percent {
            let pct = (cur_permille / 10).min(100);
            let mut buf = [0u8; 8];
            let s = format_percent(pct, &mut buf);
            let ts = ctx.measure_text(s, FontId::SMALL);
            let tx = track_rect.right().saturating_add(6);
            let ty = content
                .top()
                .saturating_add((content.size.height.saturating_sub(ts.height) / 2) as i32);
            ctx.draw_text(
                Point::new(tx, ty),
                s,
                FontId::SMALL,
                ctx.theme.color(ColorToken::TextMuted),
            )?;
        }

        Ok(())
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.anim_permille.tick(dt_ms)
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        if self.anim_permille.tick(dt_ms) {
            if self.last_rect.is_empty() {
                dirty.mark_full();
            } else {
                dirty.mark_rect(self.last_rect.to_rect());
            }
            true
        } else {
            false
        }
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        self.anim_permille.next_tick_in_ms()
    }
}

/// Integer-only formatting of `0..=100` into `"XX%"` (zero heap allocation, zero `core::fmt` overhead).
pub(crate) fn format_percent(pct: u32, buf: &mut [u8; 8]) -> &str {
    let pct = pct.min(100);
    let mut len = 0usize;
    let mut push = |b: u8| {
        if let Some(slot) = buf.get_mut(len) {
            *slot = b;
            len = len.saturating_add(1);
        }
    };
    if pct >= 100 {
        push(b'1');
        push(b'0');
        push(b'0');
    } else if pct >= 10 {
        push(b'0' + (pct / 10) as u8);
        push(b'0' + (pct % 10) as u8);
    } else {
        push(b'0' + pct as u8);
    }
    push(b'%');
    buf.get(..len)
        .and_then(|s| core::str::from_utf8(s).ok())
        .unwrap_or("0%")
}
