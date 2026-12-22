//! Full-async Embassy STM32F407ZGT6 (RT-Thread Spark V1) Launcher UI
//!
//! Features:
//! - Dual-Strip Ping-Pong DMA2 Stream 0 over 8-bit 8080 FSMC (`240x30 x 2` strips)
//! - Persistent 24px top taskbar (clock, page badge, SD status, live RW007 Wi-Fi icon + RSSI bars)
//! - Home screen (large digital clock + date, Confirm to enter)
//! - Horizontal sliding Carousel Launcher (Wi-Fi / Settings / Album)
//! - Real onboard RW007 SPI2 Wi-Fi driver (Power ON/OFF, Scan, Join with password keyboard, Disconnect, live RSSI)
//! - Real Settings (TIM14_CH1 PF9 PWM brightness, Debug overlay enable/corner/FPS/CPU/MEM, Dark/Light theme)
//! - Real onboard 4-bit SDIO FAT32 Album (file list, BMP/JPG/PNG image viewer, TXT viewer, unsupported format toast)

#![no_std]
#![no_main]

extern crate alloc;

mod album_decoder;
mod drivers;
mod ui;

use alloc::boxed::Box;

use defmt::{info, warn};
use defmt_rtt as _;
use panic_probe as _;
use easy_ui_core::prelude::*;
use easy_ui_soft::Rgb565StripFramebuffer;
use embassy_executor::Spawner;
use embassy_futures::select::{Either, Either3, Either4, select, select3, select4};
use embassy_stm32::dma;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{Level, Output, OutputType, Pull, Speed};
use embassy_stm32::mode::Async;
use embassy_stm32::rcc::{
    Hse, HseMode, Pll, PllMul, PllPDiv, PllPreDiv, PllQDiv, PllSource, Sysclk,
};
use embassy_stm32::sdmmc::{self, Sdmmc};
use embassy_stm32::spi::{self, Spi};
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::low_level::CountingMode;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::{bind_interrupts, interrupt, pac};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Ticker, Timer};
use embedded_alloc::LlffHeap as Heap;
use heapless::{String, Vec};
use static_cell::StaticCell;

use crate::album_decoder::{DecodedImage, decode_album_image};
use crate::drivers::rw007::{ApInfo, MAX_SCAN_APS, Rw007, Rw007Event};
use crate::drivers::sd_card::{FileKind, MAX_SD_FILES, SdCardManager, SdFileEntry};
use crate::drivers::st7789_fsmc::{LCD_HEIGHT, LCD_WIDTH, St7789Fsmc};
use crate::drivers::sys_mon::{CpuMonitor, sample_mem_percent};
use crate::ui::{LauncherState, Msg, Page, WifiStatus, build_root};

/// 60 KiB heap placed in STM32F407's dedicated 64 KiB CCMRAM (`0x1000_0000`)
/// so JPEG/PNG decoding and SD file buffers consume ZERO main SRAM!
const CCM_HEAP_START: usize = 0x1000_0000;
const CCM_HEAP_SIZE: usize = 60 * 1024;

#[global_allocator]
static HEAP: Heap = Heap::empty();

bind_interrupts!(struct Irqs {
    EXTI0 => exti::InterruptHandler<interrupt::typelevel::EXTI0>;
    EXTI1 => exti::InterruptHandler<interrupt::typelevel::EXTI1>;
    EXTI4 => exti::InterruptHandler<interrupt::typelevel::EXTI4>;
    EXTI9_5 => exti::InterruptHandler<interrupt::typelevel::EXTI9_5>;
    EXTI15_10 => exti::InterruptHandler<interrupt::typelevel::EXTI15_10>;
    DMA1_STREAM3 => dma::InterruptHandler<embassy_stm32::peripherals::DMA1_CH3>;
    DMA1_STREAM4 => dma::InterruptHandler<embassy_stm32::peripherals::DMA1_CH4>;
    DMA2_STREAM3 => dma::InterruptHandler<embassy_stm32::peripherals::DMA2_CH3>;
    SDIO => sdmmc::InterruptHandler<embassy_stm32::peripherals::SDIO>;
});

