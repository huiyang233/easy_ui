//! Shared `#![no_std]` 240x240 UI for STM32F407 Spark V1 (runs identically on real hardware and desktop simulator).

use easy_ui_core::prelude::*;

/// Physical LCD width (240 px).
pub const SCREEN_WIDTH: u32 = 240;
/// Physical LCD height (240 px).
pub const SCREEN_HEIGHT: u32 = 240;

const UI_FONT_BYTES: &[u8] = include_bytes!("../assets/ui_14.euf");

/// Zero-copy `.euf` font provider with automatic fallback to `BuiltinFont`.
pub enum SparkFont {
    /// 4-bit anti-aliased `STHeiti Medium` 14px font stored in Flash (`0 RAM`).
    Euf(EufFont<'static>),
    /// Built-in 8x8 fallback font.
    Fallback(BuiltinFont),
}

impl SparkFont {
    /// Loads the embedded `STHeiti Medium` 14px `.euf` font (zero copy, zero panic).
    #[must_use]
    pub fn load() -> Self {
        EufFont::parse(UI_FONT_BYTES).map_or(Self::Fallback(BuiltinFont), Self::Euf)
    }
}

impl FontProvider for SparkFont {
    fn line_height(&self, font: FontId) -> u16 {
        match self {
            Self::Euf(f) => f.line_height(),
            Self::Fallback(f) => f.line_height(font),
        }
    }

    fn advance_x(&self, font: FontId, ch: char) -> Option<u16> {
        match self {
            Self::Euf(f) => f.advance_x(font, ch),
            Self::Fallback(f) => f.advance_x(font, ch),
        }
    }

    fn with_glyph(
        &self,
        font: FontId,
        ch: char,
        f: &mut dyn FnMut(GrayscaleGlyph<'_>),
    ) -> bool {
        match self {
            Self::Euf(euf) => euf.with_glyph(font, ch, f),
            Self::Fallback(b) => b.with_glyph(font, ch, f),
        }
    }
}

const PROFILES: &[&str] = &["FSMC 60Hz", "OLED Mode", "Low Power"];
const NODES: &[&str] = &[
    "ESP32-C6 (-42dBm)",
    "STM32F4  (-48dBm)",
    "nRF52840 (-61dBm)",
    "RP2040   (-68dBm)",
];

/// UI actions emitted to the platform runner (STM32 Embassy or desktop simulator).
#[derive(Clone, Copy, Debug)]
pub enum Msg {
    /// Toggle between dark and light theme.
    ToggleTheme,
    /// Toggle between Simplified Chinese and English UI text.
    ToggleLang,
    /// Trigger an async background telemetry sync.
    TriggerAsyncSync,
}

#[derive(Clone, Copy)]
struct Ball {
    x: i16,
    y: i16,
    vx: i8,
    vy: i8,
    r: u16,
    color: Color,
}

const BALL_COUNT: usize = 12;

/// Application state shared between hardware tasks / desktop simulator and the UI tree.
pub struct DashboardState {
    pub dark_mode: bool,
    pub zh_cn: bool,
    pub active_tab: usize,
    pub wifi_enabled: bool,
    pub backlight: i32,
    pub cpu_pct: u32,
    pub temp_pct: u32,
    pub battery_pct: u32,
    pub auto_reconnect: bool,
    pub low_power: bool,
    pub power_mode: usize,
    pub display_profile: usize,
    pub selected_node: usize,
    pub active_preset: usize,
    pub bench_heavy: bool,
    pub bench_frame: u32,
    balls: [Ball; BALL_COUNT],
    pub cpu_history: [i32; 16],
    pub toasts: ToastManager<4>,
}

impl DashboardState {
    /// Initializes default dashboard state (`const fn`, zero heap).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            dark_mode: true,
            zh_cn: true,
            active_tab: 0,
            wifi_enabled: true,
            backlight: 72,
            cpu_pct: 36,
            temp_pct: 58,
            battery_pct: 88,
            auto_reconnect: true,
            low_power: false,
            power_mode: 1,
            display_profile: 0,
            selected_node: 0,
            active_preset: 1,
            bench_heavy: false,
            bench_frame: 0,
            balls: [
                Ball { x: 24, y: 20, vx: 3, vy: 2, r: 9, color: Color::rgb(59, 130, 246) },
                Ball { x: 60, y: 40, vx: -2, vy: 3, r: 8, color: Color::rgb(34, 197, 94) },
                Ball { x: 100, y: 30, vx: 2, vy: -3, r: 10, color: Color::rgb(245, 158, 11) },
                Ball { x: 140, y: 60, vx: -3, vy: -2, r: 7, color: Color::rgb(239, 68, 68) },
                Ball { x: 180, y: 25, vx: -2, vy: 2, r: 9, color: Color::rgb(168, 85, 247) },
                Ball { x: 45, y: 80, vx: 3, vy: -2, r: 8, color: Color::rgb(6, 182, 212) },
                Ball { x: 90, y: 90, vx: -3, vy: 2, r: 7, color: Color::rgb(236, 72, 153) },
                Ball { x: 130, y: 75, vx: 2, vy: 3, r: 8, color: Color::rgb(132, 204, 22) },
                Ball { x: 170, y: 85, vx: -2, vy: -3, r: 9, color: Color::rgb(249, 115, 22) },
                Ball { x: 35, y: 55, vx: 2, vy: -2, r: 6, color: Color::rgb(99, 102, 241) },
                Ball { x: 115, y: 45, vx: -3, vy: 3, r: 7, color: Color::rgb(20, 184, 166) },
                Ball { x: 155, y: 35, vx: 3, vy: 2, r: 8, color: Color::rgb(250, 204, 21) },
            ],
            cpu_history: [32, 38, 45, 40, 52, 60, 48, 36, 44, 58, 65, 50, 42, 47, 55, 36],
            toasts: ToastManager::new(ToastPolicy::Replace),
        }
    }

