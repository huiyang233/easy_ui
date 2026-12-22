//! Full-async Embassy STM32F407ZGT6 (RT-Thread Spark V1) Smart Dashboard for Easy UI.
//!
//! Demonstrates Easy UI's async hardware architecture with zero busy-wait polling:
//! - `input_task`: 4 hardware EXTI interrupts (`PC0` Left, `PC4` Right, `PC5` Up/Confirm, `PC1` Down/Back)
//!   with async debounce feeding a lock-free `Channel`.
//! - `telemetry_task`: async background task triggered either by the UI's "Sync" button (`Signal`)
//!   or periodically every 2s, blinking the Red LED (`PF12`) and pushing live telemetry to the UI.
//! - `heartbeat_task`: async Blue LED (`PF11`) heartbeat proving the UI never stalls the executor.
//! - `main` UI loop: wakes via `select3(input, telemetry, frame_ticker)` and flushes ONLY dirty
//!   rectangles (`App::render_dirty` + `St7789Fsmc::flush_rect`) over 8080 FSMC parallel bus.

#![no_std]
#![no_main]

mod st7789_fsmc;

use defmt::info;
use defmt_rtt as _;
use panic_probe as _;

use easy_ui_core::prelude::*;
use easy_ui_image::image;
use easy_ui_soft::Rgb565Framebuffer;
use embassy_executor::Spawner;
use embassy_futures::select::{Either, Either3, Either4, select, select3, select4};
use embassy_futures::yield_now;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{Level, Output, Pull, Speed};
use embassy_stm32::mode::Async;
use embassy_stm32::rcc::{Hse, HseMode, Pll, PllMul, PllPDiv, PllPreDiv, PllSource, Sysclk};
use embassy_stm32::time::Hertz;
use embassy_stm32::{bind_interrupts, interrupt};

bind_interrupts!(struct Irqs {
    EXTI0 => exti::InterruptHandler<interrupt::typelevel::EXTI0>;
    EXTI1 => exti::InterruptHandler<interrupt::typelevel::EXTI1>;
    EXTI4 => exti::InterruptHandler<interrupt::typelevel::EXTI4>;
    EXTI9_5 => exti::InterruptHandler<interrupt::typelevel::EXTI9_5>;
});
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Ticker, Timer};
use static_cell::StaticCell;

use st7789_fsmc::{LCD_HEIGHT, LCD_WIDTH, St7789Fsmc};

const WIFI_ICON: ImageData<'static> = image!(
    "assets/wifi.svg",
    format = alpha8,
    size = (16, 16)
);
const UI_FONT_BYTES: &[u8] = include_bytes!("../assets/ui_14.euf");

