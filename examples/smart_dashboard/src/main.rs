//! Polished English Smart IoT Dashboard showcase for Easy UI.
//!
//! Run interactively on desktop:
//!   `cargo run -p easy_ui_smart_dashboard`
//!
//! Export crisp 1:1 PNG screenshots headlessly (no window required):
//!   `cargo run -p easy_ui_smart_dashboard -- --screenshots docs/assets`

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use easy_ui_core::prelude::*;
use easy_ui_image::image;
use easy_ui_soft::Rgb32Framebuffer;
use easy_ui_ttf::TtfFont;
use image::{ImageBuffer, Rgba};
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const WIDTH: u32 = 420;
const HEIGHT: u32 = 490;

const WIFI_ICON: ImageData<'static> = image!(
    "assets/wifi.svg",
    format = alpha8,
    size = (20, 20)
);

const PROFILES: &[&str] = &["IPS 60Hz (Standard)", "OLED High Contrast", "Low Power 30Hz"];
const NODES: &[&str] = &[
    "ESP32-C6 Gateway   (-42 dBm)",
    "STM32H7 Motor Ctrl (-51 dBm)",
    "nRF52840 Sensor    (-63 dBm)",
    "RP2040 Relay Hub   (-69 dBm)",
];

#[derive(Clone, Copy, Debug)]
enum Msg {
    ToggleTheme,
}

struct DashboardState {
    dark_mode: bool,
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
    toasts: ToastManager<4>,
}

impl DashboardState {
    fn new() -> Self {
        Self {
            dark_mode: true,
            active_tab: 0,
            wifi_enabled: true,
            backlight: 72,
            cpu_pct: 38,
            temp_pct: 64,
            battery_pct: 86,
            auto_reconnect: true,
            low_power: false,
            power_mode: 1,
            display_profile: 0,
            selected_node: 0,
            active_preset: 1,
            toasts: ToastManager::new(ToastPolicy::Replace),
        }
    }

    fn nodes(&self) -> &[&'static str] {
        NODES
    }
}

enum SimFont {
    Ttf(Box<TtfFont>),
    Fallback(BuiltinFont),
}

impl FontProvider for SimFont {
    fn line_height(&self, font: FontId) -> u16 {
        match self {
            Self::Ttf(f) => f.line_height(font),
            Self::Fallback(f) => f.line_height(font),
        }
    }

    fn advance_x(&self, font: FontId, ch: char) -> Option<u16> {
        match self {
            Self::Ttf(f) => f.advance_x(font, ch),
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
            Self::Ttf(ttf) => ttf.with_glyph(font, ch, f),
            Self::Fallback(b) => b.with_glyph(font, ch, f),
        }
    }
}

fn load_font() -> SimFont {
    let candidates = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = fs::read(path)
            && let Ok(ttf) = TtfFont::from_bytes(&bytes, 14.0, 19.0)
        {
            return SimFont::Ttf(Box::new(ttf));
        }
    }
    SimFont::Fallback(BuiltinFont)
}

const CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(10)
    .padding(Edges::all(12));

fn build_header() -> impl Widget<DashboardState, Msg> {
    Row::new()
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            Row::new().gap(8.px()).cross_align(CrossAlign::Center).children((
                Image::new(WIFI_ICON).tint(ColorToken::Primary),
                Label::new("Easy UI")
                    .font(FontId::MEDIUM)
                    .text_token(ColorToken::Text),
                Container::new(Label::new("v0.1").text_token(ColorToken::Primary))
                    .bg(ColorToken::Surface)
                    .border(1, ColorToken::Border)
                    .radius(10)
                    .padding(Edges::xy(8, 2)),
            )),
            Button::new("Theme")
                .bg(ColorToken::Surface)
                .text_token(ColorToken::Text)
                .border(1, ColorToken::Border)
                .radius(8)
                .padding(Edges::xy(10, 5))
                .on_click(Msg::ToggleTheme),
        ))
}

