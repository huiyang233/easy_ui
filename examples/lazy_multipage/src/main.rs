//! Easy UI memory-saving optimization demo (`easy_ui_lazy_multipage`).
//!
//! Demonstrates all core optimizations in one place (minimal API, `0 unsafe`, `0 heap fragmentation`):
//! 1. **`LazyRouter` + `define_pages!`**: 5 pages keep only the currently active page in RAM
//!    (`RAM = max(single page)` instead of summing all 5 pages). The home page prints exact byte counts
//!    comparing `LazyRouter` against keeping all 5 pages resident!
//! 2. **Full focus stack memory**: pushing any nested page resets focus to 0; pressing `Esc` or Back to `pop`
//!    precisely restores the previous page's focus. Meanwhile, all app data (Wi-Fi / brightness / sensors)
//!    lives in `AppState` and persists across navigation!
//! 3. **`App::render_dirty` dirty-rectangle partial refresh**: redraws only changed regions; the bottom
//!    status bar displays the bounding box size of the most recent dirty flush in real time.
//! 4. **One-command rendering quality comparison**:
//!    - Default high-quality 256-level SDF (1/8 octant symmetry): `cargo run -p easy_ui_lazy_multipage`
//!    - Ultra-fast sqrt-free mode for low-end MCUs: `cargo run -p easy_ui_lazy_multipage --features easy_ui_core/fast-shapes`

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use easy_ui_core::define_pages;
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
const HEIGHT: u32 = 540;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Home,
    Network,
    Display,
    Sensors,
    About,
}

#[derive(Clone, Copy, Debug)]
enum Msg {
    ToggleTheme,
}

const WIFI_LIST: &[&str] = &[
    "客厅 5G 极速网络 (-42dBm)",
    "研发实验室 (-51dBm)",
    "ESP32-C6 配网热点 (-58dBm)",
    "访客无线 (-65dBm)",
];

struct DeviceState {
    nav: NavStack<Route, 8>,
    dark_mode: bool,
    wifi_on: bool,
    selected_wifi: usize,
    brightness: i32,
    auto_sleep: bool,
    temp_pct: u32,
    battery_pct: u32,
    ram_summary: String,
    dirty_summary: String,
    toasts: ToastManager<4>,
}

impl DeviceState {
    fn wifis(&self) -> &[&'static str] {
        WIFI_LIST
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
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/SFNS.ttf",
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
    .radius(8)
    .padding(Edges::all(12));

// 5 concrete page types (for `define_pages!` to generate a single `enum ActivePage`, RAM = max of these 5 pages)
type HomePage = Flex<(
    Flex<(Label<'static>, Button<'static, DeviceState, Msg>)>,
    Flex<(Label<'static>, DynamicLabel<DeviceState>, DynamicLabel<DeviceState>)>,
    Flex<(
        Label<'static>,
        Button<'static, DeviceState, Msg>,
        Button<'static, DeviceState, Msg>,
        Button<'static, DeviceState, Msg>,
        Button<'static, DeviceState, Msg>,
    )>,
)>;

type NetworkPage = Flex<(
    Flex<(Button<'static, DeviceState, Msg>, Label<'static>)>,
    Flex<(
        Switch<'static, DeviceState, Msg>,
        ListView<DeviceState, &'static str, Msg>,
    )>,
)>;

type DisplayPage = Flex<(
    Flex<(Button<'static, DeviceState, Msg>, Label<'static>)>,
    Flex<(
        Label<'static>,
        Slider<DeviceState, Msg>,
        ProgressBar<DeviceState>,
        Checkbox<'static, DeviceState, Msg>,
    )>,
)>;

type SensorsPage = Flex<(
    Flex<(Button<'static, DeviceState, Msg>, Label<'static>)>,
    Flex<(
        Flex<(RingGauge<'static, DeviceState>, RingGauge<'static, DeviceState>)>,
        Button<'static, DeviceState, Msg>,
    )>,
)>;

type AboutPage = Flex<(
    Flex<(Button<'static, DeviceState, Msg>, Label<'static>)>,
    Flex<(Label<'static>, Divider, Label<'static>, MarqueeLabel<'static>)>,
)>;

// One-line zero-dependency declarative macro: automatically implements `Widget<DeviceState, Msg>` for the 5-page enum
define_pages!(ActivePage<DeviceState, Msg> {
    Home(HomePage),
    Network(NetworkPage),
    Display(DisplayPage),
    Sensors(SensorsPage),
    About(AboutPage),
});

fn back_btn() -> Button<'static, DeviceState, Msg> {
    Button::new("← 返回")
        .bg(ColorToken::Surface)
        .text_token(ColorToken::Text)
        .border(1, ColorToken::Border)
        .padding(Edges::xy(10, 5))
        .on_click_state(|s: &mut DeviceState| {
            let _ = s.nav.pop();
        })
}

fn build_home() -> HomePage {
    Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new()
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Label::new("LazyRouter 省内存多页")
                        .font(FontId::MEDIUM)
                        .text_token(ColorToken::Primary),
                    Button::new("换肤")
                        .padding(Edges::xy(10, 5))
                        .on_click(Msg::ToggleTheme),
                )),
            Column::new()
                .style(CARD_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("实时 RAM 与脏矩形监控").text_token(ColorToken::TextMuted),
                    DynamicLabel::new(|s: &DeviceState| s.ram_summary.as_str()).wrap(),
                    DynamicLabel::new(|s: &DeviceState| s.dirty_summary.as_str())
                        .text_token(ColorToken::Primary),
                )),
            Column::new()
                .style(CARD_STYLE)
                .gap(8.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("5 页导航（切页重建壳子，Esc 返回自动恢复焦点与数据）")
                        .text_token(ColorToken::TextMuted)
                        .wrap(),
                    Button::new("1. 网络与 Wi-Fi 列表 →")
                        .on_click_state(|s: &mut DeviceState| {
                            let _ = s.nav.push(Route::Network);
                        }),
                    Button::new("2. 屏幕亮度与休眠设置 →")
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .on_click_state(|s: &mut DeviceState| {
                            let _ = s.nav.push(Route::Display);
                        }),
                    Button::new("3. 传感器环形仪表盘 →")
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .on_click_state(|s: &mut DeviceState| {
                            let _ = s.nav.push(Route::Sensors);
                        }),
                    Button::new("4. 关于本框架与优化特性 →")
                        .bg(ColorToken::Surface)
                        .text_token(ColorToken::Text)
                        .border(1, ColorToken::Border)
                        .on_click_state(|s: &mut DeviceState| {
                            let _ = s.nav.push(Route::About);
                        }),
                )),
        ))
}

