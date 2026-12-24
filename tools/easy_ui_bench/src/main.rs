//! Zero-dependency performance and static RAM footprint benchmark suite for Easy UI.
//!
//! Covers six key embedded UI regression redlines:
//! 1. Core rendering primitives (`fill_rect`, SDF `draw_rounded_rect`, `draw_circle`, `draw_line`, `draw_text`)
//! 2. Layout engine (nested Flex dashboard + 1,000-item virtual `ListView`)
//! 3. Text wrapping (`TextOverflow::Wrap` with mixed ASCII + CJK)
//! 4. Full-frame, dirty-region partial refresh, and low-RAM strip framebuffer pipelines
//! 5. Input / gesture dispatch and focus-ring animation ticks
//! 6. Compile-time RAM footprint (`size_of::<T>()`) of core style, theme, widgets, and `App`
//!
//! Usage:
//! - Run benchmarks:
//!   `cargo run --release -p easy_ui_bench`
//! - Save a new baseline:
//!   `cargo run --release -p easy_ui_bench -- --save-baseline tools/easy_ui_bench/baseline.tsv`
//! - Check against a saved baseline (CI / pre-release regression gate):
//!   `cargo run --release -p easy_ui_bench -- --check-baseline tools/easy_ui_bench/baseline.tsv`

#![forbid(unsafe_code)]

use core::convert::Infallible;
use core::hint::black_box;
use core::mem::{size_of, size_of_val};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use easy_ui_core::input::FocusManager;
use easy_ui_core::prelude::*;
use easy_ui_core::render::ClipStack;
use easy_ui_core::widget::EmptyChildren;
use easy_ui_soft::{Rgb32Framebuffer, Rgb565Framebuffer, render_rgb565_strips};

const DEFAULT_WARMUP: usize = 6;
const DEFAULT_SAMPLES: usize = 31;
const DEFAULT_MAX_REGRESSION_PCT: f64 = 15.0;
const MIN_NOISE_FLOOR_NS: u64 = 500;

#[derive(Clone, Copy, Debug)]
enum BenchMsg {
    Mode,
    Sync,
    Reset,
    Select,
}

struct BenchState {
    wifi_on: bool,
    brightness: i32,
    cpu_pct: u32,
    temp_pct: u32,
    battery_pct: u32,
    items: Vec<&'static str>,
}

impl BenchState {
    fn new(item_count: usize) -> Self {
        let mut items = Vec::with_capacity(item_count);
        for i in 0..item_count {
            let label = match i % 4 {
                0 => "ESP32-C6 Gateway   (-42 dBm)",
                1 => "STM32F407 Motor    (-51 dBm)",
                2 => "nRF52840 Sensor    (-63 dBm)",
                _ => "RP2040 Relay Hub   (-69 dBm)",
            };
            items.push(label);
        }
        Self {
            wifi_on: true,
            brightness: 72,
            cpu_pct: 42,
            temp_pct: 61,
            battery_pct: 86,
            items,
        }
    }

    fn items(&self) -> &[&'static str] {
        &self.items
    }
}

struct TimingResult {
    name: &'static str,
    median_ns: u64,
    p95_ns: u64,
    min_ns: u64,
}

struct RamResult {
    name: &'static str,
    bytes: usize,
}

struct CliConfig {
    warmup: usize,
    samples: usize,
    save_baseline: Option<PathBuf>,
    check_baseline: Option<PathBuf>,
    max_regression_pct: f64,
    max_ram_increase: usize,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            warmup: DEFAULT_WARMUP,
            samples: DEFAULT_SAMPLES,
            save_baseline: None,
            check_baseline: None,
            max_regression_pct: DEFAULT_MAX_REGRESSION_PCT,
            max_ram_increase: 0,
        }
    }
}

