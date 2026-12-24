//! `RingGauge` circular gauge widget (integer-only 256-level antialiased SDF ring + smooth animation + center value).

use crate::anim::{Animated, Easing};
use crate::geometry::{CompactRect, Point, Rect, Size};
use crate::layout::{LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer};
use crate::style::{FontId, Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::progress_bar::{format_percent, ratio_permille_u16};
use crate::widget::traits::Widget;

/// Embedded circular gauge widget (sweeps clockwise from 12 o'clock with integer-only 256-level antialiasing and `.static_style(&'static Style)`).
pub struct RingGauge<'a, State, S: StyleRef = Style> {
    value_fn: fn(&State) -> u32,
    max: u32,
    thickness: u16,
    label: Option<&'a str>,
    show_percent: bool,
    ring_color: Option<ColorValue>,
    track_color: Option<ColorValue>,
    anim_permille: Animated<u16>,
    last_rect: CompactRect,
    initialized: bool,
    style: S,
}

impl<'a, State> RingGauge<'a, State, Style> {
    /// Create a ring gauge widget (`value_fn` returns a current value within `0..=max`).
    #[must_use]
    pub const fn new(value_fn: fn(&State) -> u32, max: u32) -> Self {
        Self {
            value_fn,
            max: if max == 0 { 100 } else { max },
            thickness: 8,
            label: None,
            show_percent: true,
            ring_color: None,
            track_color: None,
            anim_permille: Animated::new(0, 220, Easing::EaseOutCubic),
            last_rect: CompactRect::ZERO,
            initialized: false,
            style: Style::new(),
        }
    }
}

impl<'a, State, S: StyleRef> RingGauge<'a, State, S> {
    /// Replaces the ring gauge's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> RingGauge<'a, State, &'static Style> {
        RingGauge {
            value_fn: self.value_fn,
            max: self.max,
            thickness: self.thickness,
            label: self.label,
            show_percent: self.show_percent,
            ring_color: self.ring_color,
            track_color: self.track_color,
            anim_permille: self.anim_permille,
            last_rect: self.last_rect,
            initialized: self.initialized,
            style,
        }
    }

    /// Set the ring stroke width in pixels.
    #[must_use]
    pub const fn thickness(mut self, px: u16) -> Self {
        self.thickness = if px == 0 { 1 } else { px };
        self
    }

    /// Set the subtitle label shown below the center value (e.g., `"Temp"` / `"Battery"`).
    #[must_use]
    pub const fn label(mut self, text: &'a str) -> Self {
        self.label = Some(text);
        self
    }

    /// Whether to display the percentage text in the center (enabled by default).
    #[must_use]
    pub const fn show_percent(mut self, enabled: bool) -> Self {
        self.show_percent = enabled;
        self
    }

    /// Customize the active arc color.
    #[must_use]
    pub fn ring_color(mut self, color: impl Into<ColorValue>) -> Self {
        self.ring_color = Some(color.into());
        self
    }

    /// Customize the background ring track color.
    #[must_use]
    pub fn track_color(mut self, color: impl Into<ColorValue>) -> Self {
        self.track_color = Some(color.into());
        self
    }
}

