//! System performance monitor overlay (FPS / CPU / memory): built into `App`, zero heap allocation, freely toggleable metrics, always rendered on top.

#[cfg(feature = "perf-overlay")]
use crate::color::Color;
#[cfg(feature = "perf-overlay")]
use crate::geometry::{Point, Rect, Size};
#[cfg(feature = "perf-overlay")]
use crate::render::{FontProvider, Renderer, draw_text_with, measure_text_with};
#[cfg(feature = "perf-overlay")]
use crate::style::FontId;
#[cfg(feature = "perf-overlay")]
use crate::theme::{ColorToken, Theme};

/// Screen corner where the performance overlay is docked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OverlayCorner {
    /// Top-left corner.
    TopLeft,
    /// Top-right corner (default).
    #[default]
    TopRight,
    /// Bottom-left corner.
    BottomLeft,
    /// Bottom-right corner.
    BottomRight,
}

/// System performance samples (FPS is tracked automatically by `App`; CPU / memory are updated by the platform layer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerfStats {
    /// Current frame rate (frames per second).
    pub fps: u16,
    /// CPU usage percentage (`0..=100`).
    pub cpu_percent: u8,
    /// Memory usage percentage (`0..=100`).
    pub mem_percent: u8,
}

/// Display configuration for the system performance overlay (supports any combination of FPS, CPU, and memory).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerfOverlayConfig {
    /// Whether the performance overlay is enabled.
    pub enabled: bool,
    /// Whether to display frame rate (FPS).
    pub show_fps: bool,
    /// Whether to display CPU usage.
    pub show_cpu: bool,
    /// Whether to display memory usage.
    pub show_mem: bool,
    /// Docked screen corner.
    pub corner: OverlayCorner,
}

impl Default for PerfOverlayConfig {
    fn default() -> Self {
        Self::none()
    }
}

impl PerfOverlayConfig {
    /// Disables the performance overlay (default).
    #[must_use]
    pub const fn none() -> Self {
        Self {
            enabled: false,
            show_fps: false,
            show_cpu: false,
            show_mem: false,
            corner: OverlayCorner::TopRight,
        }
    }

    /// Shows all metrics (FPS + CPU + memory).
    #[must_use]
    pub const fn all() -> Self {
        Self {
            enabled: true,
            show_fps: true,
            show_cpu: true,
            show_mem: true,
            corner: OverlayCorner::TopRight,
        }
    }

    /// Shows only FPS.
    #[must_use]
    pub const fn only_fps() -> Self {
        Self {
            enabled: true,
            show_fps: true,
            show_cpu: false,
            show_mem: false,
            corner: OverlayCorner::TopRight,
        }
    }

    /// Shows only CPU usage.
    #[must_use]
    pub const fn only_cpu() -> Self {
        Self {
            enabled: true,
            show_fps: false,
            show_cpu: true,
            show_mem: false,
            corner: OverlayCorner::TopRight,
        }
    }

    /// Shows only memory usage.
    #[must_use]
    pub const fn only_mem() -> Self {
        Self {
            enabled: true,
            show_fps: false,
            show_cpu: false,
            show_mem: true,
            corner: OverlayCorner::TopRight,
        }
    }

    /// Toggles FPS display.
    #[must_use]
    pub const fn show_fps(mut self, show: bool) -> Self {
        self.show_fps = show;
        self
    }

    /// Toggles CPU usage display.
    #[must_use]
    pub const fn show_cpu(mut self, show: bool) -> Self {
        self.show_cpu = show;
        self
    }

    /// Toggles memory usage display.
    #[must_use]
    pub const fn show_mem(mut self, show: bool) -> Self {
        self.show_mem = show;
        self
    }

    /// Sets the docked screen corner.
    #[must_use]
    pub const fn corner(mut self, corner: OverlayCorner) -> Self {
        self.corner = corner;
        self
    }

    /// Returns `true` if at least one metric is enabled and visible.
    #[must_use]
    pub const fn is_visible(self) -> bool {
        self.enabled && (self.show_fps || self.show_cpu || self.show_mem)
    }
}

/// Pure-integer sliding-window FPS counter (updates every 500 ms, no floating point, zero heap allocation).
#[cfg(feature = "perf-overlay")]
#[derive(Clone, Copy, Debug, Default)]
pub struct FpsCounter {
    accum_ms: u32,
    frames: u32,
    current_fps: u16,
}

#[cfg(feature = "perf-overlay")]
impl FpsCounter {
    /// Creates a new FPS counter.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            accum_ms: 0,
            frames: 0,
            current_fps: 0,
        }
    }

    /// Advances the sampling window; returns `true` when the FPS value changes.
    pub fn tick(&mut self, dt_ms: u32) -> bool {
        self.accum_ms = self.accum_ms.saturating_add(dt_ms);
        if self.accum_ms >= 500 {
            let fps = (self.frames.saturating_mul(1000) / self.accum_ms.max(1))
                .min(u32::from(u16::MAX)) as u16;
            self.accum_ms = 0;
            self.frames = 0;
            if fps != self.current_fps {
                self.current_fps = fps;
                return true;
            }
        }
        false
    }

    /// Returns milliseconds until the next 500 ms FPS window rollover.
    #[must_use]
    pub const fn next_tick_in_ms(&self) -> u32 {
        let rem = 500u32.saturating_sub(self.accum_ms);
        if rem == 0 { 1 } else { rem }
    }

    /// Records one completed frame render.
    pub fn record_frame(&mut self) {
        self.frames = self.frames.saturating_add(1);
    }

    /// Returns the most recently computed FPS.
    #[must_use]
    pub const fn fps(&self) -> u16 {
        self.current_fps
    }
}

