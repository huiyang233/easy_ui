//! Easy UI on ESP32-C6 (bare-metal firmware for the Wokwi hardware simulator).
//!
//! Verified features:
//! - 100% `#![no_std]`, no `alloc`, 0 `unsafe`, 0 `panic`
//! - 240x320 RGB565 ILI9341 color TFT (with dirty-region partial SPI refresh)
//! - Zero-copy `.euf` 4-bit anti-aliased CJK font (resident in Flash via `include_bytes!`)
//! - KY-040 rotary encoder (navigation mode <-> edit mode) + physical Back button (`NavStack::pop` restores previous focus)
//! - Multi-page `Router` + system `PerfOverlay` (real-time FPS overlay)

#![no_std]
#![no_main]
#![forbid(unsafe_code)]

mod ili9341;

use core::panic::PanicInfo;

use easy_ui_core::prelude::*;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::main;
use esp_hal::spi::Mode;
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::{Instant, Rate};

use crate::ili9341::{FB_BYTES, FullRgb565Renderer, Ili9341, delay_ms};

esp_bootloader_esp_idf::esp_app_desc!();

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Offline-baked zero-copy 4-bit anti-aliased CJK font (stored directly in ESP32-C6 Flash, 0 RAM).
const FONT_EUF_BYTES: &[u8] = include_bytes!("../assets/ui_16.euf");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Home,
    Settings,
}

#[derive(Clone, Copy)]
enum Msg {
    ToggleTheme,
}

struct DeviceState {
    nav: NavStack<Route, 4>,
    dark_mode: bool,
    wifi_on: bool,
    brightness: i32,
    auto_sleep: bool,
}

enum C6Font<'a> {
    Euf(EufFont<'a>),
    Fallback(BuiltinFont),
}

impl FontProvider for C6Font<'_> {
    fn line_height(&self, font: FontId) -> u16 {
        match self {
            Self::Euf(f) => f.line_height(),
            Self::Fallback(b) => b.line_height(font),
        }
    }

    fn advance_x(&self, font: FontId, ch: char) -> Option<u16> {
        match self {
            Self::Euf(f) => f.advance_x(font, ch),
            Self::Fallback(b) => b.advance_x(font, ch),
        }
    }

    fn with_glyph(
        &self,
        font: FontId,
        ch: char,
        f: &mut dyn FnMut(GrayscaleGlyph<'_>),
    ) -> bool {
        match self {
            Self::Euf(e) => e.with_glyph(font, ch, f),
            Self::Fallback(b) => b.with_glyph(font, ch, f),
        }
    }
}

const CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(8)
    .padding(Edges::all(10));

fn build_ui() -> impl Widget<DeviceState, Msg> {
    let home = Column::new()
        .padding(Edges::all(10))
        .gap(Px(10))
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("Easy UI C6").text_token(ColorToken::Primary),
            Label::new("旋钮选择 / 短按确认").text_token(ColorToken::TextMuted),
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(10))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Button::new("设备设置 →")
                        .focus_bg(ColorValue::overlay(Color::WHITE, 55))
                        .on_click_state(|s: &mut DeviceState| {
                            let _ = s.nav.push(Route::Settings);
                        }),
                    Button::new("切换亮暗主题")
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .focus_bg(ColorValue::overlay(Color::rgb(37, 99, 235), 45))
                        .on_click(Msg::ToggleTheme),
                )),
        ));

    let settings = Column::new()
        .padding(Edges::all(10))
        .gap(Px(10))
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("设备设置页").text_token(ColorToken::Primary),
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(10))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Switch::new(|s: &DeviceState| s.wifi_on)
                        .label("启用 Wi-Fi")
                        .on_toggle_state(|s, v| s.wifi_on = v),
                    Slider::new(|s: &DeviceState| s.brightness, 0, 100)
                        .step(10)
                        .on_change_state(|s, v| s.brightness = v),
                    Checkbox::new("自动休眠", |s: &DeviceState| s.auto_sleep)
                        .on_toggle_state(|s, v| s.auto_sleep = v),
                    Button::new("← 返回主页")
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .on_click_state(|s: &mut DeviceState| {
                            let _ = s.nav.pop();
                        }),
                )),
        ));

    Router::with_depth(|s: &DeviceState| s.nav.snapshot())
        .page(Route::Home, home)
        .page(Route::Settings, settings)
}