    /// Appends a new CPU telemetry reading to the rolling 16-sample sparkline history.
    pub fn push_cpu_sample(&mut self, val: u32) {
        self.cpu_history.rotate_left(1);
        if let Some(last) = self.cpu_history.last_mut() {
            *last = val as i32;
        }
    }

    fn nodes(&self) -> &[&'static str] {
        NODES
    }

    /// Advances the bouncing-ball & spectrum-bar physics by one frame.
    pub fn step_bench(&mut self) {
        self.bench_frame = self.bench_frame.wrapping_add(1);
        let max_x: i16 = 212;
        let max_y: i16 = 124;
        for b in &mut self.balls {
            let r = b.r as i16;
            b.x = b.x.saturating_add(i16::from(b.vx));
            b.y = b.y.saturating_add(i16::from(b.vy));
            if b.x <= r {
                b.x = r;
                b.vx = b.vx.abs();
            } else if b.x >= max_x - r {
                b.x = max_x - r;
                b.vx = -b.vx.abs();
            }
            if b.y <= r {
                b.y = r;
                b.vy = b.vy.abs();
            } else if b.y >= max_y - r {
                b.y = max_y - r;
                b.vy = -b.vy.abs();
            }
        }
    }
}

const CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(6)
    .padding(Edges::all(6));

fn build_header(wifi_icon: ImageData<'static>) -> impl Widget<DashboardState, Msg> {
    Row::new()
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            Row::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                Image::new(wifi_icon).tint(ColorToken::Primary),
                DynamicLabel::new(|s: &DashboardState| {
                    if s.zh_cn { "星火仪表盘" } else { "Easy UI" }
                })
                .text_token(ColorToken::Text),
            )),
            Row::new().gap(4.px()).children((
                Button::new("中/EN")
                    .bg(ColorToken::Surface)
                    .text_token(ColorToken::Primary)
                    .border(1, ColorToken::Border)
                    .radius(6)
                    .padding(Edges::xy(5, 3))
                    .on_click(Msg::ToggleLang),
                Button::new("换肤")
                    .bg(ColorToken::Surface)
                    .text_token(ColorToken::Text)
                    .border(1, ColorToken::Border)
                    .radius(6)
                    .padding(Edges::xy(5, 3))
                    .on_click(Msg::ToggleTheme),
            )),
        ))
}