fn parse_args() -> Result<CliConfig, String> {
    let mut cfg = CliConfig::default();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--warmup" => {
                let val = args
                    .next()
                    .ok_or_else(|| String::from("--warmup requires a number"))?;
                cfg.warmup = val
                    .parse::<usize>()
                    .map_err(|e| format!("invalid --warmup value '{val}': {e}"))?;
            }
            "--samples" => {
                let val = args
                    .next()
                    .ok_or_else(|| String::from("--samples requires a number"))?;
                cfg.samples = val
                    .parse::<usize>()
                    .map_err(|e| format!("invalid --samples value '{val}': {e}"))?
                    .max(1);
            }
            "--save-baseline" => {
                let val = args
                    .next()
                    .ok_or_else(|| String::from("--save-baseline requires a file path"))?;
                cfg.save_baseline = Some(PathBuf::from(val));
            }
            "--check-baseline" => {
                let val = args
                    .next()
                    .ok_or_else(|| String::from("--check-baseline requires a file path"))?;
                cfg.check_baseline = Some(PathBuf::from(val));
            }
            "--max-regression-pct" => {
                let val = args
                    .next()
                    .ok_or_else(|| String::from("--max-regression-pct requires a number"))?;
                cfg.max_regression_pct = val
                    .parse::<f64>()
                    .map_err(|e| format!("invalid --max-regression-pct value '{val}': {e}"))?;
            }
            "--max-ram-increase" => {
                let val = args
                    .next()
                    .ok_or_else(|| String::from("--max-ram-increase requires a byte count"))?;
                cfg.max_ram_increase = val
                    .parse::<usize>()
                    .map_err(|e| format!("invalid --max-ram-increase value '{val}': {e}"))?;
            }
            "--help" | "-h" => {
                println!(
                    "Usage: easy_ui_bench [OPTIONS]\n\
                     \n\
                     Options:\n\
                       --warmup <N>               Warmup batches (default: {DEFAULT_WARMUP})\n\
                       --samples <N>              Measured sample batches (default: {DEFAULT_SAMPLES})\n\
                       --save-baseline <PATH>     Write current results as baseline TSV\n\
                       --check-baseline <PATH>    Compare against baseline TSV and fail on regression\n\
                       --max-regression-pct <PCT> Max allowed timing regression %% (default: {DEFAULT_MAX_REGRESSION_PCT})\n\
                       --max-ram-increase <BYTES> Max allowed static RAM growth in bytes (default: 0)"
                );
                std::process::exit(0);
            }
            other => {
                return Err(format!("unknown argument: {other}"));
            }
        }
    }
    Ok(cfg)
}

fn measure<F>(name: &'static str, iters_per_sample: u32, cfg: &CliConfig, mut f: F) -> TimingResult
where
    F: FnMut(),
{
    let batch = iters_per_sample.max(1);
    for _ in 0..cfg.warmup {
        for _ in 0..batch {
            f();
        }
    }

    let mut samples = Vec::with_capacity(cfg.samples);
    for _ in 0..cfg.samples {
        let start = Instant::now();
        for _ in 0..batch {
            f();
        }
        let elapsed_ns = start.elapsed().as_nanos();
        let per_iter = (elapsed_ns / u128::from(batch)).min(u128::from(u64::MAX)) as u64;
        samples.push(per_iter);
    }

    samples.sort_unstable();
    let len = samples.len();
    let median_ns = samples.get(len / 2).copied().unwrap_or(0);
    let p95_idx = (len.saturating_mul(95) / 100).min(len.saturating_sub(1));
    let p95_ns = samples.get(p95_idx).copied().unwrap_or(median_ns);
    let min_ns = samples.first().copied().unwrap_or(0);

    TimingResult {
        name,
        median_ns,
        p95_ns,
        min_ns,
    }
}

const CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .radius(8)
    .border(1, ColorValue::Token(ColorToken::Border))
    .padding(Edges::all(8));

fn build_dashboard_ui() -> impl Widget<BenchState, BenchMsg> {
    Column::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Edges::all(8))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            // Header
            Row::new()
                .style(CARD_STYLE)
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Label::new("EasyUI Telemetry")
                        .font(FontId::MEDIUM)
                        .text_token(ColorToken::Primary),
                    Button::new("Mode")
                        .on_click(BenchMsg::Mode)
                        .padding(Edges::xy(8, 4))
                        .radius(6),
                )),
            // Gauges row
            Row::new()
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Column::new()
                        .style(CARD_STYLE)
                        .flex_grow(1)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &BenchState| s.cpu_pct, 100)
                                .size(52.px(), 52.px()),
                            Label::new("CPU").text_token(ColorToken::TextMuted),
                        )),
                    Column::new()
                        .style(CARD_STYLE)
                        .flex_grow(1)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &BenchState| s.temp_pct, 100)
                                .size(52.px(), 52.px()),
                            Label::new("Temp").text_token(ColorToken::TextMuted),
                        )),
                    Column::new()
                        .style(CARD_STYLE)
                        .flex_grow(1)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &BenchState| s.battery_pct, 100)
                                .size(52.px(), 52.px()),
                            Label::new("Batt").text_token(ColorToken::TextMuted),
                        )),
                )),
            // Controls card
            Column::new()
                .style(CARD_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Switch::new(|s: &BenchState| s.wifi_on)
                        .label("Wi-Fi Uplink")
                        .on_toggle_state(|s, v| s.wifi_on = v),
                    Slider::new(|s: &BenchState| s.brightness, 0, 100)
                        .step(5)
                        .on_change_state(|s, v| s.brightness = v),
                    ProgressBar::new(|s: &BenchState| s.battery_pct, 100).show_percent(true),
                )),
            // Footer actions
            Row::new()
                .gap(6.px())
                .main_align(MainAlign::SpaceBetween)
                .children((
                    Button::new("Sync")
                        .flex_grow(1)
                        .on_click(BenchMsg::Sync),
                    Button::new("Reset")
                        .flex_grow(1)
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .on_click(BenchMsg::Reset),
                )),
        ))
}

