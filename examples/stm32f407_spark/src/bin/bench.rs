//! Automated on-device STM32F407ZGT6 hardware benchmark suite.
//!
//! Measures exact microsecond breakdown (`render_us`, `swap_us`, `flush_us`, `total_us`, `fps`)
//! across scenes (Home, FPS Light, FPS Heavy, Dense Text) and buffer/DMA modes:
//! - Full-FB (112.5 KB) + CPU FSMC
//! - Full-FB (112.5 KB) + Single-Frame DMA2 (with byte-swap)
//! - Full-FB (112.5 KB) + Single-Frame DMA2 (zero-swap ceiling)
//! - Dual-Strip 40px (38.4 KB) + Ping-Pong DMA2 (6 bands)
//! - Dual-Strip 80px (76.8 KB) + Ping-Pong DMA2 (3 bands)

#![no_std]
#![no_main]

#[path = "../st7789_fsmc.rs"]
mod st7789_fsmc;
#[path = "../ui.rs"]
mod ui;

use defmt::info;
use defmt_rtt as _;
use panic_probe as _;

use easy_ui_core::prelude::*;
use easy_ui_image::image;
use easy_ui_soft::{Rgb565Framebuffer, Rgb565StripFramebuffer};
use embassy_executor::Spawner;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::rcc::{Hse, HseMode, Pll, PllMul, PllPDiv, PllPreDiv, PllSource, Sysclk};
use embassy_stm32::time::Hertz;
use embassy_time::Instant;
use static_cell::StaticCell;

use st7789_fsmc::{LCD_HEIGHT, LCD_WIDTH, St7789Fsmc};
use ui::{DashboardState, Msg, SparkFont, build_root};

const WIFI_ICON: ImageData<'static> = image!(
    "assets/wifi.svg",
    format = alpha8,
    size = (16, 16)
);

const FULL_PIXELS: usize = (LCD_WIDTH as usize) * (LCD_HEIGHT as usize);
static FRAMEBUFFER: StaticCell<[u16; FULL_PIXELS]> = StaticCell::new();

const ITERS: u32 = 16;