#[main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());

    // 1. Initialize ILI9341 on SPI2 (40 MHz)
    let spi_cfg = SpiConfig::default()
        .with_frequency(Rate::from_mhz(40))
        .with_mode(Mode::_0);

    let Ok(spi) = Spi::new(peripherals.SPI2, spi_cfg) else {
        loop {
            core::hint::spin_loop();
        }
    };
    let spi = spi.with_sck(peripherals.GPIO6).with_mosi(peripherals.GPIO7);

    let cs = Output::new(peripherals.GPIO10, Level::High, OutputConfig::default());
    let dc = Output::new(peripherals.GPIO4, Level::Low, OutputConfig::default());
    let rst = Output::new(peripherals.GPIO5, Level::High, OutputConfig::default());
    let mut lcd = Ili9341::new(spi, cs, dc, rst);

    // 2. Initialize KY-040 encoder (CLK=GPIO18, DT=GPIO19, SW=GPIO20) and Back button (GPIO21)
    let pull_up = InputConfig::default().with_pull(Pull::Up);
    let enc_clk = Input::new(peripherals.GPIO18, pull_up);
    let enc_dt = Input::new(peripherals.GPIO19, pull_up);
    let enc_sw = Input::new(peripherals.GPIO20, pull_up);
    let btn_back = Input::new(peripherals.GPIO21, pull_up);

    let mut last_clk = enc_clk.is_high();
    let mut last_sw = enc_sw.is_high();
    let mut last_back = btn_back.is_high();

    // 3. Initialize Easy UI App (load zero-copy `.euf` CJK font from Flash)
    let font = match EufFont::parse(FONT_EUF_BYTES) {
        Some(euf) => C6Font::Euf(euf),
        None => C6Font::Fallback(BuiltinFont),
    };
    let mut app = App::with_fonts(build_ui(), Theme::dark(), font);
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::TopRight));

    let mut state = DeviceState {
        nav: NavStack::new(Route::Home),
        dark_mode: true,
        wifi_on: true,
        brightness: 70,
        auto_sleep: false,
    };
    let mapper = DefaultInputMapper;

    // Full-screen RGB565 buffer (153.6 KB; ESP32-C6 has 512 KB RAM, requiring only 1 `app.render` pass per frame)
    let mut framebuffer = [0u8; FB_BYTES];
    let mut last_tick = Instant::now();

    loop {
        // Poll KY-040 rotation pulses (falling-edge detection)
        let clk = enc_clk.is_high();
        if last_clk && !clk {
            let delta = if enc_dt.is_high() { 1 } else { -1 };
            let _ = app.handle_raw_input(
                &mut state,
                RawInput::Encoder {
                    delta,
                    pressed: false,
                },
                &mapper,
            );
        }
        last_clk = clk;

        // Poll encoder confirm switch (falling-edge detection)
        let sw = enc_sw.is_high();
        if last_sw && !sw
            && let Some(Msg::ToggleTheme) = app.handle_raw_input(
                &mut state,
                RawInput::Encoder {
                    delta: 0,
                    pressed: true,
                },
                &mapper,
            )
        {
            state.dark_mode = !state.dark_mode;
            if state.dark_mode {
                app.set_theme(Theme::dark());
            } else {
                app.set_theme(Theme::light());
            }
        }
        last_sw = sw;

        // Poll physical Back button (pop to previous page and restore focus)
        let back = btn_back.is_high();
        if last_back && !back {
            if state.nav.can_pop() {
                let _ = state.nav.pop();
                app.mark_dirty();
            } else {
                let _ = app.handle_raw_input(
                    &mut state,
                    RawInput::Key {
                        code: DefaultKey::Back,
                        state: KeyState::Down,
                    },
                    &mapper,
                );
            }
        }
        last_back = back;

        // Advance real delta-time animations and FPS timer
        let now = Instant::now();
        let dt_ms = now.duration_since_epoch().as_millis().saturating_sub(last_tick.duration_since_epoch().as_millis()).min(100) as u32;
        if dt_ms > 0 {
            last_tick = now;
            let _ = app.tick(dt_ms);
        }

        // Render dirty rectangles and flush over SPI only when the UI is dirty
        if app.is_dirty() {
            let mut fb = FullRgb565Renderer::new(&mut framebuffer);
            let Ok(flushed) = app.render_dirty(&state, &mut fb);
            let bbox = flushed.bounding_box(Size::new(240, 320));
            lcd.flush_rect(bbox, &framebuffer);
        }

        delay_ms(8);
    }
}