/// Dual-Strip Ping-Pong DMA2 buffers (`240 x 30 x 2 = 28.8 KiB` in main SRAM).
const STRIP_HEIGHT: u32 = 30;
const STRIP_PIXELS: usize = (LCD_WIDTH as usize) * (STRIP_HEIGHT as usize);
static STRIP_BUF_A: StaticCell<[u16; STRIP_PIXELS]> = StaticCell::new();
static STRIP_BUF_B: StaticCell<[u16; STRIP_PIXELS]> = StaticCell::new();

enum WifiCmd {
    PowerOn,
    PowerOff,
    Scan,
    Join { ap: ApInfo, password: String<32> },
    Disconnect,
}

enum WifiUpdate {
    Status(WifiStatus),
    ScanResult(Vec<ApInfo, MAX_SCAN_APS>),
    Connected { ssid: String<32>, rssi: i16 },
    Rssi(i16),
    Disconnected,
    ToastError(&'static str),
}

enum SdCmd {
    Refresh,
    OpenImage { name: String<24>, kind: FileKind },
    OpenText { name: String<24> },
}

enum SdUpdate {
    FileList {
        mounted: bool,
        files: Vec<SdFileEntry, MAX_SD_FILES>,
    },
    ImageReady {
        name: String<24>,
        image: Box<DecodedImage>,
    },
    TextReady {
        name: String<24>,
        text: String<3072>,
    },
    Error(&'static str),
}

static INPUT_CH: Channel<CriticalSectionRawMutex, RawInput, 16> = Channel::new();
static WIFI_CMD_CH: Channel<CriticalSectionRawMutex, WifiCmd, 4> = Channel::new();
static WIFI_UPD_CH: Channel<CriticalSectionRawMutex, WifiUpdate, 8> = Channel::new();
static SD_CMD_CH: Channel<CriticalSectionRawMutex, SdCmd, 4> = Channel::new();
static SD_UPD_CH: Channel<CriticalSectionRawMutex, SdUpdate, 4> = Channel::new();

/// Renders only dirty horizontal bands via Ping-Pong Dual-Strip + STM32F407 hardware DMA2.
fn render_frame_ping_pong<Root, F>(
    app: &mut App<Root, F>,
    state: &LauncherState,
    lcd: &mut St7789Fsmc<'_>,
    buf_a: &mut [u16; STRIP_PIXELS],
    buf_b: &mut [u16; STRIP_PIXELS],
) where
    Root: Widget<LauncherState, Msg>,
    F: FontProvider,
{
    let w = u32::from(LCD_WIDTH);
    let h = u32::from(LCD_HEIGHT);
    let bbox = app.dirty_region().bounding_box(Size::new(w, h));
    if bbox.is_empty() {
        return;
    }
    let first_y = ((bbox.top().max(0) as u32) / STRIP_HEIGHT).saturating_mul(STRIP_HEIGHT);
    let end_y = (bbox.bottom().max(0) as u32).min(h);
    let mut y = first_y;
    let mut use_a = true;
    while y < end_y {
        let band_h = STRIP_HEIGHT.min(h.saturating_sub(y));
        let is_last = y.saturating_add(band_h) >= end_y;
        let active_buf: &mut [u16] = if use_a { &mut buf_a[..] } else { &mut buf_b[..] };
        let band_rect = Rect::new(0, y as i32, w, band_h);
        {
            let mut strip = Rgb565StripFramebuffer::new_be(active_buf, w, h, y, band_h);
            let Ok(()) = app.render_band(state, &mut strip, band_rect, is_last);
        }
        let px_len = (w as usize).saturating_mul(band_h as usize);
        if let Some(slice) = active_buf.get(..px_len) {
            lcd.start_dma_band(band_rect, slice);
        }
        use_a = !use_a;
        y = y.saturating_add(band_h);
    }
    lcd.wait_dma();
}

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
                    let _ = select(key_left.wait_for_high(), Timer::after_millis(220)).await;
                    Timer::after_millis(20).await;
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
                    let _ = select(key_right.wait_for_high(), Timer::after_millis(220)).await;
                    Timer::after_millis(20).await;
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
                    let _ = select(key_up.wait_for_high(), Timer::after_millis(300)).await;
                    Timer::after_millis(25).await;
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
                    let _ = select(key_down.wait_for_high(), Timer::after_millis(300)).await;
                    Timer::after_millis(25).await;
                }
            }
        }
    }
}