fn build_overview_tab() -> impl Widget<DashboardState, Msg> {
    Column::new()
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Column::new()
                .style(CARD_STYLE)
                .gap(10.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("SYSTEM TELEMETRY").text_token(ColorToken::TextMuted),
                    Row::new()
                        .main_align(MainAlign::SpaceBetween)
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &DashboardState| s.cpu_pct, 100)
                                .size(92.px(), 92.px())
                                .thickness(8)
                                .ring_color(Color::rgb(59, 130, 246))
                                .label("CPU"),
                            RingGauge::new(|s: &DashboardState| s.temp_pct, 100)
                                .size(92.px(), 92.px())
                                .thickness(8)
                                .ring_color(Color::rgb(245, 158, 11))
                                .label("Temp"),
                            RingGauge::new(|s: &DashboardState| s.battery_pct, 100)
                                .size(92.px(), 92.px())
                                .thickness(8)
                                .ring_color(Color::rgb(34, 197, 94))
                                .label("Battery"),
                        )),
                )),
            Column::new()
                .style(CARD_STYLE)
                .gap(10.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("QUICK CONTROLS").text_token(ColorToken::TextMuted),
                    Switch::new(|s: &DashboardState| s.wifi_enabled)
                        .label("Wi-Fi Telemetry Stream")
                        .on_toggle_state(|s, v| {
                            s.wifi_enabled = v;
                            s.toasts.info(if v {
                                "Telemetry stream enabled"
                            } else {
                                "Telemetry stream paused"
                            });
                        }),
                    Slider::new(|s: &DashboardState| s.backlight, 0, 100)
                        .step(4)
                        .on_change_state(|s, v| s.backlight = v),
                    ProgressBar::new(|s: &DashboardState| s.backlight.max(0) as u32, 100)
                        .show_percent(true),
                )),
            Row::new()
                .gap(10.px())
                .main_align(MainAlign::SpaceBetween)
                .children((
                    Button::new("Sync Telemetry")
                        .radius(8)
                        .padding(Edges::xy(18, 9))
                        .on_click_state(|s: &mut DashboardState| {
                            s.cpu_pct = (s.cpu_pct + 11) % 95;
                            s.toasts.success("Telemetry synced · 48ms");
                        }),
                    Button::new("Run Diagnostics")
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .radius(8)
                        .padding(Edges::xy(18, 9))
                        .on_click_state(|s: &mut DashboardState| {
                            s.toasts.info("All subsystems nominal");
                        }),
                )),
        ))
}

fn build_devices_tab() -> impl Widget<DashboardState, Msg> {
    Column::new()
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Column::new()
                .style(CARD_STYLE)
                .gap(8.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("POWER & DISPLAY").text_token(ColorToken::TextMuted),
                    Row::new().gap(16.px()).children((
                        Checkbox::new("Auto Reconnect", |s: &DashboardState| s.auto_reconnect)
                            .on_toggle_state(|s, v| s.auto_reconnect = v),
                        Checkbox::new("Low Power", |s: &DashboardState| s.low_power)
                            .on_toggle_state(|s, v| s.low_power = v),
                    )),
                    Row::new().gap(16.px()).children((
                        Radio::new("Perf", 0usize, |s: &DashboardState| s.power_mode)
                            .on_select_state(|s, v| s.power_mode = v),
                        Radio::new("Balanced", 1usize, |s: &DashboardState| s.power_mode)
                            .on_select_state(|s, v| s.power_mode = v),
                        Radio::new("Eco", 2usize, |s: &DashboardState| s.power_mode)
                            .on_select_state(|s, v| s.power_mode = v),
                    )),
                    Select::new(PROFILES, |s: &DashboardState| s.display_profile)
                        .on_change_state(|s, idx| s.display_profile = idx),
                )),
            Column::new()
                .style(CARD_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("CONNECTED NODES").text_token(ColorToken::TextMuted),
                    ListView::new(DashboardState::nodes, |item: &&'static str| *item)
                        .height(142.px())
                        .item_height(32.px())
                        .on_select_state(|s, idx| {
                            s.selected_node = idx;
                            if let Some(&name) = NODES.get(idx) {
                                s.toasts.info(name);
                            }
                        }),
                )),
        ))
}