fn bench_full_cpu<Root, F>(
    label: &str,
    app: &mut App<Root, F>,
    state: &mut DashboardState,
    lcd: &mut St7789Fsmc<'_>,
    fb: &mut [u16; FULL_PIXELS],
    step_bench: bool,
) where
    Root: Widget<DashboardState, Msg>,
    F: FontProvider,
{
    let mut render_sum = 0u64;
    let mut flush_sum = 0u64;
    let t_all = Instant::now();
    for _ in 0..ITERS {
        if step_bench {
            state.step_bench();
        }
        let t0 = Instant::now();
        {
            let mut r = Rgb565Framebuffer::new(fb, u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
            let Ok(()) = app.render(state, &mut r);
        }
        let t1 = Instant::now();
        lcd.flush_full(fb);
        let t2 = Instant::now();
        render_sum += t1.duration_since(t0).as_micros();
        flush_sum += t2.duration_since(t1).as_micros();
    }
    let total_us = t_all.duration_since(t_all).as_micros();
    let _ = total_us;
    let r_avg = (render_sum / u64::from(ITERS)) as u32;
    let f_avg = (flush_sum / u64::from(ITERS)) as u32;
    let tot = r_avg + f_avg;
    let fps = 1_000_000u32.checked_div(tot).unwrap_or(0);
    info!(
        "[{}] Full+CPU      | render={}us swap=0us flush={}us | total={}us ({} FPS)",
        label, r_avg, f_avg, tot, fps
    );
}

fn bench_full_dma<Root, F>(
    label: &str,
    app: &mut App<Root, F>,
    state: &mut DashboardState,
    lcd: &mut St7789Fsmc<'_>,
    fb: &mut [u16; FULL_PIXELS],
    step_bench: bool,
    do_swap: bool,
) where
    Root: Widget<DashboardState, Msg>,
    F: FontProvider,
{
    let mut render_sum = 0u64;
    let mut swap_sum = 0u64;
    let mut flush_sum = 0u64;
    for _ in 0..ITERS {
        if step_bench {
            state.step_bench();
        }
        let t0 = Instant::now();
        {
            let mut r = Rgb565Framebuffer::new_be(fb, u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
            let Ok(()) = app.render(state, &mut r);
        }
        let t1 = Instant::now();
        if do_swap {
            // Keep legacy swap benchmark path for reference
            for px in fb.iter_mut() {
                *px = px.swap_bytes();
            }
        }
        let t2 = Instant::now();
        lcd.flush_full_dma(fb);
        let t3 = Instant::now();
        render_sum += t1.duration_since(t0).as_micros();
        swap_sum += t2.duration_since(t1).as_micros();
        flush_sum += t3.duration_since(t2).as_micros();
    }
    let r_avg = (render_sum / u64::from(ITERS)) as u32;
    let s_avg = (swap_sum / u64::from(ITERS)) as u32;
    let f_avg = (flush_sum / u64::from(ITERS)) as u32;
    let tot = r_avg + s_avg + f_avg;
    let fps = 1_000_000u32.checked_div(tot).unwrap_or(0);
    let mode = if do_swap {
        "Full+DMA2+Swp"
    } else {
        "Full+DMA2(0sw)"
    };
    info!(
        "[{}] {} | render={}us swap={}us flush={}us | total={}us ({} FPS)",
        label, mode, r_avg, s_avg, f_avg, tot, fps
    );
}

fn bench_strip_dma<Root, F>(
    label: &str,
    strip_h: u32,
    app: &mut App<Root, F>,
    state: &mut DashboardState,
    lcd: &mut St7789Fsmc<'_>,
    fb: &mut [u16; FULL_PIXELS],
    step_bench: bool,
) where
    Root: Widget<DashboardState, Msg>,
    F: FontProvider,
{
    let w = u32::from(LCD_WIDTH);
    let h = u32::from(LCD_HEIGHT);
    let strip_px = (w as usize) * (strip_h as usize);
    let (buf_a, rest) = fb.split_at_mut(strip_px);
    let buf_b = &mut rest[..strip_px];

    let mut render_sum = 0u64;
    let mut swap_sum = 0u64;
    let mut dma_wait_sum = 0u64;
    let mut total_sum = 0u64;

    for _ in 0..ITERS {
        if step_bench {
            state.step_bench();
        }
        let tf0 = Instant::now();
        let mut y = 0u32;
        let mut use_a = true;
        while y < h {
            let bh = strip_h.min(h.saturating_sub(y));
            let is_last = y.saturating_add(bh) >= h;
            let active: &mut [u16] = if use_a { buf_a } else { buf_b };
            let band_rect = Rect::new(0, y as i32, w, bh);

            let t0 = Instant::now();
            {
                let mut strip = Rgb565StripFramebuffer::new_be(active, w, h, y, bh);
                let Ok(()) = app.render_band(state, &mut strip, band_rect, is_last);
            }
            let t1 = Instant::now();
            let px_len = (w as usize) * (bh as usize);
            let slice = &active[..px_len];
            let t2 = Instant::now();
            lcd.start_dma_band(band_rect, slice);
            let t3 = Instant::now();

            render_sum += t1.duration_since(t0).as_micros();
            swap_sum += t2.duration_since(t1).as_micros();
            dma_wait_sum += t3.duration_since(t2).as_micros();

            use_a = !use_a;
            y = y.saturating_add(bh);
        }
        let tw0 = Instant::now();
        lcd.wait_dma();
        let tf1 = Instant::now();
        dma_wait_sum += tf1.duration_since(tw0).as_micros();
        total_sum += tf1.duration_since(tf0).as_micros();
    }

    let r_avg = (render_sum / u64::from(ITERS)) as u32;
    let s_avg = (swap_sum / u64::from(ITERS)) as u32;
    let w_avg = (dma_wait_sum / u64::from(ITERS)) as u32;
    let tot = (total_sum / u64::from(ITERS)) as u32;
    let fps = 1_000_000u32.checked_div(tot).unwrap_or(0);
    info!(
        "[{}] Strip{}+DMA2  | render={}us swap={}us wait={}us | total={}us ({} FPS)",
        label, strip_h, r_avg, s_avg, w_avg, tot, fps
    );
}

fn build_text_stress() -> impl Widget<DashboardState, Msg> {
    Column::new()
        .padding(Edges::all(8))
        .gap(6.px())
        .children((
            Label::new("Easy UI Font Stress Test"),
            Label::new("Line 1: STM32F407ZGT6 @ 168MHz"),
            Label::new("Line 2: ST7789V3 240x240 FSMC"),
            Label::new("Line 3: Zero-copy no_std Rust UI"),
            Label::new("Line 4: Ping-Pong Dual-Strip DMA"),
            Label::new("Line 5: ABCDEFGHIJKLMNOPQRSTUVW"),
            Label::new("Line 6: 0123456789 !@#$%^&*()"),
            Label::new("Line 7: FPS Benchmark Complete"),
        ))
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut cfg = embassy_stm32::Config::default();
    cfg.rcc.hse = Some(Hse {
        freq: Hertz(8_000_000),
        mode: HseMode::Oscillator,
    });
    cfg.rcc.pll_src = PllSource::HSE;
    cfg.rcc.pll = Some(Pll {
        prediv: PllPreDiv::DIV8,
        mul: PllMul::MUL336,
        divp: Some(PllPDiv::DIV2),
        divq: None,
        divr: None,
    });
    cfg.rcc.sys = Sysclk::PLL1_P;
    cfg.rcc.ahb_pre = embassy_stm32::rcc::AHBPrescaler::DIV1;
    cfg.rcc.apb1_pre = embassy_stm32::rcc::APBPrescaler::DIV4;
    cfg.rcc.apb2_pre = embassy_stm32::rcc::APBPrescaler::DIV2;

    let p = embassy_stm32::init(cfg);
    let font_name = if cfg!(feature = "euf-font") {
        "EUF-14px-AA"
    } else {
        "BuiltinFont-8x8"
    };
    info!("==========================================================");
    info!("Easy UI Hardware Bench | Font={}", font_name);
    info!("==========================================================");

    let lcd_rst = Output::new(p.PD3, Level::High, Speed::Low);
    let lcd_bl = Output::new(p.PF9, Level::Low, Speed::Low);
    let mut lcd = St7789Fsmc::init(lcd_rst, lcd_bl).await;

    let fb: &'static mut [u16; FULL_PIXELS] = FRAMEBUFFER.init([0u16; FULL_PIXELS]);
    let mut app = App::with_fonts(build_root(WIFI_ICON), Theme::dark(), SparkFont::load());
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));
    let mut state = DashboardState::new();

    // 0. Pure fill_rect(240x240) micro-benchmark
    {
        let t0 = Instant::now();
        for _ in 0..ITERS {
            let mut r = Rgb565Framebuffer::new_be(fb, u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
            let Ok(()) = r.fill_rect(
                Rect::new(0, 0, u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT)),
                Color::rgb(16, 24, 40),
            );
        }
        let avg = (t0.elapsed().as_micros() / u64::from(ITERS)) as u32;
        info!("[Micro] fill_rect 240x240 | {}us", avg);
    }

    // 1. Home dashboard (Tab 0)
    state.active_tab = 0;
    bench_full_cpu("Home", &mut app, &mut state, &mut lcd, fb, false);
    bench_full_dma("Home", &mut app, &mut state, &mut lcd, fb, false, true);
    bench_full_dma("Home", &mut app, &mut state, &mut lcd, fb, false, false);
    bench_strip_dma("Home", 40, &mut app, &mut state, &mut lcd, fb, false);
    bench_strip_dma("Home", 80, &mut app, &mut state, &mut lcd, fb, false);

    // 2. FPS Light (Tab 3, 4 balls + 12 bars)
    state.active_tab = 3;
    state.bench_heavy = false;
    bench_full_cpu("FpsLight", &mut app, &mut state, &mut lcd, fb, true);
    bench_full_dma("FpsLight", &mut app, &mut state, &mut lcd, fb, true, true);
    bench_full_dma("FpsLight", &mut app, &mut state, &mut lcd, fb, true, false);
    bench_strip_dma("FpsLight", 40, &mut app, &mut state, &mut lcd, fb, true);
    bench_strip_dma("FpsLight", 80, &mut app, &mut state, &mut lcd, fb, true);

    // 3. FPS Heavy (Tab 3, 12 balls + 66 lines + 12 bars)
    state.active_tab = 3;
    state.bench_heavy = true;
    bench_full_cpu("FpsHeavy", &mut app, &mut state, &mut lcd, fb, true);
    bench_full_dma("FpsHeavy", &mut app, &mut state, &mut lcd, fb, true, true);
    bench_full_dma("FpsHeavy", &mut app, &mut state, &mut lcd, fb, true, false);
    bench_strip_dma("FpsHeavy", 40, &mut app, &mut state, &mut lcd, fb, true);
    bench_strip_dma("FpsHeavy", 80, &mut app, &mut state, &mut lcd, fb, true);

    // 4. Dense Text Page
    let mut text_app = App::with_fonts(build_text_stress(), Theme::dark(), SparkFont::load());
    bench_full_cpu("TextPage", &mut text_app, &mut state, &mut lcd, fb, false);
    bench_strip_dma("TextPage", 40, &mut text_app, &mut state, &mut lcd, fb, false);

    // 5. Partial Dirty-Band Update (only bottom 240x40 strip invalidated, e.g. progress/badge update)
    {
        state.active_tab = 0;
        let w = u32::from(LCD_WIDTH);
        let h = u32::from(LCD_HEIGHT);
        let strip_h = 40u32;
        let strip_px = (w as usize) * (strip_h as usize);
        let band_rect = Rect::new(0, 200, w, strip_h);
        let mut total_sum = 0u64;
        for _ in 0..ITERS {
            let t0 = Instant::now();
            app.invalidate_rect(band_rect);
            {
                let mut strip = Rgb565StripFramebuffer::new_be(&mut fb[..strip_px], w, h, 200, strip_h);
                let Ok(()) = app.render_band(&state, &mut strip, band_rect, true);
            }
            lcd.start_dma_band(band_rect, &fb[..strip_px]);
            lcd.wait_dma();
            total_sum += t0.elapsed().as_micros();
        }
        let avg = (total_sum / u64::from(ITERS)) as u32;
        let fps = 1_000_000u32.checked_div(avg).unwrap_or(0);
        info!("[Dirty1B]  Home 240x40   | total={}us ({} FPS)", avg, fps);
    }

    info!("=== BENCHMARK DONE ===");
    loop {
        cortex_m::asm::wfi();
    }
}
