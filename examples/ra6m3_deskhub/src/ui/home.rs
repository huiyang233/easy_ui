//! Minimalist full-screen Home Clock page.
//!
//! Renders a sleek large 7-segment digital clock (`HH:MM:SS`) + date using
//! GPU-accelerated rounded rectangles; tapping anywhere opens the Launcher.

use crate::i18n::t;
use crate::net::protocol::{unix_to_datetime, UTC_PLUS_8_SECS};
use crate::state::{DeskHubState, Page};
use crate::ui::Msg;
use core::fmt::Write as _;
use easy_ui_core::prelude::*;

/// 7-segment bitmask for digits `0..=9` (bits 0..6 = A, B, C, D, E, F, G).
const SEG_MASKS: [u8; 10] = [
    0b011_1111, // 0
    0b000_0110, // 1
    0b101_1011, // 2
    0b100_1111, // 3
    0b110_0110, // 4
    0b110_1101, // 5
    0b111_1101, // 6
    0b000_0111, // 7
    0b111_1111, // 8
    0b110_1111, // 9
];

struct BigClockPaint;

impl BigClockPaint {
    fn draw_digit<R: Renderer>(
        p: &mut CanvasPainter<'_, R>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        t: i32,
        digit: u8,
        on_col: Color,
        off_col: Color,
    ) -> Result<(), R::Error> {
        let mask = SEG_MASKS[(digit % 10) as usize];
        let half_h = h / 2;
        let segs = [
            // A (top)
            Rect::new(x + t, y, (w - 2 * t) as u32, t as u32),
            // B (top-right)
            Rect::new(x + w - t, y + t, t as u32, (half_h - t - t / 2) as u32),
            // C (bottom-right)
            Rect::new(x + w - t, y + half_h + t / 2, t as u32, (half_h - t - t / 2) as u32),
            // D (bottom)
            Rect::new(x + t, y + h - t, (w - 2 * t) as u32, t as u32),
            // E (bottom-left)
            Rect::new(x, y + half_h + t / 2, t as u32, (half_h - t - t / 2) as u32),
            // F (top-left)
            Rect::new(x, y + t, t as u32, (half_h - t - t / 2) as u32),
            // G (middle)
            Rect::new(x + t, y + half_h - t / 2, (w - 2 * t) as u32, t as u32),
        ];
        for (i, rect) in segs.iter().enumerate() {
            let col = if (mask & (1 << i)) != 0 { on_col } else { off_col };
            p.draw_rounded_rect(*rect, 2, Some(col), None)?;
        }
        Ok(())
    }
}

impl CanvasPaint<DeskHubState> for BigClockPaint {
    fn paint<R: Renderer>(
        &self,
        s: &DeskHubState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let dt = unix_to_datetime(s.unix_secs, UTC_PLUS_8_SECS as i64);
        let size = p.size();
        let on_col = p.theme().color(ColorToken::Text);
        let accent = p.theme().color(ColorToken::Primary);
        let off_col = p.theme().color(ColorToken::Surface);

        // Large HH:MM centered + smaller :SS to the right
        let dw = 48i32;
        let dh = 84i32;
        let dt_thick = 8i32;
        let gap = 12i32;
        let colon_w = 18i32;

        // Small seconds dimensions
        let sw = 24i32;
        let sh = 42i32;
        let st = 4i32;

        let total_w = 4 * dw + 2 * gap + colon_w + 16 + 2 * sw + 6;
        let start_x = ((size.width as i32 - total_w) / 2).max(8);
        let y = 34i32;

        // Hours
        Self::draw_digit(p, start_x, y, dw, dh, dt_thick, dt.hour / 10, on_col, off_col)?;
        Self::draw_digit(
            p,
            start_x + dw + gap,
            y,
            dw,
            dh,
            dt_thick,
            dt.hour % 10,
            on_col,
            off_col,
        )?;

        // Blinking colon
        let cx = start_x + 2 * dw + gap + colon_w / 2 + 2;
        let colon_col = if dt.second % 2 == 0 { accent } else { off_col };
        p.draw_circle(Point::new(cx, y + dh / 3), 4, Some(colon_col), None)?;
        p.draw_circle(Point::new(cx, y + (2 * dh) / 3), 4, Some(colon_col), None)?;

        // Minutes
        let mx = start_x + 2 * dw + gap + colon_w + 6;
        Self::draw_digit(p, mx, y, dw, dh, dt_thick, dt.minute / 10, on_col, off_col)?;
        Self::draw_digit(
            p,
            mx + dw + gap,
            y,
            dw,
            dh,
            dt_thick,
            dt.minute % 10,
            on_col,
            off_col,
        )?;

        // Seconds (bottom-aligned with minutes)
        let sx = mx + 2 * dw + gap + 14;
        let sy = y + dh - sh;
        Self::draw_digit(p, sx, sy, sw, sh, st, dt.second / 10, accent, off_col)?;
        Self::draw_digit(p, sx + sw + 6, sy, sw, sh, st, dt.second % 10, accent, off_col)?;

        // Date & hint bar
        let loc = s.locale();
        let mut date_buf = easy_ui_core::prelude::TextBuf::<48>::new();
        let _ = write!(
            date_buf,
            "{:04}-{:02}-{:02}   {}",
            dt.year,
            dt.month,
            dt.day,
            if s.ntp_synced {
                t!(loc, home_ntp_synced)
            } else {
                t!(loc, home_local_clock)
            }
        );
        let date_w = p.measure_text(date_buf.as_str(), FontId(0)).width as i32;
        let date_x = ((size.width as i32) - date_w) / 2;
        p.draw_text(
            Point::new(date_x.max(8), y + dh + 24),
            date_buf.as_str(),
            FontId(0),
            p.theme().color(ColorToken::TextMuted),
        )?;

        let hint = t!(loc, home_tap_hint);
        let hint_w = p.measure_text(hint, FontId(0)).width as i32;
        let hint_x = ((size.width as i32) - hint_w) / 2;
        p.draw_text(
            Point::new(hint_x.max(8), size.height as i32 - 30),
            hint,
            FontId(0),
            p.theme().color(ColorToken::Primary),
        )?;

        Ok(())
    }
}

static HOME_CANVAS_STYLE: Style = Style::new()
    .width(Length::Px(480))
    .height(Length::Px(244));

/// Builds the Home Clock page (borderless static style).
pub fn build_home_page() -> impl Widget<DeskHubState, Msg> {
    Canvas::<DeskHubState, Msg, _>::new(BigClockPaint)
        .on_pointer(|ev| match ev {
            PointerEvent::Click(_) | PointerEvent::PressUp(_) => Some(Msg::Go(Page::Launcher)),
            _ => None,
        })
        .static_style(&HOME_CANVAS_STYLE)
}