fn build_overview_tab() -> impl Widget<DashboardState, Msg> {
    Column::new()
        .overflow(Overflow::Auto(Axis::Vertical))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Column::new()
                .style(CARD_STYLE)
                .gap(4.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Row::new()
                        .main_align(MainAlign::SpaceBetween)
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &DashboardState| s.cpu_pct, 100)
                                .size(62.px(), 62.px())
                                .thickness(6)
                                .ring_color(Color::rgb(59, 130, 246))
                                .label("CPU"),
                            RingGauge::new(|s: &DashboardState| s.temp_pct, 100)
                                .size(62.px(), 62.px())
                                .thickness(6)
                                .ring_color(Color::rgb(245, 158, 11))
                                .label("Temp"),
                            RingGauge::new(|s: &DashboardState| s.battery_pct, 100)
                                .size(62.px(), 62.px())
                                .thickness(6)
                                .ring_color(Color::rgb(34, 197, 94))
                                .label("Bat"),
                        )),
                )),
            Column::new()
                .style(CARD_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Switch::new(|s: &DashboardState| s.wifi_enabled)
                        .label("异步遥测 / Telemetry")
                        .on_toggle_state(|s, v| {
                            s.wifi_enabled = v;
                            s.toasts.info(if s.zh_cn {
                                if v { "异步遥测已开启" } else { "异步遥测已暂停" }
                            } else if v {
                                "Stream ON"
                            } else {
                                "Stream OFF"
                            });
                        }),
                    Slider::new(|s: &DashboardState| s.backlight, 0, 100)
                        .step(10)
                        .on_change_state(|s, v| s.backlight = v),
                    ProgressBar::new(|s: &DashboardState| s.backlight.max(0) as u32, 100)
                        .show_percent(true),
                    Sparkline::new(|s: &DashboardState| &s.cpu_history)
                        .range(0, 100)
                        .color(Color::rgb(59, 130, 246))
                        .fill_area(false)
                        .height(24.px()),
                )),
            DynamicLabel::new(|s: &DashboardState| {
                if s.zh_cn {
                    "当前语言：简体中文（STHeiti 14px）"
                } else {
                    "Lang: English (STHeiti 14px)"
                }
            })
            .text_token(ColorToken::TextMuted),
            Button::new("立即异步同步 / Sync")
                .radius(6)
                .padding(Edges::xy(10, 5))
                .on_click(Msg::TriggerAsyncSync),
        ))
}

fn build_devices_tab() -> impl Widget<DashboardState, Msg> {
    Column::new()
        .overflow(Overflow::Auto(Axis::Vertical))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Column::new()
                .style(CARD_STYLE)
                .gap(5.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Row::new().gap(8.px()).children((
                        Checkbox::new("Auto", |s: &DashboardState| s.auto_reconnect)
                            .on_toggle_state(|s, v| s.auto_reconnect = v),
                        Checkbox::new("Eco", |s: &DashboardState| s.low_power)
                            .on_toggle_state(|s, v| s.low_power = v),
                    )),
                    Row::new().gap(8.px()).children((
                        Radio::new("Perf", 0usize, |s: &DashboardState| s.power_mode)
                            .on_select_state(|s, v| s.power_mode = v),
                        Radio::new("Bal", 1usize, |s: &DashboardState| s.power_mode)
                            .on_select_state(|s, v| s.power_mode = v),
                        Radio::new("Eco", 2usize, |s: &DashboardState| s.power_mode)
                            .on_select_state(|s, v| s.power_mode = v),
                    )),
                    Select::new(PROFILES, |s: &DashboardState| s.display_profile)
                        .on_change_state(|s, idx| s.display_profile = idx),
                )),
            ListView::new(DashboardState::nodes, |item: &&'static str| *item)
                .height(66.px())
                .item_height(20.px())
                .on_select_state(|s, idx| {
                    s.selected_node = idx;
                    if let Some(&name) = NODES.get(idx) {
                        s.toasts.info(name);
                    }
                }),
        ))
}

