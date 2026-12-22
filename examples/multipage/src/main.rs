//! Easy UI multi-page routing + system-level debug performance overlay example (`easy_ui_multipage`).
//!
//! Demonstrated features:
//! 1. `NavStack<Route, 8>` + `Router` multi-page navigation (Home / Device Settings / Debug Monitor Config), press `Esc` to go back
//! 2. `on_*_state(|s: &mut State, ...|)` for direct state updates (no `Msg` enum variants needed for every toggle/slider/navigation)
//! 3. `App` system-level performance overlay (built-in FPS counter + CPU/memory usage, configurable as FPS-only / CPU-only / Mem-only / All + 4-corner docking)

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use easy_ui_core::prelude::*;
use easy_ui_soft::Rgb32Framebuffer;
use easy_ui_ttf::TtfFont;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const WIDTH: u32 = 430;
const HEIGHT: u32 = 560;

/// Strongly typed multi-page route enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Home,
    Settings,
    Debug,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PowerMode {
    Performance,
    Balanced,
    Eco,
}

/// Only actions requiring `&mut App` use `Msg` (everything else updates state directly via `on_*_state`!).
#[derive(Clone, Copy, Debug)]
enum Msg {
    ToggleTheme,
}

const LANGUAGES: &[&str] = &["简体中文", "English", "日本語"];

struct AppState {
    nav: NavStack<Route, 8>,
    dark_mode: bool,
    // Device settings page state
    wifi_on: bool,
    brightness: i32,
    auto_sleep: bool,
    power_mode: PowerMode,
    lang_idx: usize,
    // Debug performance overlay configuration
    perf_config: PerfOverlayConfig,
    continuous_refresh: bool,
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
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/SFNS.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = fs::read(path)
            && let Ok(ttf) = TtfFont::from_bytes(&bytes, 15.0, 20.0)
        {
            return SimFont::Ttf(Box::new(ttf));
        }
    }
    SimFont::Fallback(BuiltinFont)
}

const CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(8)
    .padding(Edges::all(12));

fn build_home_page() -> impl Widget<AppState, Msg> {
    Column::new()
        .padding(Edges::all(14))
        .gap(Px(12))
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("Easy UI 多页系统主页")
                .font(FontId::MEDIUM)
                .text_token(ColorToken::Primary),
            Label::new("使用 Router + NavStack 管理多页，Esc 可返回上一页")
                .text_token(ColorToken::TextMuted),
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(10))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("功能导航（零 Msg 直接跳页）").text_token(ColorToken::TextMuted),
                    Button::new("设备设置页（on_*_state 直接改状态） →")
                        .focus_bg(ColorValue::overlay(Color::WHITE, 55))
                        .on_click_state(|s: &mut AppState| {
                            let _ = s.nav.push(Route::Settings);
                        }),
                    Button::new("Debug 系统性能监控配置（FPS/CPU/内存） →")
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .focus_bg(ColorValue::overlay(Color::rgb(37, 99, 235), 45))
                        .focus_border(1, ColorToken::Primary)
                        .on_click_state(|s: &mut AppState| {
                            let _ = s.nav.push(Route::Debug);
                        }),
                    Button::new("切换亮色 / 暗色主题")
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .focus_bg(ColorValue::overlay(Color::rgb(249, 115, 22), 55))
                        .on_click(Msg::ToggleTheme),
                )),
        ))
}