/// Formats `PerfStats` into a fixed stack buffer with zero heap allocation (e.g. `"FPS:60 CPU:8% MEM:24%"`).
#[cfg(feature = "perf-overlay")]
#[must_use]
pub fn format_perf_line(
    config: PerfOverlayConfig,
    stats: PerfStats,
    buf: &mut [u8; 40],
) -> &str {
    let mut len = 0usize;
    let push_bytes = |dst: &mut [u8; 40], pos: &mut usize, src: &[u8]| {
        for &b in src {
            if let Some(slot) = dst.get_mut(*pos) {
                *slot = b;
                *pos = pos.saturating_add(1);
            }
        }
    };
    let push_u16 = |dst: &mut [u8; 40], pos: &mut usize, mut val: u16| {
        let mut digits = [0u8; 5];
        let mut dlen = 0usize;
        if val == 0 {
            digits[0] = b'0';
            dlen = 1;
        } else {
            while val > 0 && dlen < digits.len() {
                if let Some(slot) = digits.get_mut(dlen) {
                    *slot = b'0' + (val % 10) as u8;
                    dlen = dlen.saturating_add(1);
                }
                val /= 10;
            }
        }
        while dlen > 0 {
            dlen = dlen.saturating_sub(1);
            if let Some(&b) = digits.get(dlen) {
                push_bytes(dst, pos, &[b]);
            }
        }
    };

    if config.show_fps {
        push_bytes(buf, &mut len, b"FPS:");
        push_u16(buf, &mut len, stats.fps);
    }
    if config.show_cpu {
        if len > 0 {
            push_bytes(buf, &mut len, b" ");
        }
        push_bytes(buf, &mut len, b"CPU:");
        push_u16(buf, &mut len, u16::from(stats.cpu_percent.min(100)));
        push_bytes(buf, &mut len, b"%");
    }
    if config.show_mem {
        if len > 0 {
            push_bytes(buf, &mut len, b" ");
        }
        push_bytes(buf, &mut len, b"MEM:");
        push_u16(buf, &mut len, u16::from(stats.mem_percent.min(100)));
        push_bytes(buf, &mut len, b"%");
    }

    buf.get(..len)
        .and_then(|s| core::str::from_utf8(s).ok())
        .unwrap_or("")
}

/// Computes the screen-space pill rectangle of the performance overlay for localized dirty-rect invalidation.
#[cfg(feature = "perf-overlay")]
#[must_use]
pub(crate) fn perf_overlay_rect(
    vp: Size,
    fonts: &dyn FontProvider,
    config: PerfOverlayConfig,
    stats: PerfStats,
) -> Rect {
    if !config.is_visible() || vp.is_empty() {
        return Rect::ZERO;
    }
    let mut buf = [0u8; 40];
    let text = format_perf_line(config, stats, &mut buf);
    if text.is_empty() {
        return Rect::ZERO;
    }
    let ts = measure_text_with(fonts, text, FontId::SMALL);
    let pad_x = 8u32;
    let pad_y = 4u32;
    let pill_w = ts.width.saturating_add(pad_x.saturating_mul(2));
    let pill_h = ts.height.saturating_add(pad_y.saturating_mul(2));
    let margin = 6i32;

    let (x, y) = match config.corner {
        OverlayCorner::TopLeft => (margin, margin),
        OverlayCorner::TopRight => (
            (vp.width as i32).saturating_sub(pill_w as i32).saturating_sub(margin),
            margin,
        ),
        OverlayCorner::BottomLeft => (
            margin,
            (vp.height as i32).saturating_sub(pill_h as i32).saturating_sub(margin),
        ),
        OverlayCorner::BottomRight => (
            (vp.width as i32).saturating_sub(pill_w as i32).saturating_sub(margin),
            (vp.height as i32).saturating_sub(pill_h as i32).saturating_sub(margin),
        ),
    };
    Rect::new(x.max(0), y.max(0), pill_w, pill_h)
}

/// Renders the system performance overlay pill at the top-most layer.
#[cfg(feature = "perf-overlay")]
pub fn render_perf_overlay<R: Renderer>(
    renderer: &mut R,
    fonts: &dyn FontProvider,
    theme: &Theme,
    config: PerfOverlayConfig,
    stats: PerfStats,
) -> Result<(), R::Error> {
    if !config.is_visible() {
        return Ok(());
    }

    let mut buf = [0u8; 40];
    let text = format_perf_line(config, stats, &mut buf);
    if text.is_empty() {
        return Ok(());
    }

    let pill_rect = perf_overlay_rect(renderer.viewport(), fonts, config, stats);
    if pill_rect.is_empty() {
        return Ok(());
    }
    let ts = measure_text_with(fonts, text, FontId::SMALL);
    let pad_x = 8u32;
    let bg = Color::blend(
        theme.color(ColorToken::Background),
        theme.color(ColorToken::Text),
        215,
    );
    let fg = theme.color(ColorToken::Background);
    renderer.draw_rounded_rect(pill_rect, 6, Some(bg), None)?;

    let tx = pill_rect.left().saturating_add(pad_x as i32);
    let ty = pill_rect
        .top()
        .saturating_add((pill_rect.size.height.saturating_sub(ts.height) / 2) as i32);
    draw_text_with(renderer, fonts, Point::new(tx, ty), text, FontId::SMALL, fg)
}