fn build_modes_tab() -> impl Widget<DashboardState, Msg> {
    Column::new()
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Carousel::<DashboardState, Msg, _>::new()
                .height(132.px())
                .card_size(110.px(), 112.px())
                .slot_step(96.px())
                .on_change_state(|s, idx| s.active_preset = idx)
                .children((
                    Column::new()
                        .style(CARD_STYLE)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            Label::new("Eco").text_token(ColorToken::Text),
                            RingGauge::new(|_: &DashboardState| 28u32, 100)
                                .size(56.px(), 56.px())
                                .thickness(5)
                                .ring_color(Color::rgb(56, 189, 248))
                                .label("Pwr"),
                        )),
                    Column::new()
                        .style(CARD_STYLE)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            Label::new("Auto").text_token(ColorToken::Primary),
                            RingGauge::new(|_: &DashboardState| 78u32, 100)
                                .size(56.px(), 56.px())
                                .thickness(5)
                                .ring_color(Color::rgb(34, 197, 94))
                                .label("Opt"),
                        )),
                    Column::new()
                        .style(CARD_STYLE)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            Label::new("Turbo").text_token(ColorToken::Text),
                            RingGauge::new(|_: &DashboardState| 96u32, 100)
                                .size(56.px(), 56.px())
                                .thickness(5)
                                .ring_color(Color::rgb(249, 115, 22))
                                .label("Max"),
                        )),
                )),
            Label::new("STM32F407 + Embassy Async")
                .text_token(ColorToken::TextMuted),
        ))
}

struct BenchPainter;

impl CanvasPaint<DashboardState> for BenchPainter {
    fn paint<R: Renderer>(
        &self,
        state: &DashboardState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let count = if state.bench_heavy { BALL_COUNT } else { 5 };
        let bar_w = 14u32;
        for i in 0..12u32 {
            let phase = (state.bench_frame.wrapping_mul(3).wrapping_add(i * 19)) % 64;
            let h = if phase < 32 { phase } else { 64 - phase }.max(4);
            let x = 6 + (i * 17) as i32;
            let y = 122 - h as i32;
            let col = Color::rgba(59, 130, 246, 120);
            p.draw_rounded_rect(Rect::new(x, y, bar_w, h), 3, Some(col), None)?;
        }

        let mut prev: Option<Point> = None;
        for b in state.balls.iter().take(count) {
            let pt = Point::new(i32::from(b.x), i32::from(b.y));
            if state.bench_heavy
                && let Some(prev_pt) = prev
            {
                p.draw_line(prev_pt, pt, 2, Color::rgba(255, 255, 255, 90))?;
            }
            p.draw_circle(pt, b.r, Some(b.color), None)?;
            prev = Some(pt);
        }
        Ok(())
    }
}

fn build_bench_tab() -> impl Widget<DashboardState, Msg> {
    Column::new()
        .overflow(Overflow::Auto(Axis::Vertical))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Switch::new(|s: &DashboardState| s.bench_heavy)
                .label("Heavy (12 Balls+Lines)")
                .on_toggle_state(|s, v| s.bench_heavy = v),
            Canvas::new(BenchPainter)
                .height(128.px())
                .bg(ColorToken::Surface)
                .border(1, ColorToken::Border)
                .radius(6),
        ))
}

/// Builds the complete 240x240 Spark V1 root widget tree.
pub fn build_root(wifi_icon: ImageData<'static>) -> impl Widget<DashboardState, Msg> {
    let tabs = TabView::new(|s: &DashboardState| s.active_tab)
        .height(0.px())
        .flex_grow(1)
        .gap(6)
        .on_change_state(|s, idx| s.active_tab = idx)
        .tab("Home", build_overview_tab())
        .tab("Dev", build_devices_tab())
        .tab("Mode", build_modes_tab())
        .tab("FPS", build_bench_tab());

    let page = Column::new()
        .padding(Edges::all(6))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((build_header(wifi_icon), tabs));

    ToastOverlay::new(page, |s: &DashboardState| &s.toasts)
}