fn build_modes_tab() -> impl Widget<DashboardState, Msg> {
    Column::new()
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("OPERATING MODES (DRAG OR SCROLL)").text_token(ColorToken::TextMuted),
            Carousel::<DashboardState, Msg, _>::new()
                .height(216.px())
                .card_size(156.px(), 188.px())
                .on_change_state(|s, idx| s.active_preset = idx)
                .children((
                    Column::new()
                        .style(CARD_STYLE)
                        .padding(Edges::all(8))
                        .gap(5.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            Label::new("Eco Saver").text_token(ColorToken::Text),
                            RingGauge::new(|_: &DashboardState| 28u32, 100)
                                .size(70.px(), 70.px())
                                .thickness(6)
                                .ring_color(Color::rgb(56, 189, 248))
                                .label("Power"),
                            Label::new("Max runtime").text_token(ColorToken::TextMuted),
                        )),
                    Column::new()
                        .style(CARD_STYLE)
                        .gap(8.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            Label::new("Smart Auto").text_token(ColorToken::Primary),
                            RingGauge::new(|_: &DashboardState| 78u32, 100)
                                .size(82.px(), 82.px())
                                .thickness(7)
                                .ring_color(Color::rgb(34, 197, 94))
                                .label("Optimum"),
                            Button::new("Active")
                                .padding(Edges::xy(14, 4))
                                .on_click_state(|s: &mut DashboardState| {
                                    s.toasts.success("Smart Auto profile active");
                                }),
                        )),
                    Column::new()
                        .style(CARD_STYLE)
                        .padding(Edges::all(8))
                        .gap(5.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            Label::new("Turbo Boost").text_token(ColorToken::Text),
                            RingGauge::new(|_: &DashboardState| 96u32, 100)
                                .size(70.px(), 70.px())
                                .thickness(6)
                                .ring_color(Color::rgb(249, 115, 22))
                                .label("Peak"),
                            Label::new("Full clock").text_token(ColorToken::TextMuted),
                        )),
                )),
            Column::new()
                .style(CARD_STYLE)
                .gap(4.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("Pure Rust #![no_std] · 0 unsafe · 0 heap fragmentation")
                        .text_token(ColorToken::Primary),
                    Label::new("256-level integer SDF anti-aliasing, dirty-rect partial flush, and unified touch/encoder/keyboard input.")
                        .text_token(ColorToken::TextMuted)
                        .wrap()
                        .line_spacing(3),
                )),
        ))
}

fn build_root() -> impl Widget<DashboardState, Msg> {
    let tabs = TabView::new(|s: &DashboardState| s.active_tab)
        .gap(10)
        .on_change_state(|s, idx| s.active_tab = idx)
        .tab("Overview", build_overview_tab())
        .tab("Devices", build_devices_tab())
        .tab("Modes", build_modes_tab());

    let page = Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((build_header(), tabs));

    ToastOverlay::new(page, |s: &DashboardState| &s.toasts)
}

fn save_framebuffer_png(buf: &[u32], width: u32, height: u32, path: &Path) -> Result<(), String> {
    let mut img = ImageBuffer::<Rgba<u8>, Vec<u8>>::new(width, height);
    for (idx, &px) in buf.iter().enumerate() {
        let x = (idx as u32) % width;
        let y = (idx as u32) / width;
        let r = ((px >> 16) & 0xFF) as u8;
        let g = ((px >> 8) & 0xFF) as u8;
        let b = (px & 0xFF) as u8;
        img.put_pixel(x, y, Rgba([r, g, b, 255]));
    }
    img.save(path).map_err(|e| e.to_string())
}