enum SparkFont {
    Euf(EufFont<'static>),
    Fallback(BuiltinFont),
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

#[derive(Clone, Copy)]
struct TelemetrySample {
    cpu_pct: u32,
    temp_pct: u32,
    battery_pct: u32,
    manual: bool,
}

static INPUT_CH: Channel<CriticalSectionRawMutex, RawInput, 16> = Channel::new();
static TELEMETRY_CH: Channel<CriticalSectionRawMutex, TelemetrySample, 4> = Channel::new();
static SYNC_SIGNAL: Signal<CriticalSectionRawMutex, ()> = Signal::new();

static FRAMEBUFFER: StaticCell<[u16; (LCD_WIDTH as usize) * (LCD_HEIGHT as usize)]> =
    StaticCell::new();

#[derive(Clone, Copy, Debug)]
enum Msg {
    ToggleTheme,
    ToggleLang,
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

struct DashboardState {
    dark_mode: bool,
    zh_cn: bool,
    active_tab: usize,
    wifi_enabled: bool,
    backlight: i32,
    cpu_pct: u32,
    temp_pct: u32,
    battery_pct: u32,
    auto_reconnect: bool,
    low_power: bool,
    power_mode: usize,
    display_profile: usize,
    selected_node: usize,
    active_preset: usize,
    bench_heavy: bool,
    bench_frame: u32,
    balls: [Ball; BALL_COUNT],
    cpu_history: [i32; 16],
    toasts: ToastManager<4>,
}

impl DashboardState {
    const fn new() -> Self {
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

    fn push_cpu_sample(&mut self, val: u32) {
        self.cpu_history.rotate_left(1);
        if let Some(last) = self.cpu_history.last_mut() {
            *last = val as i32;
        }
    }

    fn nodes(&self) -> &[&'static str] {
        NODES
    }

    fn step_bench(&mut self) {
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

fn build_header() -> impl Widget<DashboardState, Msg> {
    Row::new()
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            Row::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                Image::new(WIFI_ICON).tint(ColorToken::Primary),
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
        // Animated equalizer bars along the bottom
        let bar_w = 14u32;
        for i in 0..12u32 {
            let phase = (state.bench_frame.wrapping_mul(3).wrapping_add(i * 19)) % 64;
            let h = if phase < 32 { phase } else { 64 - phase }.max(4);
            let x = 6 + (i * 17) as i32;
            let y = 122 - h as i32;
            let col = Color::rgba(59, 130, 246, 120);
            p.draw_rounded_rect(Rect::new(x, y, bar_w, h), 3, Some(col), None)?;
        }

        // Bouncing anti-aliased circles (+ connecting SDF lines in Heavy mode)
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

fn build_root() -> impl Widget<DashboardState, Msg> {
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
        .children((build_header(), tabs));

    ToastOverlay::new(page, |s: &DashboardState| &s.toasts)
}

/// Async hardware EXTI button task (zero polling!).
/// - `PC0` (KEY_LEFT):  Previous / Adjust -1
/// - `PC4` (KEY_RIGHT): Next / Adjust +1
/// - `PC5` (KEY_UP):    Confirm / Toggle edit mode
/// - `PC1` (KEY_DOWN):  Back / Exit edit mode
#[embassy_executor::task]
async fn input_task(
    mut key_left: ExtiInput<'static, Async>,
    mut key_right: ExtiInput<'static, Async>,
    mut key_up: ExtiInput<'static, Async>,
    mut key_down: ExtiInput<'static, Async>,
) {
    loop {
        match select4(
            key_left.wait_for_falling_edge(),
            key_right.wait_for_falling_edge(),
            key_up.wait_for_falling_edge(),
            key_down.wait_for_falling_edge(),
        )
        .await
        {
            Either4::First(()) => {
                Timer::after_millis(25).await;
                if key_left.is_low() {
                    INPUT_CH
                        .send(RawInput::Encoder {
                            delta: -1,
                            pressed: false,
                        })
                        .await;
                }
            }
            Either4::Second(()) => {
                Timer::after_millis(25).await;
                if key_right.is_low() {
                    INPUT_CH
                        .send(RawInput::Encoder {
                            delta: 1,
                            pressed: false,
                        })
                        .await;
                }
            }
            Either4::Third(()) => {
                Timer::after_millis(25).await;
                if key_up.is_low() {
                    INPUT_CH
                        .send(RawInput::Encoder {
                            delta: 0,
                            pressed: true,
                        })
                        .await;
                }
            }
            Either4::Fourth(()) => {
                Timer::after_millis(25).await;
                if key_down.is_low() {
                    INPUT_CH
                        .send(RawInput::Key {
                            code: DefaultKey::Back,
                            state: KeyState::Down,
                        })
                        .await;
                }
            }
        }
    }
}

/// Async background telemetry task: reacts immediately to `SYNC_SIGNAL` from the UI
/// OR samples periodically every 2 seconds without ever blocking rendering.
#[embassy_executor::task]
async fn telemetry_task(mut led_red: Output<'static>) {
    let mut seq: u32 = 0;
    loop {
        let manual = matches!(
            select(SYNC_SIGNAL.wait(), Timer::after_secs(2)).await,
            Either::First(())
        );

        // Simulate async I2C/SPI sensor read or Wi-Fi RPC while blinking Red LED
        led_red.set_low(); // active-low LED on Spark V1
        if manual {
            Timer::after_millis(180).await;
        } else {
            Timer::after_millis(40).await;
        }
        led_red.set_high();

        seq = seq.wrapping_add(1);
        let sample = TelemetrySample {
            cpu_pct: 25 + ((seq * 13) % 65),
            temp_pct: 42 + ((seq * 7) % 40),
            battery_pct: 95u32.saturating_sub((seq * 3) % 45),
            manual,
        };
        let _ = TELEMETRY_CH.try_send(sample);
    }
}

/// Async Blue LED (`PF11`) heartbeat proving the Embassy executor stays responsive.
#[embassy_executor::task]
async fn heartbeat_task(mut led_blue: Output<'static>) {
    loop {
        led_blue.toggle();
        Timer::after_millis(500).await;
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    // Configure STM32F407ZGT6 to 168 MHz from 8 MHz HSE crystal
    let mut cfg = embassy_stm32::Config::default();
    cfg.rcc.hse = Some(Hse {
        freq: Hertz(8_000_000),
        mode: HseMode::Oscillator,
    });
    cfg.rcc.pll_src = PllSource::HSE;
    cfg.rcc.pll = Some(Pll {
        prediv: PllPreDiv::DIV8,
        mul: PllMul::MUL336,
        divp: Some(PllPDiv::DIV2), // 168 MHz SYSCLK
        divq: None,
        divr: None,
    });
    cfg.rcc.sys = Sysclk::PLL1_P;
    cfg.rcc.ahb_pre = embassy_stm32::rcc::AHBPrescaler::DIV1;
    cfg.rcc.apb1_pre = embassy_stm32::rcc::APBPrescaler::DIV4; // 42 MHz
    cfg.rcc.apb2_pre = embassy_stm32::rcc::APBPrescaler::DIV2; // 84 MHz

    let p = embassy_stm32::init(cfg);
    info!("Easy UI STM32F407 Spark V1 (168 MHz, full async Embassy) booting...");

    // Spawn async LED heartbeat & telemetry tasks
    let led_blue = Output::new(p.PF11, Level::High, Speed::Low);
    let led_red = Output::new(p.PF12, Level::High, Speed::Low);
    spawner.must_spawn(heartbeat_task(led_blue));
    spawner.must_spawn(telemetry_task(led_red));

    // Spawn async EXTI button task (Spark V1 4 onboard buttons, active-low)
    let key_left = ExtiInput::new(p.PC0, p.EXTI0, Pull::Up, Irqs);
    let key_down = ExtiInput::new(p.PC1, p.EXTI1, Pull::Up, Irqs);
    let key_right = ExtiInput::new(p.PC4, p.EXTI4, Pull::Up, Irqs);
    let key_up = ExtiInput::new(p.PC5, p.EXTI5, Pull::Up, Irqs);
    spawner.must_spawn(input_task(key_left, key_right, key_up, key_down));

    // Initialize onboard 240x240 ST7789V3 over 8-bit 8080 FSMC
    let lcd_rst = Output::new(p.PD3, Level::High, Speed::Low);
    let lcd_bl = Output::new(p.PF9, Level::Low, Speed::Low);
    let mut lcd = St7789Fsmc::init(lcd_rst, lcd_bl).await;
    info!("ST7789V3 FSMC initialized (ID = 0x{:04x})", lcd.read_id());

    // Allocate static 240x240 RGB565 framebuffer (112.5 KB, zero heap)
    let fb: &'static mut [u16; (LCD_WIDTH as usize) * (LCD_HEIGHT as usize)] =
        FRAMEBUFFER.init([0u16; (LCD_WIDTH as usize) * (LCD_HEIGHT as usize)]);

    let font = EufFont::parse(UI_FONT_BYTES)
        .map_or(SparkFont::Fallback(BuiltinFont), SparkFont::Euf);
    let mut app = App::with_fonts(build_root(), Theme::dark(), font);
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));

    let mut state = DashboardState::new();
    let mapper = DefaultInputMapper;

    // Initial full render + flush
    {
        let mut renderer = Rgb565Framebuffer::new(fb, u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
        let Ok(()) = app.render(&state, &mut renderer);
    }
    lcd.flush_full(fb);

    // 60 FPS frame ticker; CPU sleeps in WFI when idle and wakes on EXTI or telemetry!
    let mut ticker = Ticker::every(Duration::from_millis(16));
    let mut last_tick = Instant::now();

    loop {
        if state.active_tab == 3 {
            // Uncapped continuous stress benchmark mode: yield once per frame so EXTI/LED tasks run smoothly
            while let Ok(raw) = INPUT_CH.try_receive() {
                if let Some(msg) = app.handle_raw_input(&mut state, raw, &mapper) {
                    match msg {
                        Msg::ToggleTheme => {
                            state.dark_mode = !state.dark_mode;
                            if state.dark_mode {
                                app.set_theme(Theme::dark());
                            } else {
                                app.set_theme(Theme::light());
                            }
                        }
                        Msg::ToggleLang => {
                            state.zh_cn = !state.zh_cn;
                            state.toasts.info(if state.zh_cn {
                                "已切换：简体中文"
                            } else {
                                "Switched: English"
                            });
                            app.mark_dirty();
                        }
                        Msg::TriggerAsyncSync => {
                            state.toasts.info(if state.zh_cn {
                                "正在异步同步..."
                            } else {
                                "Syncing async..."
                            });
                            SYNC_SIGNAL.signal(());
                        }
                    }
                }
            }
            while let Ok(sample) = TELEMETRY_CH.try_receive() {
                if state.wifi_enabled || sample.manual {
                    state.cpu_pct = sample.cpu_pct;
                    state.temp_pct = sample.temp_pct;
                    state.battery_pct = sample.battery_pct;
                }
            }
            let now = Instant::now();
            let dt_ms = now.duration_since(last_tick).as_millis().min(100) as u32;
            last_tick = now;
            state.step_bench();
            let _ = app.tick(dt_ms.max(1));
            let _ = state.toasts.tick(dt_ms);
            app.mark_dirty();

            let mut renderer =
                Rgb565Framebuffer::new(fb, u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
            let Ok(flushed) = app.render_dirty(&state, &mut renderer);
            let bbox =
                flushed.bounding_box(Size::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT)));
            if !bbox.is_empty() {
                lcd.flush_rect(fb, bbox);
            }
            yield_now().await;
            continue;
        }

        match select3(INPUT_CH.receive(), TELEMETRY_CH.receive(), ticker.next()).await {
            Either3::First(raw) => {
                if let Some(msg) = app.handle_raw_input(&mut state, raw, &mapper) {
                    match msg {
                        Msg::ToggleTheme => {
                            state.dark_mode = !state.dark_mode;
                            if state.dark_mode {
                                app.set_theme(Theme::dark());
                            } else {
                                app.set_theme(Theme::light());
                            }
                        }
                        Msg::ToggleLang => {
                            state.zh_cn = !state.zh_cn;
                            state.toasts.info(if state.zh_cn {
                                "已切换：简体中文"
                            } else {
                                "Switched: English"
                            });
                            app.mark_dirty();
                        }
                        Msg::TriggerAsyncSync => {
                            state.toasts.info(if state.zh_cn {
                                "正在异步同步..."
                            } else {
                                "Syncing async..."
                            });
                            app.mark_dirty();
                            SYNC_SIGNAL.signal(());
                        }
                    }
                }
            }
            Either3::Second(sample) => {
                if state.wifi_enabled || sample.manual {
                    state.cpu_pct = sample.cpu_pct;
                    state.temp_pct = sample.temp_pct;
                    state.battery_pct = sample.battery_pct;
                    state.push_cpu_sample(sample.cpu_pct);
                    if sample.manual {
                        state.toasts.success(if state.zh_cn {
                            "异步同步完成！"
                        } else {
                            "Async sync OK!"
                        });
                    }
                    app.mark_dirty();
                }
            }
            Either3::Third(()) => {
                let now = Instant::now();
                let dt_ms = now.duration_since(last_tick).as_millis().min(100) as u32;
                last_tick = now;
                if let Some(msg) = app.tick_gestures(&mut state, dt_ms) {
                    match msg {
                        Msg::ToggleTheme => {
                            state.dark_mode = !state.dark_mode;
                            if state.dark_mode {
                                app.set_theme(Theme::dark());
                            } else {
                                app.set_theme(Theme::light());
                            }
                        }
                        Msg::ToggleLang => {
                            state.zh_cn = !state.zh_cn;
                            state.toasts.info(if state.zh_cn {
                                "已切换：简体中文"
                            } else {
                                "Switched: English"
                            });
                            app.mark_dirty();
                        }
                        Msg::TriggerAsyncSync => {
                            state.toasts.info(if state.zh_cn {
                                "正在异步同步..."
                            } else {
                                "Syncing async..."
                            });
                            app.mark_dirty();
                            SYNC_SIGNAL.signal(());
                        }
                    }
                }
                let _ = app.tick(dt_ms);
                if state.toasts.tick(dt_ms) {
                    app.mark_dirty();
                }
            }
        }

        if app.is_dirty() {
            let mut renderer =
                Rgb565Framebuffer::new(fb, u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
            let Ok(flushed) = app.render_dirty(&state, &mut renderer);
            let bbox = flushed.bounding_box(Size::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT)));
            if !bbox.is_empty() {
                lcd.flush_rect(fb, bbox);
            }
        }
    }
}
