//! Full-async Embassy STM32F407ZGT6 (RT-Thread Spark V1) runner for the shared `ui.rs`.
//!
//! Edit `src/ui.rs` once -> preview instantly on desktop via `cargo run -p easy_ui_spark_sim`,
//! then flash to real STM32F407 hardware via `cd examples/stm32f407_spark && cargo run --release`.

#![no_std]
#![no_main]

mod st7789_fsmc;
mod ui;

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
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Ticker, Timer};
use static_cell::StaticCell;

use st7789_fsmc::{LCD_HEIGHT, LCD_WIDTH, St7789Fsmc};
use ui::{DashboardState, Msg, SparkFont, build_root};

bind_interrupts!(struct Irqs {
    EXTI0 => exti::InterruptHandler<interrupt::typelevel::EXTI0>;
    EXTI1 => exti::InterruptHandler<interrupt::typelevel::EXTI1>;
    EXTI4 => exti::InterruptHandler<interrupt::typelevel::EXTI4>;
    EXTI9_5 => exti::InterruptHandler<interrupt::typelevel::EXTI9_5>;
});

const WIFI_ICON: ImageData<'static> = image!(
    "assets/wifi.svg",
    format = alpha8,
    size = (16, 16)
);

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

#[embassy_executor::task]
async fn telemetry_task(mut led_red: Output<'static>) {
    let mut seq: u32 = 0;
    loop {
        let manual = matches!(
            select(SYNC_SIGNAL.wait(), Timer::after_secs(2)).await,
            Either::First(())
        );

        led_red.set_low();
        Timer::after_millis(if manual { 180 } else { 40 }).await;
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

#[embassy_executor::task]
async fn heartbeat_task(mut led_blue: Output<'static>) {
    loop {
        led_blue.toggle();
        Timer::after_millis(500).await;
    }
}

fn handle_msg<Root, F: FontProvider>(app: &mut App<Root, F>, state: &mut DashboardState, msg: Msg) {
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

#[embassy_executor::main]
async fn main(spawner: Spawner) {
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
    info!("Easy UI STM32F407 Spark V1 (168 MHz, full async Embassy) booting...");

    let led_blue = Output::new(p.PF11, Level::High, Speed::Low);
    let led_red = Output::new(p.PF12, Level::High, Speed::Low);
    spawner.must_spawn(heartbeat_task(led_blue));
    spawner.must_spawn(telemetry_task(led_red));

    let key_left = ExtiInput::new(p.PC0, p.EXTI0, Pull::Up, Irqs);
    let key_down = ExtiInput::new(p.PC1, p.EXTI1, Pull::Up, Irqs);
    let key_right = ExtiInput::new(p.PC4, p.EXTI4, Pull::Up, Irqs);
    let key_up = ExtiInput::new(p.PC5, p.EXTI5, Pull::Up, Irqs);
    spawner.must_spawn(input_task(key_left, key_right, key_up, key_down));

    let lcd_rst = Output::new(p.PD3, Level::High, Speed::Low);
    let lcd_bl = Output::new(p.PF9, Level::Low, Speed::Low);
    let mut lcd = St7789Fsmc::init(lcd_rst, lcd_bl).await;
    info!("ST7789V3 FSMC initialized (ID = 0x{:04x})", lcd.read_id());

    let fb: &'static mut [u16; (LCD_WIDTH as usize) * (LCD_HEIGHT as usize)] =
        FRAMEBUFFER.init([0u16; (LCD_WIDTH as usize) * (LCD_HEIGHT as usize)]);

    let mut app = App::with_fonts(build_root(WIFI_ICON), Theme::dark(), SparkFont::load());
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));

    let mut state = DashboardState::new();
    let mapper = DefaultInputMapper;

    {
        let mut renderer = Rgb565Framebuffer::new(fb, u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
        let Ok(()) = app.render(&state, &mut renderer);
    }
    lcd.flush_full(fb);

    let mut ticker = Ticker::every(Duration::from_millis(16));
    let mut last_tick = Instant::now();

    loop {
        if state.active_tab == 3 {
            while let Ok(raw) = INPUT_CH.try_receive() {
                if let Some(msg) = app.handle_raw_input(&mut state, raw, &mapper) {
                    handle_msg(&mut app, &mut state, msg);
                }
            }
            while let Ok(sample) = TELEMETRY_CH.try_receive() {
                if state.wifi_enabled || sample.manual {
                    state.cpu_pct = sample.cpu_pct;
                    state.temp_pct = sample.temp_pct;
                    state.battery_pct = sample.battery_pct;
                    state.push_cpu_sample(sample.cpu_pct);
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
                    handle_msg(&mut app, &mut state, msg);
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
                    handle_msg(&mut app, &mut state, msg);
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