fn bench_primitives(cfg: &CliConfig, results: &mut Vec<TimingResult>) {
    // 1. RGB565 full-screen fill_rect (240x240)
    let mut buf565 = vec![0u16; 240 * 240];
    let mut fb565 = Rgb565Framebuffer::new(&mut buf565, 240, 240);
    let full_rect = Rect::new(0, 0, 240, 240);
    let fill_color = Color::rgb(24, 32, 48);
    results.push(measure("prim_rgb565_fill_rect_240x240", 50, cfg, || {
        fb565.clear_dirty();
        let _ = fb565.fill_rect(full_rect, fill_color);
        black_box(fb565.dirty_rect());
    }));

    // 2. RGB565 SDF anti-aliased rounded rects with borders (20 cards)
    let card_bg = Color::rgb(31, 41, 55);
    let card_border = Color::rgb(59, 130, 246);
    results.push(measure("prim_rgb565_rounded_rect_20x", 20, cfg, || {
        fb565.clear_dirty();
        for i in 0..20i32 {
            let x = (i % 4).saturating_mul(58).saturating_add(4);
            let y = (i / 4).saturating_mul(46).saturating_add(4);
            let _ = fb565.draw_rounded_rect(
                Rect::new(x, y, 52, 40),
                8,
                Some(card_bg),
                Some((2, card_border)),
            );
        }
        black_box(fb565.dirty_rect());
    }));

    // 3. RGB565 circles + lines (12 circles + 12 lines)
    let accent = Color::rgb(56, 189, 248);
    let line_col = Color::rgb(249, 115, 22);
    results.push(measure("prim_rgb565_circle_line_12x", 15, cfg, || {
        fb565.clear_dirty();
        for i in 0..12i32 {
            let cx = 24i32.saturating_add((i % 4).saturating_mul(60));
            let cy = 32i32.saturating_add((i / 4).saturating_mul(72));
            let _ = fb565.draw_circle(Point::new(cx, cy), 18, Some(accent), Some((2, Color::WHITE)));
            let _ = fb565.draw_line(
                Point::new(cx.saturating_sub(16), cy.saturating_sub(12)),
                Point::new(cx.saturating_add(20), cy.saturating_add(14)),
                2,
                line_col,
            );
        }
        black_box(fb565.dirty_rect());
    }));

    // 4. RGB565 built-in 8x8 text (40 lines)
    results.push(measure("prim_rgb565_text_8x8_40lines", 20, cfg, || {
        fb565.clear_dirty();
        for i in 0..40i32 {
            let y = (i % 20).saturating_mul(11).saturating_add(4);
            let _ = fb565.draw_text(
                Point::new(8, y),
                "Node STM32F407: 42.8C OK",
                FontId::SMALL,
                Color::WHITE,
            );
        }
        black_box(fb565.dirty_rect());
    }));

    // 5. RGB565 linear gradient rounded rects (20 cards)
    let grad_start = Color::rgb(37, 99, 235);
    let grad_end = Color::rgb(17, 24, 39);
    results.push(measure("prim_rgb565_gradient_rect_20x", 15, cfg, || {
        fb565.clear_dirty();
        for i in 0..20i32 {
            let x = (i % 4).saturating_mul(58).saturating_add(4);
            let y = (i / 4).saturating_mul(46).saturating_add(4);
            let _ = fb565.draw_gradient_rounded_rect(
                Rect::new(x, y, 52, 40),
                8,
                grad_start,
                grad_end,
                GradientDir::Vertical,
                None,
            );
        }
        black_box(fb565.dirty_rect());
    }));

    // 6. RGB32 desktop framebuffer rounded rects (20 cards)
    let mut buf32 = vec![0u32; 240 * 240];
    let mut fb32 = Rgb32Framebuffer::new(&mut buf32, 240, 240);
    results.push(measure("prim_rgb32_rounded_rect_20x", 20, cfg, || {
        fb32.clear_dirty();
        for i in 0..20i32 {
            let x = (i % 4).saturating_mul(58).saturating_add(4);
            let y = (i / 4).saturating_mul(46).saturating_add(4);
            let _ = fb32.draw_rounded_rect(
                Rect::new(x, y, 52, 40),
                8,
                Some(card_bg),
                Some((2, card_border)),
            );
        }
        black_box(fb32.dirty_rect());
    }));

    // 7. RGB565 1:1 64x64 image blit across 8 horizontal strips (30px each)
    let mut img_bytes = vec![0u8; 64 * 64 * 2];
    for (i, chunk) in img_bytes.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let px = Rgb565::from_rgb8(((i * 5) & 0xFF) as u8, ((i * 3) & 0xFF) as u8, 200).0;
        *chunk = px.to_be_bytes();
    }
    let img_data = ImageData::from_rgb565(64, 64, &img_bytes);
    let mut img_app = App::new(
        Column::new()
            .width(Length::Fill)
            .height(Length::Fill)
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((Image::new(img_data).fit(ImageFit::Original).size(64.px(), 64.px()),)),
        Theme::dark(),
    );
    let img_state = BenchState::new(4);
    let mut img_strip = vec![0u16; 240 * 30];
    results.push(measure("prim_rgb565_image_64x64_8strip", 20, cfg, || {
        img_app.mark_dirty();
        let mut checksum = 0u32;
        let _: Result<(), Infallible> =
            render_rgb565_strips::<_, _, BenchState, BenchMsg, _, Infallible>(
                &mut img_app,
                &img_state,
                &mut img_strip,
                240,
                240,
                30,
                |_r, px| {
                    checksum = checksum.wrapping_add(u32::from(px.first().copied().unwrap_or(0)));
                    Ok(())
                },
            );
        black_box(checksum);
    }));

    // 8. RGB565 translucent Modal backdrop (240x240 alpha overlay)
    let mut modal_app = App::new(
        Modal::new(
            Column::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .children((Label::new("Background"),)),
            |_s: &BenchState| true,
        ),
        Theme::dark(),
    );
    results.push(measure("prim_rgb565_modal_240x240", 15, cfg, || {
        fb565.clear_dirty();
        modal_app.mark_dirty();
        let _ = modal_app.render_dirty::<BenchState, BenchMsg, _>(&img_state, &mut fb565);
        black_box(fb565.dirty_rect());
    }));

    // 9. RGB565 Spinner (36x36 rotating arc)
    let mut spinner_app = App::new(
        Column::new()
            .width(Length::Fill)
            .height(Length::Fill)
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((Spinner::new().size(36.px(), 36.px()),)),
        Theme::dark(),
    );
    results.push(measure("prim_rgb565_spinner_36x36", 30, cfg, || {
        fb565.clear_dirty();
        let _ = spinner_app.tick::<BenchState, BenchMsg>(16);
        spinner_app.mark_dirty();
        let _ = spinner_app.render_dirty::<BenchState, BenchMsg, _>(&img_state, &mut fb565);
        black_box(fb565.dirty_rect());
    }));
}