fn build_network() -> NetworkPage {
    Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().gap(10.px()).cross_align(CrossAlign::Center).children((
                back_btn(),
                Label::new("网络配置")
                    .font(FontId::MEDIUM)
                    .text_token(ColorToken::Primary),
            )),
            Column::new()
                .style(CARD_STYLE)
                .gap(10.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Switch::new(|s: &DeviceState| s.wifi_on)
                        .label("启用 Wi-Fi 模块（数据存 AppState）")
                        .on_toggle_state(|s, v| {
                            s.wifi_on = v;
                            s.toasts.info(if v { "Wi-Fi 已开启" } else { "Wi-Fi 已关闭" });
                        }),
                    ListView::new(DeviceState::wifis, |item: &&'static str| *item)
                        .height(160.px())
                        .item_height(32.px())
                        .on_select_state(|s, idx| {
                            s.selected_wifi = idx;
                            if let Some(&name) = WIFI_LIST.get(idx) {
                                s.toasts.success(name);
                            }
                        }),
                )),
        ))
}

fn build_display() -> DisplayPage {
    Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().gap(10.px()).cross_align(CrossAlign::Center).children((
                back_btn(),
                Label::new("显示与背光")
                    .font(FontId::MEDIUM)
                    .text_token(ColorToken::Primary),
            )),
            Column::new()
                .style(CARD_STYLE)
                .gap(12.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("拖动滑块调节背光亮度（返回主页再进来值依然保留）")
                        .text_token(ColorToken::TextMuted)
                        .wrap(),
                    Slider::new(|s: &DeviceState| s.brightness, 0, 100)
                        .step(5)
                        .on_change_state(|s, v| s.brightness = v),
                    ProgressBar::new(|s: &DeviceState| s.brightness.max(0) as u32, 100)
                        .show_percent(true),
                    Checkbox::new("无操作 5 分钟自动息屏", |s: &DeviceState| s.auto_sleep)
                        .on_toggle_state(|s, v| s.auto_sleep = v),
                )),
        ))
}

fn build_sensors() -> SensorsPage {
    Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().gap(10.px()).cross_align(CrossAlign::Center).children((
                back_btn(),
                Label::new("实时传感器仪表盘")
                    .font(FontId::MEDIUM)
                    .text_token(ColorToken::Primary),
            )),
            Column::new()
                .style(CARD_STYLE)
                .gap(14.px())
                .cross_align(CrossAlign::Center)
                .children((
                    Row::new().gap(24.px()).children((
                        RingGauge::new(|s: &DeviceState| s.temp_pct, 100)
                            .size(96.px(), 96.px())
                            .thickness(8)
                            .label("温度"),
                        RingGauge::new(|s: &DeviceState| s.battery_pct, 100)
                            .size(96.px(), 96.px())
                            .thickness(8)
                            .ring_color(Color::rgb(34, 197, 94))
                            .label("电量"),
                    )),
                    Button::new("模拟采样更新 (+10%)").on_click_state(|s: &mut DeviceState| {
                        s.temp_pct = (s.temp_pct + 10) % 100;
                        s.battery_pct = if s.battery_pct <= 15 { 95 } else { s.battery_pct - 10 };
                        s.toasts.success("传感器读数已刷新");
                    }),
                )),
        ))
}