#[embassy_executor::task]
async fn heartbeat_task(mut led_blue: Output<'static>) {
    loop {
        led_blue.toggle();
        Timer::after_millis(500).await;
    }
}

/// Real async RW007 SPI Wi-Fi background worker: handles power, scan, join, disconnect,
/// unsolicited disconnects, and periodic live RSSI polling for the persistent taskbar.
#[embassy_executor::task]
async fn wifi_task(mut rw007: Rw007<'static>, mut led_red: Output<'static>) {
    let mut connected = false;
    let mut rssi_ticker = Ticker::every(Duration::from_secs(3));

    loop {
        match select3(WIFI_CMD_CH.receive(), rw007.wait_irq(), rssi_ticker.next()).await {
            Either3::First(cmd) => match cmd {
                WifiCmd::PowerOn => {
                    led_red.set_low();
                    let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Booting));
                    match rw007.power_on().await {
                        Ok(()) => {
                            connected = false;
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Idle));
                            // Give RW007 radio a moment to settle before auto-scanning
                            Timer::after_millis(150).await;
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Scanning));
                            if let Ok(aps) = rw007.scan().await {
                                let _ = WIFI_UPD_CH.try_send(WifiUpdate::ScanResult(aps));
                            }
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Idle));
                        }
                        Err(e) => {
                            warn!("RW007 power_on error: {:?}", e);
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Error));
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::ToastError("RW007 init failed"));
                        }
                    }
                    led_red.set_high();
                }
                WifiCmd::PowerOff => {
                    rw007.power_off();
                    connected = false;
                    let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Off));
                }
                WifiCmd::Scan => {
                    if !rw007.is_powered() {
                        let _ = WIFI_UPD_CH.try_send(WifiUpdate::ToastError("Turn WiFi ON first"));
                        continue;
                    }
                    led_red.set_low();
                    let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Scanning));
                    match rw007.scan().await {
                        Ok(aps) => {
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::ScanResult(aps));
                            let next = if connected {
                                WifiStatus::Connected
                            } else {
                                WifiStatus::Idle
                            };
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(next));
                        }
                        Err(_) => {
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::ToastError("Scan timeout"));
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(if connected {
                                WifiStatus::Connected
                            } else {
                                WifiStatus::Idle
                            }));
                        }
                    }
                    led_red.set_high();
                }
                WifiCmd::Join { ap, password } => {
                    if !rw007.is_powered() {
                        continue;
                    }
                    led_red.set_low();
                    let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Connecting));
                    match rw007.join(&ap, password.as_str()).await {
                        Ok(true) => {
                            connected = true;
                            let rssi = rw007.get_rssi().await.unwrap_or(ap.rssi);
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::Connected {
                                ssid: ap.ssid,
                                rssi,
                            });
                        }
                        Ok(false) | Err(_) => {
                            connected = false;
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::Status(WifiStatus::Idle));
                            let _ = WIFI_UPD_CH.try_send(WifiUpdate::ToastError("WiFi join failed"));
                        }
                    }
                    led_red.set_high();
                }
                WifiCmd::Disconnect => {
                    let _ = rw007.disconnect().await;
                    connected = false;
                    let _ = WIFI_UPD_CH.try_send(WifiUpdate::Disconnected);
                }
            },
            Either3::Second(()) => {
                if let Ok(Some(Rw007Event::Disconnected)) = rw007.poll_event().await {
                    connected = false;
                    let _ = WIFI_UPD_CH.try_send(WifiUpdate::Disconnected);
                }
            }
            Either3::Third(()) => {
                if connected && rw007.is_powered() {
                    if let Ok(rssi) = rw007.get_rssi().await {
                        let _ = WIFI_UPD_CH.try_send(WifiUpdate::Rssi(rssi));
                    }
                }
            }
        }
    }
}