fn bench_layout_and_text(cfg: &CliConfig, results: &mut Vec<TimingResult>) {
    let theme = Theme::dark();
    let fonts = BuiltinFont;
    let state = BenchState::new(1000);
    let dashboard = build_dashboard_ui();
    let vp240 = Size::new(240, 240);

    // 1. Dashboard layout measurement
    results.push(measure("layout_dashboard_240x240", 200, cfg, || {
        let ctx = LayoutCtx {
            theme: &theme,
            inherited: InheritedStyle::root(),
            fonts: &fonts,
        };
        let sz = dashboard.measure(&state, vp240, &ctx);
        black_box(sz);
    }));

    // 2. Virtual ListView with 1,000 items (measure + render visible viewport)
    let list: ListView<BenchState, &'static str, BenchMsg> =
        ListView::new(BenchState::items, |item| *item)
            .item_height(24.px())
            .width(Length::Fill)
            .height(Length::Fill)
            .on_select(|_| BenchMsg::Select);
    let mut list_app = App::new(list, Theme::dark());
    let mut list_buf = vec![0u16; 240 * 240];
    let mut list_fb = Rgb565Framebuffer::new(&mut list_buf, 240, 240);
    results.push(measure("listview_1000_items_render", 25, cfg, || {
        list_fb.clear_dirty();
        list_app.mark_dirty();
        let _ = list_app.render_dirty(&state, &mut list_fb);
        black_box(list_fb.dirty_rect());
    }));

    // 3. Multi-line wrapped Label (ASCII + CJK mixed)
    let wrapped = Label::new(
        "Easy UI 嵌入式框架支持零拷贝多行自动换行与中英文混排断行测试: STM32F407 + ESP32-C6 240x240 LCD.",
    )
    .text_overflow(TextOverflow::Wrap)
    .width(Length::Px(220));
    let mut wrap_app: App<Label<'static>> = App::new(wrapped, Theme::dark());
    let mut buf565 = vec![0u16; 240 * 120];
    let mut fb565 = Rgb565Framebuffer::new(&mut buf565, 240, 120);
    results.push(measure("text_wrap_layout_and_render", 50, cfg, || {
        fb565.clear_dirty();
        wrap_app.mark_dirty();
        let _ = wrap_app.render_dirty::<BenchState, BenchMsg, _>(&state, &mut fb565);
        black_box(fb565.dirty_rect());
    }));
}