fn build_settings_page() -> impl Widget<AppState, Msg> {
    Column::new()
        .padding(Edges::all(14))
        .gap(Px(10))
        .cross_align(CrossAlign::Stretch)
        .overflow(Overflow::Auto(Axis::Vertical))
        .children((
            Row::new().gap(Px(10)).cross_align(CrossAlign::Center).children((
                Button::new("← 返回")
                    .bg(ColorToken::Surface)
                    .text_token(ColorToken::Text)
                    .border(1, ColorToken::Border)
                    .padding(Edges::xy(10, 5))
                    .on_click_state(|s: &mut AppState| {
                        let _ = s.nav.pop();
                    }),
                Label::new("设备设置")
                    .font(FontId::MEDIUM)
                    .text_token(ColorToken::Primary),
            )),
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(10))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("无线与背光（全部 on_*_state 直接改状态）").text_token(ColorToken::TextMuted),
                    Switch::new(|s: &AppState| s.wifi_on)
                        .label("启用无线网络")
                        .on_toggle_state(|s, v| s.wifi_on = v),
                    Slider::new(|s: &AppState| s.brightness, 0, 100)
                        .step(5)
                        .on_change_state(|s, v| s.brightness = v),
                    Checkbox::new("无操作 5 分钟自动息屏", |s: &AppState| s.auto_sleep)
                        .on_toggle_state(|s, v| s.auto_sleep = v),
                )),
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(10))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("功耗模式与语言（悬浮下拉框）").text_token(ColorToken::TextMuted),
                    Row::new().gap(Px(14)).children((
                        Radio::new("性能", PowerMode::Performance, |s: &AppState| s.power_mode)
                            .on_select_state(|s, m| s.power_mode = m),
                        Radio::new("均衡", PowerMode::Balanced, |s: &AppState| s.power_mode)
                            .on_select_state(|s, m| s.power_mode = m),
                        Radio::new("节能", PowerMode::Eco, |s: &AppState| s.power_mode)
                            .on_select_state(|s, m| s.power_mode = m),
                    )),
                    Select::new(LANGUAGES, |s: &AppState| s.lang_idx)
                        .on_change_state(|s, idx| s.lang_idx = idx),
                )),
        ))
}

fn build_debug_page() -> impl Widget<AppState, Msg> {
    Column::new()
        .padding(Edges::all(14))
        .gap(Px(10))
        .cross_align(CrossAlign::Stretch)
        .overflow(Overflow::Auto(Axis::Vertical))
        .children((
            Row::new().gap(Px(10)).cross_align(CrossAlign::Center).children((
                Button::new("← 返回")
                    .bg(ColorToken::Surface)
                    .text_token(ColorToken::Text)
                    .border(1, ColorToken::Border)
                    .padding(Edges::xy(10, 5))
                    .on_click_state(|s: &mut AppState| {
                        let _ = s.nav.pop();
                    }),
                Label::new("Debug 系统监控配置")
                    .font(FontId::MEDIUM)
                    .text_token(ColorToken::Primary),
            )),
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(10))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("系统级性能浮层开关（独立勾选任意组合）").text_token(ColorToken::TextMuted),
                    Switch::new(|s: &AppState| s.perf_config.enabled)
                        .label("启用性能监控浮层")
                        .on_toggle_state(|s, v| s.perf_config.enabled = v),
                    Row::new().gap(Px(14)).children((
                        Checkbox::new("FPS", |s: &AppState| s.perf_config.show_fps)
                            .on_toggle_state(|s, v| s.perf_config.show_fps = v),
                        Checkbox::new("CPU", |s: &AppState| s.perf_config.show_cpu)
                            .on_toggle_state(|s, v| s.perf_config.show_cpu = v),
                        Checkbox::new("内存", |s: &AppState| s.perf_config.show_mem)
                            .on_toggle_state(|s, v| s.perf_config.show_mem = v),
                    )),
                    Row::new().gap(Px(6)).children((
                        Button::new("仅FPS")
                            .padding(Edges::xy(8, 5))
                            .on_click_state(|s: &mut AppState| {
                                let c = s.perf_config.corner;
                                s.perf_config = PerfOverlayConfig::only_fps().corner(c);
                            }),
                        Button::new("仅CPU")
                            .padding(Edges::xy(8, 5))
                            .bg(ColorToken::Surface)
                            .text_token(ColorToken::Text)
                            .border(1, ColorToken::Border)
                            .on_click_state(|s: &mut AppState| {
                                let c = s.perf_config.corner;
                                s.perf_config = PerfOverlayConfig::only_cpu().corner(c);
                            }),
                        Button::new("仅内存")
                            .padding(Edges::xy(8, 5))
                            .bg(ColorToken::Surface)
                            .text_token(ColorToken::Text)
                            .border(1, ColorToken::Border)
                            .on_click_state(|s: &mut AppState| {
                                let c = s.perf_config.corner;
                                s.perf_config = PerfOverlayConfig::only_mem().corner(c);
                            }),
                        Button::new("全显示")
                            .padding(Edges::xy(8, 5))
                            .bg(ColorToken::Surface)
                            .text_token(ColorToken::Text)
                            .border(1, ColorToken::Border)
                            .on_click_state(|s: &mut AppState| {
                                let c = s.perf_config.corner;
                                s.perf_config = PerfOverlayConfig::all().corner(c);
                            }),
                    )),
                )),
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(10))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("浮层停靠角落 & 满帧压力测试").text_token(ColorToken::TextMuted),
                    Row::new().gap(Px(12)).children((
                        Radio::new("左上", OverlayCorner::TopLeft, |s: &AppState| {
                            s.perf_config.corner
                        })
                        .on_select_state(|s, c| s.perf_config.corner = c),
                        Radio::new("右上", OverlayCorner::TopRight, |s: &AppState| {
                            s.perf_config.corner
                        })
                        .on_select_state(|s, c| s.perf_config.corner = c),
                        Radio::new("左下", OverlayCorner::BottomLeft, |s: &AppState| {
                            s.perf_config.corner
                        })
                        .on_select_state(|s, c| s.perf_config.corner = c),
                        Radio::new("右下", OverlayCorner::BottomRight, |s: &AppState| {
                            s.perf_config.corner
                        })
                        .on_select_state(|s, c| s.perf_config.corner = c),
                    )),
                    Switch::new(|s: &AppState| s.continuous_refresh)
                        .label("连续重绘（测试实时 60 FPS）")
                        .on_toggle_state(|s, v| s.continuous_refresh = v),
                )),
        ))
}