/// Real async SDIO FAT32 background worker: mounts card, lists root files, and decodes BMP/JPG/PNG/TXT.
#[embassy_executor::task]
async fn sd_task(mut sd: SdCardManager<'static>) {
    // Initial mount attempt on boot
    let files = match sd.list_root_files().await {
        Ok(list) => list,
        Err(_) => Vec::new(),
    };
    let _ = SD_UPD_CH.try_send(SdUpdate::FileList {
        mounted: sd.is_mounted(),
        files,
    });

    loop {
        match SD_CMD_CH.receive().await {
            SdCmd::Refresh => {
                let files = sd.list_root_files().await.unwrap_or_default();
                let _ = SD_UPD_CH.try_send(SdUpdate::FileList {
                    mounted: sd.is_mounted(),
                    files,
                });
            }
            SdCmd::OpenImage { name, kind } => {
                // Limit raw file read to 42 KiB to safely leave headroom inside 60 KiB CCMRAM heap
                match sd.read_file_bytes(name.as_str(), 42 * 1024).await {
                    Ok(raw) => match decode_album_image(kind, &raw) {
                        Ok(img) => {
                            drop(raw);
                            let _ = SD_UPD_CH.try_send(SdUpdate::ImageReady {
                                name,
                                image: Box::new(img),
                            });
                        }
                        Err(msg) => {
                            let _ = SD_UPD_CH.try_send(SdUpdate::Error(msg));
                        }
                    },
                    Err(_) => {
                        let _ = SD_UPD_CH.try_send(SdUpdate::Error("File >42KB or read err"));
                    }
                }
            }
            SdCmd::OpenText { name } => match sd.read_file_bytes(name.as_str(), 3072).await {
                Ok(raw) => {
                    let mut text: String<3072> = String::new();
                    for &b in &raw {
                        if b == b'\r' {
                            continue;
                        }
                        if b == b'\n' || b == b'\t' || (0x20..=0x7E).contains(&b) {
                            let _ = text.push(if b == b'\t' { ' ' } else { b as char });
                        } else {
                            let _ = text.push('?');
                        }
                    }
                    let _ = SD_UPD_CH.try_send(SdUpdate::TextReady { name, text });
                }
                Err(_) => {
                    let _ = SD_UPD_CH.try_send(SdUpdate::Error("Text read error"));
                }
            },
        }
    }
}

fn handle_msg<Root, F: FontProvider>(
    app: &mut App<Root, F>,
    state: &mut LauncherState,
    lcd: &mut St7789Fsmc<'_>,
    msg: Msg,
) {
    match msg {
        Msg::OpenPage(target) => {
            state.page = target;
            if target == Page::Album && !state.sd_mounted {
                state.sd_busy = true;
                let _ = SD_CMD_CH.try_send(SdCmd::Refresh);
            }
            app.mark_dirty();
        }
        Msg::GoBack => {
            navigate_back(app, state);
        }
        Msg::ToggleTheme => {
            state.dark_mode = !state.dark_mode;
            if state.dark_mode {
                app.set_theme(Theme::dark());
            } else {
                app.set_theme(Theme::light());
            }
        }
        Msg::SetBrightness(pct) => {
            lcd.set_brightness(pct);
            app.mark_dirty();
        }
        Msg::UpdateDebugOverlay => {
            app.set_perf_overlay(state.perf_overlay_config());
            app.mark_dirty();
        }
        Msg::WifiToggle(on) => {
            state.wifi_enabled = on;
            if on {
                let _ = WIFI_CMD_CH.try_send(WifiCmd::PowerOn);
            } else {
                state.wifi_aps.clear();
                state.wifi_connected_ssid.clear();
                let _ = WIFI_CMD_CH.try_send(WifiCmd::PowerOff);
            }
            app.mark_dirty();
        }
        Msg::WifiScan => {
            let _ = WIFI_CMD_CH.try_send(WifiCmd::Scan);
        }
        Msg::WifiSelectAp(idx) => {
            if let Some(ap) = state.wifi_aps.get(idx).cloned() {
                state.wifi_selected_ap = idx;
                if ap.is_open() {
                    let _ = WIFI_CMD_CH.try_send(WifiCmd::Join {
                        ap,
                        password: String::new(),
                    });
                    state.toasts.info("Joining open AP...");
                } else {
                    state.wifi_password.clear();
                    state.page = Page::WifiPassword;
                }
                app.mark_dirty();
            }
        }
        Msg::WifiConnectWithPassword => {
            if let Some(ap) = state.wifi_aps.get(state.wifi_selected_ap).cloned() {
                let mut pw: String<32> = String::new();
                let _ = pw.push_str(state.wifi_password.as_str());
                let _ = WIFI_CMD_CH.try_send(WifiCmd::Join { ap, password: pw });
                state.page = Page::Wifi;
                state.toasts.info("Connecting...");
                app.mark_dirty();
            }
        }
        Msg::WifiDisconnect => {
            let _ = WIFI_CMD_CH.try_send(WifiCmd::Disconnect);
        }
        Msg::SdRefresh => {
            state.sd_busy = true;
            let _ = SD_CMD_CH.try_send(SdCmd::Refresh);
            app.mark_dirty();
        }
        Msg::OpenSdFile(idx) => {
            if let Some(entry) = state.sd_files.get(idx).cloned() {
                match entry.kind {
                    FileKind::Bmp | FileKind::Jpg | FileKind::Png => {
                        state.viewer_title = entry.name.clone();
                        state.viewer_image = None;
                        state.page = Page::ImageViewer;
                        let _ = SD_CMD_CH.try_send(SdCmd::OpenImage {
                            name: entry.name,
                            kind: entry.kind,
                        });
                        app.mark_dirty();
                    }
                    FileKind::Text => {
                        state.viewer_title = entry.name.clone();
                        state.viewer_text.clear();
                        state.viewer_text_scroll = 0;
                        state.page = Page::TextViewer;
                        let _ = SD_CMD_CH.try_send(SdCmd::OpenText { name: entry.name });
                        app.mark_dirty();
                    }
                    FileKind::Unsupported => {
                        state.toasts.error("Format not supported!");
                        app.mark_dirty();
                    }
                }
            }
        }
    }
}