fn bench_frame_pipelines(cfg: &CliConfig, results: &mut Vec<TimingResult>) {
    let state = BenchState::new(32);

    // 1. 240x240 RGB565 full frame render
    let mut app240 = App::new(build_dashboard_ui(), Theme::dark());
    let mut buf240 = vec![0u16; 240 * 240];
    let mut fb240 = Rgb565Framebuffer::new(&mut buf240, 240, 240);
    results.push(measure("frame_240x240_rgb565_full", 20, cfg, || {
        fb240.clear_dirty();
        app240.mark_dirty();
        let _ = app240.render_dirty(&state, &mut fb240);
        black_box(fb240.dirty_rect());
    }));

    // 2. 240x240 RGB565 dirty-region partial refresh (1 small widget rect)
    let dirty_patch = Rect::new(12, 148, 216, 28);
    results.push(measure("frame_240x240_rgb565_dirty_1rect", 40, cfg, || {
        fb240.clear_dirty();
        app240.invalidate_rect(dirty_patch);
        let _ = app240.render_dirty(&state, &mut fb240);
        black_box(fb240.dirty_rect());
    }));

    // 3. 240x240 RGB565 low-RAM 1/8 strip framebuffer (240x30 = 14.4 KB)
    let mut strip_buf = vec![0u16; 240 * 30];
    results.push(measure("frame_240x240_rgb565_strip_8x30", 15, cfg, || {
        app240.mark_dirty();
        let mut checksum = 0u32;
        let _: Result<(), Infallible> =
            render_rgb565_strips(&mut app240, &state, &mut strip_buf, 240, 240, 30, |_r, px| {
                checksum = checksum.wrapping_add(u32::from(px.first().copied().unwrap_or(0)));
                Ok(())
            });
        black_box(checksum);
    }));

    // 4. 480x320 RGB565 full frame render
    let mut app480 = App::new(build_dashboard_ui(), Theme::dark());
    let mut buf480 = vec![0u16; 480 * 320];
    let mut fb480 = Rgb565Framebuffer::new(&mut buf480, 480, 320);
    results.push(measure("frame_480x320_rgb565_full", 10, cfg, || {
        fb480.clear_dirty();
        app480.mark_dirty();
        let _ = app480.render_dirty(&state, &mut fb480);
        black_box(fb480.dirty_rect());
    }));
}