fn export_screenshots(out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let mut app = App::with_fonts(build_root(), Theme::dark(), load_font());
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));

    let mut state = DashboardState::new();
    let mut buf = vec![0u32; (WIDTH * HEIGHT) as usize];
    let mapper = DefaultInputMapper;

    // 1. Dark Overview Dashboard (advance animations to settle RingGauge & ProgressBar)
    for _ in 0..45 {
        let _ = app.tick(16);
        let mut fb = Rgb32Framebuffer::new(&mut buf, WIDTH, HEIGHT);
        let Ok(()) = app.render(&state, &mut fb);
    }
    save_framebuffer_png(&buf, WIDTH, HEIGHT, &out_dir.join("dashboard_dark.png"))?;

    // 2. Light Devices & Controls View
    state.dark_mode = false;
    state.active_tab = 1;
    state.toasts.clear();
    app.set_theme(Theme::light());
    app.mark_dirty();
    for _ in 0..10 {
        let _ = app.tick(16);
        let mut fb = Rgb32Framebuffer::new(&mut buf, WIDTH, HEIGHT);
        let Ok(()) = app.render(&state, &mut fb);
    }
    save_framebuffer_png(&buf, WIDTH, HEIGHT, &out_dir.join("dashboard_light.png"))?;

    // 3. Dark Carousel Modes View (scroll carousel to center card #1 "Smart Auto")
    state.dark_mode = true;
    state.active_tab = 2;
    app.set_theme(Theme::dark());
    app.mark_dirty();
    {
        let mut fb = Rgb32Framebuffer::new(&mut buf, WIDTH, HEIGHT);
        let Ok(()) = app.render(&state, &mut fb);
    }
    let _ = app.handle_raw_input(&mut state, RawInput::Wheel { delta_y: 1 }, &mapper);
    for _ in 0..45 {
        let _ = app.tick(16);
        let mut fb = Rgb32Framebuffer::new(&mut buf, WIDTH, HEIGHT);
        let Ok(()) = app.render(&state, &mut fb);
    }
    save_framebuffer_png(&buf, WIDTH, HEIGHT, &out_dir.join("dashboard_carousel.png"))?;

    println!("Exported 3 screenshots to {}", out_dir.display());
    Ok(())
}

struct Runner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    framebuffer: Vec<u32>,
    app: App<Root, SimFont>,
    state: DashboardState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<DashboardState, Msg>> Runner<Root> {
    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::ToggleTheme => {
                self.state.dark_mode = !self.state.dark_mode;
                if self.state.dark_mode {
                    self.app.set_theme(Theme::dark());
                } else {
                    self.app.set_theme(Theme::light());
                }
            }
        }
    }

    fn render_frame(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        let len = (w.get() as usize).saturating_mul(h.get() as usize);
        if self.framebuffer.len() != len {
            self.framebuffer.resize(len, 0);
            self.app.mark_dirty();
        }
        let mut renderer = Rgb32Framebuffer::new(&mut self.framebuffer, w.get(), h.get());
        let Ok(_) = self.app.render_dirty(&self.state, &mut renderer);
        if buffer.len() == self.framebuffer.len() {
            buffer.copy_from_slice(&self.framebuffer);
        }
        let _ = buffer.present();
    }
}