impl<State> Styled for RingGauge<'_, State, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, S: StyleRef> Widget<State, Msg> for RingGauge<'_, State, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let default_d = 84u32;
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(default_d.min(available.width)),
            style
                .height
                .resolve(available.height)
                .unwrap_or(default_d.min(available.height)),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.last_rect = CompactRect::from_rect(rect);
        let val = (self.value_fn)(state).min(self.max);
        let target = ratio_permille_u16(val, self.max);
        if !self.initialized {
            self.anim_permille.snap(target);
            self.initialized = true;
        } else {
            self.anim_permille.animate_to(target);
        }

        let content = rect.inset(self.style.as_style().padding);
        let diameter = content.size.width.min(content.size.height);
        if diameter < 8 {
            return Ok(());
        }

        let cx = content.left().saturating_add((content.size.width / 2) as i32);
        let cy = content.top().saturating_add((content.size.height / 2) as i32);
        let outer_r = (diameter / 2).saturating_sub(1) as i64;
        let thick = i64::from(self.thickness).min(outer_r.saturating_sub(1)).max(1);
        let inner_r = outer_r.saturating_sub(thick);

        #[cfg(not(feature = "fast-shapes"))]
        let outer_fp = outer_r * 256;
        #[cfg(not(feature = "fast-shapes"))]
        let inner_fp = inner_r * 256;
        let sweep_permille = u32::from(self.anim_permille.current());

        let track_c = self
            .track_color
            .map(|c| c.resolve(ctx.theme))
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Border));
        let ring_c = self
            .ring_color
            .map(|c| c.resolve(ctx.theme))
            .unwrap_or_else(|| ctx.theme.color(ColorToken::Primary));

        let clip = ctx.renderer.raster_clip();
        let min_y = cy.saturating_sub(outer_r as i32 + 1).max(clip.top());
        let max_y = cy
            .saturating_add(outer_r as i32 + 1)
            .min(clip.bottom().saturating_sub(1));
        let min_x = cx.saturating_sub(outer_r as i32 + 1).max(clip.left());
        let max_x = cx
            .saturating_add(outer_r as i32 + 1)
            .min(clip.right().saturating_sub(1));

        if min_y > max_y || min_x > max_x {
            return Ok(());
        }

        let outer_skip_sq = (outer_r + 1) * (outer_r + 1);
        let inner_skip = (inner_r - 1).max(0);
        let inner_skip_sq = inner_skip * inner_skip;
        #[cfg(not(feature = "fast-shapes"))]
        let (solid_outer_sq, solid_inner_sq) = {
            let so = (outer_r - 1).max(0);
            let si = inner_r + 1;
            (so * so, si * si)
        };
        #[cfg(feature = "fast-shapes")]
        let (outer_exact_sq, inner_exact_sq) = (outer_r * outer_r, inner_r * inner_r);

        for py in min_y..=max_y {
            let dy = py.saturating_sub(cy);
            let dy_sq = i64::from(dy) * i64::from(dy);
            for px in min_x..=max_x {
                let dx = px.saturating_sub(cx);
                let d_sq = i64::from(dx) * i64::from(dx) + dy_sq;
                if d_sq > outer_skip_sq || d_sq < inner_skip_sq {
                    continue;
                }

                #[cfg(feature = "fast-shapes")]
                {
                    if d_sq > outer_exact_sq || d_sq < inner_exact_sq {
                        continue;
                    }
                    let is_active = sweep_permille >= 1000
                        || (sweep_permille > 0
                            && clockwise_permille_from_top(dx, dy) <= sweep_permille);
                    let color = if is_active { ring_c } else { track_c };
                    ctx.renderer.draw_pixel(Point::new(px, py), color)?;
                }

                #[cfg(not(feature = "fast-shapes"))]
                {
                    // Fast path: interior solid ring band (guaranteed alpha == 255, zero isqrt, zero blend)
                    if d_sq >= solid_inner_sq && d_sq <= solid_outer_sq {
                        let is_active = sweep_permille >= 1000
                            || (sweep_permille > 0
                                && clockwise_permille_from_top(dx, dy) <= sweep_permille);
                        let color = if is_active { ring_c } else { track_c };
                        ctx.renderer.draw_pixel(Point::new(px, py), color)?;
                        continue;
                    }

                    let dist_sq_fp = (d_sq as u64) << 16;
                    let dist_fp = if dist_sq_fp <= u64::from(u32::MAX) {
                        i64::from((dist_sq_fp as u32).isqrt())
                    } else {
                        dist_sq_fp.isqrt() as i64
                    };

                    let outer_cov = (outer_fp + 128 - dist_fp).clamp(0, 255) as u32;
                    if outer_cov == 0 {
                        continue;
                    }
                    let inner_cov = (dist_fp - (inner_fp - 128)).clamp(0, 255) as u32;
                    if inner_cov == 0 {
                        continue;
                    }
                    let alpha = ((outer_cov * inner_cov + 128) >> 8) as u8;
                    if alpha == 0 {
                        continue;
                    }

                    let is_active = sweep_permille >= 1000
                        || (sweep_permille > 0
                            && clockwise_permille_from_top(dx, dy) <= sweep_permille);
                    let color = if is_active { ring_c } else { track_c };
                    if alpha == 255 {
                        ctx.renderer.draw_pixel(Point::new(px, py), color)?;
                    } else {
                        ctx.renderer.blend_pixel(Point::new(px, py), color, alpha)?;
                    }
                }
            }
        }

        // Center text
        let mut buf = [0u8; 8];
        if self.show_percent {
            let pct = (sweep_permille / 10).min(100);
            let s = format_percent(pct, &mut buf);
            let ts = ctx.measure_text(s, FontId::SMALL);
            let tx = cx.saturating_sub((ts.width / 2) as i32);
            let ty = if self.label.is_some() {
                cy.saturating_sub(ts.height as i32)
            } else {
                cy.saturating_sub((ts.height / 2) as i32)
            };
            ctx.draw_text(
                Point::new(tx, ty),
                s,
                FontId::SMALL,
                ctx.theme.color(ColorToken::Text),
            )?;
        }
        if let Some(sub) = self.label {
            let ls = ctx.measure_text(sub, FontId::SMALL);
            let lx = cx.saturating_sub((ls.width / 2) as i32);
            let ly = if self.show_percent {
                cy.saturating_add(1)
            } else {
                cy.saturating_sub((ls.height / 2) as i32)
            };
            ctx.draw_text(
                Point::new(lx, ly),
                sub,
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

/// Integer-only calculation of the clockwise angle from 12 o'clock in permille (`0..=1000`, accuracy < 0.15°).
/// Uses pure 32-bit hardware arithmetic (`UDIV`, zero 64-bit software division).
#[inline]
fn clockwise_permille_from_top(dx: i32, dy: i32) -> u32 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    let u = dx;
    let v = dy.saturating_neg();
    let au = u.unsigned_abs();
    let av = v.unsigned_abs();

    // Compute the permille [0, 125] for atan(min/max) within the [0, 45°] octant
    #[inline]
    fn octant(min_v: u32, max_v: u32) -> u32 {
        if max_v == 0 {
            return 0;
        }
        let t = (min_v << 8) / max_v; // 0..=256 (fits u32 easily for any screen coord)
        (t * (125 * 256 + 45 * (256 - t))) >> 16
    }

    if u >= 0 && v >= 0 {
        // First quadrant (0..=250)
        if au <= av {
            octant(au, av)
        } else {
            250u32.saturating_sub(octant(av, au))
        }
    } else if u >= 0 && v < 0 {
        // Second quadrant (250..=500)
        if av <= au {
            250u32.saturating_add(octant(av, au))
        } else {
            500u32.saturating_sub(octant(au, av))
        }
    } else if u < 0 && v <= 0 {
        // Third quadrant (500..=750)
        if au <= av {
            500u32.saturating_add(octant(au, av))
        } else {
            750u32.saturating_sub(octant(av, au))
        }
    } else {
        // Fourth quadrant (750..=1000)
        if av <= au {
            750u32.saturating_add(octant(av, au))
        } else {
            1000u32.saturating_sub(octant(au, av))
        }
    }
}