fn bench_input_and_anim(cfg: &CliConfig, results: &mut Vec<TimingResult>) {
    let mut state = BenchState::new(32);
    let mut app = App::new(build_dashboard_ui(), Theme::dark());
    let mut buf240 = vec![0u16; 240 * 240];
    let mut fb240 = Rgb565Framebuffer::new(&mut buf240, 240, 240);
    // Initial render to populate viewport and focus rects
    let _ = app.render_dirty(&state, &mut fb240);

    // 1. Focus navigation + 10x animation tick
    results.push(measure("input_focus_nav_and_10ticks", 200, cfg, || {
        let _ = app.handle_event(&mut state, UiEvent::Nav(NavEvent::Next));
        let mut moved = false;
        for _ in 0..10 {
            moved |= app.tick::<BenchState, BenchMsg>(16);
        }
        black_box(moved);
    }));

    // 2. Touch press -> release click dispatch across dashboard tree
    let tap_pt = Point::new(200, 22);
    results.push(measure("input_touch_click_dispatch", 200, cfg, || {
        let m1 = app.handle_raw_input(
            &mut state,
            RawInput::Touch {
                pos: tap_pt,
                state: TouchState::Down,
            },
            &DefaultInputMapper,
        );
        let m2 = app.handle_raw_input(
            &mut state,
            RawInput::Touch {
                pos: tap_pt,
                state: TouchState::Up,
            },
            &DefaultInputMapper,
        );
        black_box((m1, m2));
    }));
}

const ROOT_STYLE: Style = Style::new()
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(Edges::all(8));
const CARD_GROW_STYLE: Style = CARD_STYLE.flex_grow(1);
const EMPTY_STYLE: Style = Style::new();
const TITLE_STYLE: Style = Style::new()
    .font(FontId::MEDIUM)
    .text_color(ColorValue::Token(ColorToken::Primary));
const MUTED_STYLE: Style = Style::new().text_color(ColorValue::Token(ColorToken::TextMuted));
const GAUGE_STYLE: Style = Style::new().size(Px(52), Px(52));
const MODE_BTN_STYLE: Style = Style::new()
    .bg_token(ColorToken::Primary)
    .text_color(ColorValue::Token(ColorToken::OnPrimary))
    .radius(6)
    .padding(Edges::xy(8, 4));
const SYNC_BTN_STYLE: Style = Style::new()
    .bg_token(ColorToken::Primary)
    .text_color(ColorValue::Token(ColorToken::OnPrimary))
    .radius(6)
    .padding(Edges::xy(12, 8))
    .flex_grow(1);
const RESET_BTN_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .text_color(ColorValue::Token(ColorToken::Text))
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(6)
    .padding(Edges::xy(12, 8))
    .flex_grow(1);

fn build_dashboard_ui_static_styles() -> impl Widget<BenchState, BenchMsg> {
    Column::new()
        .static_style(&ROOT_STYLE)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new()
                .static_style(&CARD_STYLE)
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Label::new("EasyUI Telemetry").static_style(&TITLE_STYLE),
                    Button::new("Mode")
                        .static_style(&MODE_BTN_STYLE)
                        .on_click(BenchMsg::Mode),
                )),
            Row::new()
                .static_style(&EMPTY_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Column::new()
                        .static_style(&CARD_GROW_STYLE)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &BenchState| s.cpu_pct, 100)
                                .static_style(&GAUGE_STYLE),
                            Label::new("CPU").static_style(&MUTED_STYLE),
                        )),
                    Column::new()
                        .static_style(&CARD_GROW_STYLE)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &BenchState| s.temp_pct, 100)
                                .static_style(&GAUGE_STYLE),
                            Label::new("Temp").static_style(&MUTED_STYLE),
                        )),
                    Column::new()
                        .static_style(&CARD_GROW_STYLE)
                        .gap(4.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &BenchState| s.battery_pct, 100)
                                .static_style(&GAUGE_STYLE),
                            Label::new("Batt").static_style(&MUTED_STYLE),
                        )),
                )),
            Column::new()
                .static_style(&CARD_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Switch::new(|s: &BenchState| s.wifi_on)
                        .static_style(&EMPTY_STYLE)
                        .label("Wi-Fi Uplink")
                        .on_toggle_state(|s, v| s.wifi_on = v),
                    Slider::new(|s: &BenchState| s.brightness, 0, 100)
                        .static_style(&EMPTY_STYLE)
                        .step(5)
                        .on_change_state(|s, v| s.brightness = v),
                    ProgressBar::new(|s: &BenchState| s.battery_pct, 100)
                        .static_style(&EMPTY_STYLE)
                        .show_percent(true),
                )),
            Row::new()
                .static_style(&EMPTY_STYLE)
                .gap(6.px())
                .main_align(MainAlign::SpaceBetween)
                .children((
                    Button::new("Sync")
                        .static_style(&SYNC_BTN_STYLE)
                        .on_click(BenchMsg::Sync),
                    Button::new("Reset")
                        .static_style(&RESET_BTN_STYLE)
                        .on_click(BenchMsg::Reset),
                )),
        ))
}