fn navigate_back<Root, F: FontProvider>(app: &mut App<Root, F>, state: &mut LauncherState) {
    match state.page {
        Page::Home => {}
        Page::Launcher => {
            state.page = Page::Home;
            app.mark_dirty();
        }
        Page::Wifi | Page::Settings | Page::Album => {
            state.page = Page::Launcher;
            app.mark_dirty();
        }
        Page::WifiPassword => {
            state.page = Page::Wifi;
            app.mark_dirty();
        }
        Page::ImageViewer => {
            state.viewer_image = None; // Immediately free decoded RGB565 buffer
            state.page = Page::Album;
            app.mark_dirty();
        }
        Page::TextViewer => {
            state.viewer_text.clear();
            state.page = Page::Album;
            app.mark_dirty();
        }
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    // Configure 168 MHz SYSCLK + 48 MHz PLL48CLK (divq = 7) for SDIO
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
        divq: Some(PllQDiv::DIV7),
        divr: None,
    });
    cfg.rcc.sys = Sysclk::PLL1_P;
    cfg.rcc.ahb_pre = embassy_stm32::rcc::AHBPrescaler::DIV1;
    cfg.rcc.apb1_pre = embassy_stm32::rcc::APBPrescaler::DIV4;
    cfg.rcc.apb2_pre = embassy_stm32::rcc::APBPrescaler::DIV2;

    let p = embassy_stm32::init(cfg);

    // Enable 64 KiB CCMRAM and initialize the global allocator inside it
    pac::RCC.ahb1enr().modify(|w| w.set_ccmdataramen(true));
    // SAFETY: CCMRAM (`0x1000_0000..0x1001_0000`) is exclusively owned by `HEAP` and never used by DMA.
    unsafe {
        HEAP.init(CCM_HEAP_START, CCM_HEAP_SIZE);
    }

    info!("Easy UI STM32F407 Launcher (168 MHz, Ping-Pong DMA2, RW007, SDIO) booting...");

    // Heartbeat Blue LED (`PF11`) & Wi-Fi activity Red LED (`PF12`)
    let led_blue = Output::new(p.PF11, Level::High, Speed::Low);
    let led_red = Output::new(p.PF12, Level::High, Speed::Low);
    spawner.must_spawn(heartbeat_task(led_blue));

    // 4-key encoder-style EXTI input (`PC0`, `PC1`, `PC4`, `PC5`)
    let key_left = ExtiInput::new(p.PC0, p.EXTI0, Pull::Up, Irqs);
    let key_down = ExtiInput::new(p.PC1, p.EXTI1, Pull::Up, Irqs);
    let key_right = ExtiInput::new(p.PC4, p.EXTI4, Pull::Up, Irqs);
    let key_up = ExtiInput::new(p.PC5, p.EXTI5, Pull::Up, Irqs);
    spawner.must_spawn(input_task(key_left, key_right, key_up, key_down));

    // ST7789V3 FSMC + TIM14_CH1 (`PF9`) PWM Backlight
    let lcd_rst = Output::new(p.PD3, Level::High, Speed::Low);
    let bl_pin = PwmPin::new(p.PF9, OutputType::PushPull);
    let bl_pwm = SimplePwm::new(
        p.TIM14,
        Some(bl_pin),
        None,
        None,
        None,
        Hertz(20_000),
        CountingMode::EdgeAlignedUp,
    );
    let mut lcd = St7789Fsmc::init(lcd_rst, bl_pwm).await;
    info!("ST7789V3 FSMC + PWM initialized (ID = 0x{:04x})", lcd.read_id());

    // Onboard RW007 SPI2 Wi-Fi (`PB13` SCK, `PC2` MISO, `PC3` MOSI, `PF10` CS, `PG11` INT, `PG15` RST)
    let mut spi_cfg = spi::Config::default();
    spi_cfg.frequency = Hertz(10_000_000);
    spi_cfg.mode = spi::MODE_0;
    let rw_spi = Spi::new(
        p.SPI2,
        p.PB13,
        p.PC3,
        p.PC2,
        p.DMA1_CH4,
        p.DMA1_CH3,
        Irqs,
        spi_cfg,
    );
    let rw_cs = Output::new(p.PF10, Level::High, Speed::VeryHigh);
    let rw_rst = Output::new(p.PG15, Level::Low, Speed::Low);
    let rw_int = ExtiInput::new(p.PG11, p.EXTI11, Pull::Up, Irqs);
    let rw007 = Rw007::new(rw_spi, rw_cs, rw_rst, rw_int);
    spawner.must_spawn(wifi_task(rw007, led_red));

    // Onboard 4-bit SDIO MicroSD card (`PC8..PC12`, `PD2`, `DMA2_CH3` — no conflict with DMA2_CH0 LCD!)
    let sdmmc = Sdmmc::new_4bit(
        p.SDIO,
        p.DMA2_CH3,
        Irqs,
        p.PC12,
        p.PD2,
        p.PC8,
        p.PC9,
        p.PC10,
        p.PC11,
        sdmmc::Config::default(),
    );
    let sd_mgr = SdCardManager::new(sdmmc);
    spawner.must_spawn(sd_task(sd_mgr));

    // Initialize Dual-Strip Ping-Pong buffers & Easy UI App
    let strip_a = STRIP_BUF_A.init([0u16; STRIP_PIXELS]);
    let strip_b = STRIP_BUF_B.init([0u16; STRIP_PIXELS]);

    let mut state = LauncherState::new();
    let mut app = App::with_fonts(build_root(), Theme::dark(), BuiltinFont);
    app.set_perf_overlay(state.perf_overlay_config());
    let mapper = DefaultInputMapper;

    // Initial full paint via Ping-Pong DMA2
    render_frame_ping_pong(&mut app, &state, &mut lcd, strip_a, strip_b);

    let mut ui_ticker = Ticker::every(Duration::from_millis(16));
    let mut last_tick = Instant::now();
    let mut sec_accum_ms: u32 = 0;
    let mut cpu_mon = CpuMonitor::new();

    loop {
        // Wait asynchronously in WFI for input, Wi-Fi/SD updates, or 60Hz frame tick
        let event = select(
            select(INPUT_CH.receive(), ui_ticker.next()),
            select(WIFI_UPD_CH.receive(), SD_UPD_CH.receive()),
        )
        .await;

        let work_start = Instant::now();

        match event {
            Either::First(Either::First(raw)) => {
                let is_back = matches!(
                    raw,
                    RawInput::Key {
                        code: DefaultKey::Back,
                        state: KeyState::Down
                    }
                );
                let prev_page = state.page;
                let was_dirty = app.is_dirty();
                if let Some(msg) = app.handle_raw_input(&mut state, raw, &mapper) {
                    handle_msg(&mut app, &mut state, &mut lcd, msg);
                } else if is_back && state.page == prev_page && (!app.is_dirty() || was_dirty) {
                    navigate_back(&mut app, &mut state);
                }
            }
            Either::First(Either::Second(())) => {
                let now = Instant::now();
                let dt_ms = now.duration_since(last_tick).as_millis().min(100) as u32;
                last_tick = now;

                if let Some(msg) = app.tick_gestures(&mut state, dt_ms) {
                    handle_msg(&mut app, &mut state, &mut lcd, msg);
                }
                let _ = app.tick(dt_ms);
                if state.toasts.tick(dt_ms) {
                    app.mark_dirty();
                }

                // 1-second clock tick
                sec_accum_ms = sec_accum_ms.saturating_add(dt_ms);
                if sec_accum_ms >= 1000 {
                    sec_accum_ms -= 1000;
                    state.tick_one_second();
                    app.mark_dirty();
                }

                // 500ms CPU & RAM performance sampling
                if let Some(cpu_pct) = cpu_mon.sample() {
                    let mem_pct = sample_mem_percent(HEAP.used(), CCM_HEAP_SIZE);
                    app.set_system_metrics(cpu_pct, mem_pct);
                }
            }
            Either::Second(Either::First(wifi_upd)) => match wifi_upd {
                WifiUpdate::Status(st) => {
                    state.wifi_status = st;
                    app.mark_dirty();
                }
                WifiUpdate::ScanResult(aps) => {
                    state.wifi_aps = aps;
                    state.wifi_selected_ap = 0;
                    state.toasts.success("WiFi scan done");
                    app.mark_dirty();
                }
                WifiUpdate::Connected { ssid, rssi } => {
                    state.wifi_status = WifiStatus::Connected;
                    state.wifi_connected_ssid = ssid;
                    state.wifi_rssi = rssi;
                    state.toasts.success("WiFi connected!");
                    app.mark_dirty();
                }
                WifiUpdate::Rssi(rssi) => {
                    if state.wifi_rssi != rssi {
                        state.wifi_rssi = rssi;
                        app.mark_dirty();
                    }
                }
                WifiUpdate::Disconnected => {
                    state.wifi_status = if state.wifi_enabled {
                        WifiStatus::Idle
                    } else {
                        WifiStatus::Off
                    };
                    state.wifi_connected_ssid.clear();
                    state.wifi_rssi = -100;
                    state.toasts.info("WiFi disconnected");
                    app.mark_dirty();
                }
                WifiUpdate::ToastError(msg) => {
                    state.toasts.error(msg);
                    app.mark_dirty();
                }
            },
            Either::Second(Either::Second(sd_upd)) => match sd_upd {
                SdUpdate::FileList { mounted, files } => {
                    state.sd_mounted = mounted;
                    state.sd_busy = false;
                    state.sd_files = files;
                    state.sd_selected_file = 0;
                    app.mark_dirty();
                }
                SdUpdate::ImageReady { name, image } => {
                    state.viewer_title = name;
                    state.viewer_image = Some(image);
                    app.mark_dirty();
                }
                SdUpdate::TextReady { name, text } => {
                    state.viewer_title = name;
                    state.viewer_text = text;
                    state.viewer_text_scroll = 0;
                    app.mark_dirty();
                }
                SdUpdate::Error(err) => {
                    state.sd_busy = false;
                    state.toasts.error(err);
                    if matches!(state.page, Page::ImageViewer | Page::TextViewer) {
                        state.page = Page::Album;
                    }
                    app.mark_dirty();
                }
            },
        }

        if app.is_dirty() {
            render_frame_ping_pong(&mut app, &state, &mut lcd, strip_a, strip_b);
        }

        cpu_mon.record_busy_us(work_start.elapsed().as_micros());
    }
}