fn build_about() -> AboutPage {
    Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().gap(10.px()).cross_align(CrossAlign::Center).children((
                back_btn(),
                Label::new("关于 Easy UI")
                    .font(FontId::MEDIUM)
                    .text_token(ColorToken::Primary),
            )),
            Column::new()
                .style(CARD_STYLE)
                .gap(8.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("本示例使用 LazyRouter + define_pages! 管理 5 个页面，RAM 仅占最重单页的大小，配合 1/8 对称加速与 DirtyRegion 局部刷新。")
                        .wrap()
                        .line_spacing(4),
                    Divider::horizontal(),
                    Label::new("支持 --features easy_ui_core/fast-shapes 一键切换极速无开方模式")
                        .text_token(ColorToken::TextMuted)
                        .wrap(),
                    Label::new("跑马灯提示：Easy UI — #![no_std] · 0 unsafe · 0 panic · 0 堆碎片！")
                        .marquee()
                        .text_token(ColorToken::Primary),
                )),
        ))
}

fn build_page(route: Route) -> ActivePage {
    match route {
        Route::Home => ActivePage::Home(build_home()),
        Route::Network => ActivePage::Network(build_network()),
        Route::Display => ActivePage::Display(build_display()),
        Route::Sensors => ActivePage::Sensors(build_sensors()),
        Route::About => ActivePage::About(build_about()),
    }
}

fn build_root() -> impl Widget<DeviceState, Msg> {
    let router = LazyRouter::<DeviceState, Route, ActivePage, 8>::new(
        |s| s.nav.snapshot(),
        build_page,
    );
    ToastOverlay::new(router, |s: &DeviceState| &s.toasts)
}

struct Runner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    framebuffer: Vec<u32>,
    app: App<Root, SimFont>,
    state: DeviceState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<DeviceState, Msg>> Runner<Root> {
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
        let Ok(flushed) = self.app.render_dirty(&self.state, &mut renderer);
        if buffer.len() == self.framebuffer.len() {
            buffer.copy_from_slice(&self.framebuffer);
        }
        let bbox = flushed.bounding_box(Size::new(w.get(), h.get()));
        if !bbox.is_empty() {
            self.state.dirty_summary = format!(
                "上次脏矩形刷新：{}×{} @ ({}, {})",
                bbox.size.width,
                bbox.size.height,
                bbox.left(),
                bbox.top()
            );
        }
        let _ = buffer.present();
    }
}

impl<Root: Widget<DeviceState, Msg>> ApplicationHandler for Runner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI 省内存多页优化示例 (LazyRouter + DirtyRegion)")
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
                    KeyCode::ArrowUp => {
                        let _ = self.app.handle_raw_input(
                            &mut self.state,
                            RawInput::Encoder {
                                delta: -1,
                                pressed: false,
                            },
                            &self.mapper,
                        );
                    }
                    KeyCode::ArrowDown | KeyCode::Tab => {
                        let _ = self.app.handle_raw_input(
                            &mut self.state,
                            RawInput::Encoder {
                                delta: 1,
                                pressed: false,
                            },
                            &self.mapper,
                        );
                    }
                    KeyCode::Enter | KeyCode::Space => {
                        if let Some(msg) = self.app.handle_raw_input(
                            &mut self.state,
                            RawInput::Encoder {
                                delta: 0,
                                pressed: true,
                            },
                            &self.mapper,
                        ) {
                            self.handle_msg(msg);
                        }
                    }
                    _ => {}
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
    let Ok(event_loop) = EventLoop::new() else {
        eprintln!("Failed to create winit event loop");
        return;
    };

    let sum_5_pages = core::mem::size_of::<HomePage>()
        + core::mem::size_of::<NetworkPage>()
        + core::mem::size_of::<DisplayPage>()
        + core::mem::size_of::<SensorsPage>()
        + core::mem::size_of::<AboutPage>();
    let lazy_enum = core::mem::size_of::<ActivePage>();
    let saved_pct = ((sum_5_pages.saturating_sub(lazy_enum)) * 100) / sum_5_pages.max(1);

    let mut app = App::with_fonts(build_root(), Theme::dark(), load_font());
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));

    let mut runner = Runner {
        window: None,
        surface: None,
        framebuffer: Vec::new(),
        app,
        state: DeviceState {
            nav: NavStack::new(Route::Home),
            dark_mode: true,
            wifi_on: true,
            selected_wifi: 0,
            brightness: 70,
            auto_sleep: true,
            temp_pct: 42,
            battery_pct: 85,
            ram_summary: format!(
                "5 页常驻合计：{} B  →  LazyRouter 仅占：{} B（直省 {}% RAM！）",
                sum_5_pages, lazy_enum, saved_pct
            ),
            dirty_summary: "等待首帧脏矩形统计...".to_string(),
            toasts: ToastManager::new(ToastPolicy::Replace),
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