fn collect_ram_footprints() -> Vec<RamResult> {
    let app = App::new(build_dashboard_ui(), Theme::dark());
    let app_static = App::new(build_dashboard_ui_static_styles(), Theme::dark());
    vec![
        RamResult {
            name: "ram_style",
            bytes: size_of::<Style>(),
        },
        RamResult {
            name: "ram_inherited_style",
            bytes: size_of::<InheritedStyle>(),
        },
        RamResult {
            name: "ram_theme",
            bytes: size_of::<Theme>(),
        },
        RamResult {
            name: "ram_label",
            bytes: size_of::<Label<'static>>(),
        },
        RamResult {
            name: "ram_label_static_style",
            bytes: size_of::<Label<'static, &'static Style>>(),
        },
        RamResult {
            name: "ram_button",
            bytes: size_of::<Button<'static, BenchState, BenchMsg>>(),
        },
        RamResult {
            name: "ram_button_static_style",
            bytes: size_of::<Button<'static, BenchState, BenchMsg, &'static Style>>(),
        },
        RamResult {
            name: "ram_slider",
            bytes: size_of::<Slider<BenchState, BenchMsg>>(),
        },
        RamResult {
            name: "ram_switch",
            bytes: size_of::<Switch<'static, BenchState, BenchMsg>>(),
        },
        RamResult {
            name: "ram_progress_bar",
            bytes: size_of::<ProgressBar<BenchState>>(),
        },
        RamResult {
            name: "ram_ring_gauge",
            bytes: size_of::<RingGauge<'static, BenchState>>(),
        },
        RamResult {
            name: "ram_flex_empty",
            bytes: size_of::<Flex<EmptyChildren, Style>>(),
        },
        RamResult {
            name: "ram_flex_2child_static",
            bytes: size_of::<
                Flex<
                    (Label<'static, &'static Style>, Label<'static, &'static Style>),
                    &'static Style,
                >,
            >(),
        },
        RamResult {
            name: "ram_euf_font",
            bytes: size_of::<EufFont<'static>>(),
        },
        RamResult {
            name: "ram_dirty_region",
            bytes: size_of::<DirtyRegion<8>>(),
        },
        RamResult {
            name: "ram_focus_manager",
            bytes: size_of::<FocusManager>(),
        },
        RamResult {
            name: "ram_clip_stack",
            bytes: size_of::<ClipStack<16>>(),
        },
        RamResult {
            name: "ram_dashboard_app",
            bytes: size_of_val(&app),
        },
        RamResult {
            name: "ram_dashboard_app_static_styles",
            bytes: size_of_val(&app_static),
        },
    ]
}

fn save_baseline(
    path: &PathBuf,
    timings: &[TimingResult],
    rams: &[RamResult],
) -> Result<(), String> {
    let mut out = String::from("# Easy UI benchmark baseline (tab-separated)\n");
    out.push_str("# kind\tname\tvalue\n");
    for t in timings {
        out.push_str(&format!("time_ns\t{}\t{}\n", t.name, t.median_ns));
    }
    for r in rams {
        out.push_str(&format!("ram_bytes\t{}\t{}\n", r.name, r.bytes));
    }
    fs::write(path, out).map_err(|e| format!("failed to write baseline '{}': {e}", path.display()))
}

struct BaselineData {
    time_ns: BTreeMap<String, u64>,
    ram_bytes: BTreeMap<String, usize>,
}