impl<Root: Widget<DashboardState, Msg>> ApplicationHandler for Runner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI — Smart Embedded Dashboard")
            .with_inner_size(PhysicalSize::new(WIDTH, HEIGHT))
            .with_resizable(false);

        let Ok(win) = event_loop.create_window(attrs) else {
            event_loop.exit();
            return;
        };
        let win = Rc::new(win);
        let Ok(ctx) = Context::new(Rc::clone(&win)) else {
            event_loop.exit();
            return;
        };
        let Ok(surface) = Surface::new(&ctx, Rc::clone(&win)) else {
            event_loop.exit();
            return;
        };
        win.request_redraw();
        self.window = Some(win);
        self.surface = Some(surface);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = Point::new(position.x as i32, position.y as i32);
                if self.mouse_down
                    && let Some(msg) = self.app.handle_raw_input(
                        &mut self.state,
                        RawInput::Touch {
                            pos: self.cursor_pos,
                            state: TouchState::Move,
                        },
                        &self.mapper,
                    )
                {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::MouseInput {
                state: btn_state,
                button: MouseButton::Left,
                ..
            } => {
                let touch_state = match btn_state {
                    ElementState::Pressed => {
                        self.mouse_down = true;
                        TouchState::Down
                    }
                    ElementState::Released => {
                        self.mouse_down = false;
                        TouchState::Up
                    }
                };
                if let Some(msg) = self.app.handle_raw_input(
                    &mut self.state,
                    RawInput::Touch {
                        pos: self.cursor_pos,
                        state: touch_state,
                    },
                    &self.mapper,
                ) {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -(y * 24.0) as i32,
                    MouseScrollDelta::PixelDelta(p) => -(p.y as i32),
                };
                if dy != 0
                    && let Some(msg) = self.app.handle_raw_input(
                        &mut self.state,
                        RawInput::Wheel { delta_y: dy },
                        &self.mapper,
                    )
                {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.repeat {
                    return;
                }
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                if code == KeyCode::Escape && event.state == ElementState::Pressed {
                    event_loop.exit();
                    return;
                }
                let key_state = match event.state {
                    ElementState::Pressed => KeyState::Down,
                    ElementState::Released => KeyState::Up,
                };
                let mapped = match code {
                    KeyCode::ArrowUp => Some(DefaultKey::Up),
                    KeyCode::ArrowDown => Some(DefaultKey::Down),
                    KeyCode::ArrowLeft => Some(DefaultKey::Left),
                    KeyCode::ArrowRight => Some(DefaultKey::Right),
                    KeyCode::Tab => Some(DefaultKey::Tab),
                    KeyCode::Enter | KeyCode::Space => Some(DefaultKey::Enter),
                    KeyCode::Backspace => Some(DefaultKey::Back),
                    _ => None,
                };
                if let Some(key) = mapped
                    && let Some(msg) = self.app.handle_raw_input(
                        &mut self.state,
                        RawInput::Key {
                            code: key,
                            state: key_state,
                        },
                        &self.mapper,
                    )
                {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::RedrawRequested => self.render_frame(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let dt_ms = now.duration_since(self.last_tick).as_millis().min(100) as u32;
        if dt_ms >= 16 {
            self.last_tick = now;
            if let Some(msg) = self.app.tick_gestures(&mut self.state, dt_ms) {
                self.handle_msg(msg);
            }
            let _ = self.app.tick(dt_ms);
            if self.state.toasts.tick(dt_ms) {
                self.app.mark_dirty();
            }
        }
        if self.app.is_dirty()
            && let Some(win) = self.window.as_ref()
        {
            win.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(16)));
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    if let Some(arg) = args.next()
        && arg == "--screenshots"
    {
        let dir = args.next().unwrap_or_else(|| "docs/assets".to_string());
        if let Err(err) = export_screenshots(Path::new(&dir)) {
            eprintln!("Failed to export screenshots: {err}");
            std::process::exit(1);
        }
        return;
    }

    let Ok(event_loop) = EventLoop::new() else {
        eprintln!("Failed to create winit event loop");
        return;
    };

    let mut app = App::with_fonts(build_root(), Theme::dark(), load_font());
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));

    let mut runner = Runner {
        window: None,
        surface: None,
        framebuffer: Vec::new(),
        app,
        state: DashboardState::new(),
        mapper: DefaultInputMapper,
        cursor_pos: Point::ZERO,
        mouse_down: false,
        last_tick: Instant::now(),
    };

    if let Err(err) = event_loop.run_app(&mut runner) {
        eprintln!("Event loop error: {err}");
    }
}