fn build_router() -> impl Widget<AppState, Msg> {
    Router::with_depth(|s: &AppState| s.nav.snapshot())
        .page(Route::Home, build_home_page())
        .page(Route::Settings, build_settings_page())
        .page(Route::Debug, build_debug_page())
}

struct MultipageRunner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    app: App<Root, SimFont>,
    state: AppState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<AppState, Msg>> MultipageRunner<Root> {
    fn sync_perf_config(&mut self) {
        self.app.set_perf_overlay(self.state.perf_config);
    }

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

        let render_start = Instant::now();
        let mut renderer = Rgb32Framebuffer::new(&mut buffer, w.get(), h.get());
        let _ = self.app.render(&self.state, &mut renderer);
        let render_us = render_start.elapsed().as_micros();
        let _ = buffer.present();

        // Estimate frame render CPU usage against a 16,666 us (60fps) frame budget, plus demo memory usage
        let cpu_pct = ((render_us * 100) / 16_666).min(100) as u8;
        let mem_pct = 24u8;
        self.app.set_system_metrics(cpu_pct, mem_pct);
    }
}

impl<Root: Widget<AppState, Msg>> ApplicationHandler for MultipageRunner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI 多页面 + Debug 性能监控 (1:1 物理像素)")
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
                self.sync_perf_config();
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
                self.sync_perf_config();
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
                if event.state != ElementState::Pressed || event.repeat {
                    return;
                }
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                match code {
                    KeyCode::Escape => {
                        if self.state.nav.can_pop() {
                            let _ = self.state.nav.pop();
                            self.app.mark_dirty();
                        } else {
                            event_loop.exit();
                        }
                    }
                    _ => {
                        let raw = match code {
                            KeyCode::ArrowUp => Some(RawInput::Encoder {
                                delta: -1,
                                pressed: false,
                            }),
                            KeyCode::ArrowDown | KeyCode::Tab => Some(RawInput::Encoder {
                                delta: 1,
                                pressed: false,
                            }),
                            KeyCode::Enter | KeyCode::Space => Some(RawInput::Encoder {
                                delta: 0,
                                pressed: true,
                            }),
                            _ => None,
                        };
                        if let Some(r) = raw
                            && let Some(msg) =
                                self.app.handle_raw_input(&mut self.state, r, &self.mapper)
                        {
                            self.handle_msg(msg);
                        }
                        self.sync_perf_config();
                    }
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
            if self.state.continuous_refresh {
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
    let Ok(event_loop) = EventLoop::new() else {
        eprintln!("Failed to create winit event loop");
        return;
    };

    let initial_perf = PerfOverlayConfig::all();
    let mut app = App::with_fonts(build_router(), Theme::light(), load_font());
    app.set_perf_overlay(initial_perf);

    let mut runner = MultipageRunner {
        window: None,
        surface: None,
        app,
        state: AppState {
            nav: NavStack::new(Route::Home),
            dark_mode: false,
            wifi_on: true,
            brightness: 65,
            auto_sleep: true,
            power_mode: PowerMode::Balanced,
            lang_idx: 0,
            perf_config: initial_perf,
            continuous_refresh: true,
        },
        mapper: DefaultInputMapper,
        cursor_pos: Point::ZERO,
        mouse_down: false,
        last_tick: Instant::now(),
    };

    if let Err(err) = event_loop.run_app(&mut runner) {
        eprintln!("Event loop error: {err}");
    }
}