fn load_baseline(path: &PathBuf) -> Result<BaselineData, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read baseline '{}': {e}", path.display()))?;
    let mut data = BaselineData {
        time_ns: BTreeMap::new(),
        ram_bytes: BTreeMap::new(),
    };
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split('\t');
        let kind = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("");
        let val = parts.next().unwrap_or("");
        match kind {
            "time_ns" => {
                let parsed = val
                    .parse::<u64>()
                    .map_err(|e| format!("line {}: bad time_ns '{val}': {e}", idx + 1))?;
                data.time_ns.insert(name.to_owned(), parsed);
            }
            "ram_bytes" => {
                let parsed = val
                    .parse::<usize>()
                    .map_err(|e| format!("line {}: bad ram_bytes '{val}': {e}", idx + 1))?;
                data.ram_bytes.insert(name.to_owned(), parsed);
            }
            other => {
                return Err(format!("line {}: unknown record kind '{other}'", idx + 1));
            }
        }
    }
    Ok(data)
}

fn format_us(ns: u64) -> String {
    format!("{:.2} us", ns as f64 / 1000.0)
}

fn main() -> ExitCode {
    let cfg = match parse_args() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    let baseline = match &cfg.check_baseline {
        Some(path) => match load_baseline(path) {
            Ok(b) => Some(b),
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };

    let mode = if cfg!(feature = "fast-shapes") {
        "fast-shapes"
    } else {
        "default (256-level SDF AA)"
    };
    println!(
        "=== Easy UI Benchmark Suite ===\nMode: {mode} | Warmup: {} | Samples: {}\n",
        cfg.warmup, cfg.samples
    );

    let mut timings = Vec::new();
    bench_primitives(&cfg, &mut timings);
    bench_layout_and_text(&cfg, &mut timings);
    bench_frame_pipelines(&cfg, &mut timings);
    bench_input_and_anim(&cfg, &mut timings);
    let rams = collect_ram_footprints();

    let mut failures = 0usize;

    println!(
        "{:<34} {:>12} {:>12} {:>12} {:>14}",
        "Benchmark", "Median", "P95", "Min", "vs Baseline"
    );
    println!("{}", "-".repeat(88));
    for t in &timings {
        let diff_str = if let Some(base) = &baseline {
            if let Some(&base_ns) = base.time_ns.get(t.name) {
                let delta_ns = t.median_ns as i128 - base_ns as i128;
                let pct = if base_ns > 0 {
                    (delta_ns as f64 / base_ns as f64) * 100.0
                } else {
                    0.0
                };
                let regressed = delta_ns > i128::from(MIN_NOISE_FLOOR_NS)
                    && pct > cfg.max_regression_pct;
                if regressed {
                    failures = failures.saturating_add(1);
                    format!("{pct:+.1}% FAIL")
                } else {
                    format!("{pct:+.1}% OK")
                }
            } else {
                String::from("NEW")
            }
        } else {
            String::from("-")
        };

        println!(
            "{:<34} {:>12} {:>12} {:>12} {:>14}",
            t.name,
            format_us(t.median_ns),
            format_us(t.p95_ns),
            format_us(t.min_ns),
            diff_str
        );
    }

    println!(
        "\n{:<34} {:>12} {:>14}",
        "Static RAM Footprint", "Bytes", "vs Baseline"
    );
    println!("{}", "-".repeat(62));
    for r in &rams {
        let diff_str = if let Some(base) = &baseline {
            if let Some(&base_bytes) = base.ram_bytes.get(r.name) {
                let delta = r.bytes as isize - base_bytes as isize;
                if r.bytes > base_bytes.saturating_add(cfg.max_ram_increase) {
                    failures = failures.saturating_add(1);
                    format!("{delta:+} B FAIL")
                } else {
                    format!("{delta:+} B OK")
                }
            } else {
                String::from("NEW")
            }
        } else {
            String::from("-")
        };
        println!("{:<34} {:>10} B {:>14}", r.name, r.bytes, diff_str);
    }

    if let Some(path) = &cfg.save_baseline {
        if let Err(e) = save_baseline(path, &timings, &rams) {
            eprintln!("\nerror: {e}");
            return ExitCode::FAILURE;
        }
        println!("\nSaved baseline to {}", path.display());
    }

    if baseline.is_some() {
        if failures > 0 {
            eprintln!(
                "\nREGRESSION GATE FAILED: {failures} metric(s) exceeded threshold (time > +{:.1}% or RAM > +{} B).",
                cfg.max_regression_pct, cfg.max_ram_increase
            );
            return ExitCode::FAILURE;
        }
        println!(
            "\nREGRESSION GATE PASSED (time <= +{:.1}%, RAM <= +{} B).",
            cfg.max_regression_pct, cfg.max_ram_increase
        );
    }

    ExitCode::SUCCESS
}
