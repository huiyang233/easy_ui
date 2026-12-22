//! Easy UI desktop simulator demo (`winit + softbuffer` true 1:1 physical pixels without macOS 2x scaling).
//!
//! Controls:
//! - Left click / long-press (500ms) / drag to scroll list / freehand draw on bottom canvas / scroll wheel
//! - Up/Down arrows or Tab: focus navigation (simulates encoder rotation / keyboard)
//! - Enter / Space: confirm focused item (simulates encoder press)
//! - `T` key or click the "Toggle Theme" button: toggle light / dark theme
//! - `F` key or click the "Focus Ring" button: show / hide global focus ring (`FocusRingStyle::None`)
//! - `C` key or click the "Clear Canvas" button: clear strokes on the bottom drawing canvas
//! - Short press the "Scan (Long Press)" button to toggle Wi-Fi item count; long press 500ms to trigger long-press event

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use easy_ui_core::impl_styled;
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

/// True physical pixel dimensions (strict 1:1 pixel mapping on macOS Retina displays without 2x scaling)
const WIDTH: u32 = 420;
const HEIGHT: u32 = 600;

#[derive(Clone, Copy, Debug)]
enum Msg {
    SelectWifi(usize),
    ToggleTheme,
    ToggleFocusRing,
    RescanWifi,
    LongPressScan,
    ClearCanvas,
    CanvasStrokeStart(Point),
    CanvasStrokeMove(Point),
    CanvasStrokeEnd,
}

#[derive(Clone, Copy)]
struct WifiInfo {
    ssid: &'static str,
}

const FULL_WIFIS: [WifiInfo; 10] = [
    WifiInfo { ssid: "客厅 5G 极速网络 (-42dBm)" },
    WifiInfo { ssid: "办公室研发实验室 (-51dBm)" },
    WifiInfo { ssid: "ESP32-S3 配网热点 (-58dBm)" },
    WifiInfo { ssid: "访客无线 Guest-Net (-63dBm)" },
    WifiInfo { ssid: "楼下咖啡馆 Wi-Fi (-69dBm)" },
    WifiInfo { ssid: "智能家居传感器网关 (-72dBm)" },
    WifiInfo { ssid: "卧室 2.4G 网络 (-75dBm)" },
    WifiInfo { ssid: "工作室 Studio-5G (-78dBm)" },
    WifiInfo { ssid: "隔壁邻居信号 (-84dBm)" },
    WifiInfo { ssid: "公共免费热点 (-89dBm)" },
];

struct AppState {
    wifi_count: usize,
    status: &'static str,
    dark_mode: bool,
    show_focus_ring: bool,
    /// Canvas polyline strokes (`Vec<Vec<Point>>` for desktop demo only; embedded targets can use fixed-size arrays)
    strokes: Vec<Vec<Point>>,
    drawing: bool,
}

impl AppState {
    fn wifis(&self) -> &[WifiInfo] {
        let len = self.wifi_count.min(FULL_WIFIS.len());
        FULL_WIFIS.get(..len).unwrap_or(&[])
    }
}

/// Simulator font wrapper: prefers system `.ttf`/`.ttc` fonts, falling back to the built-in 8x8 font if not found.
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

fn load_simulator_font() -> SimFont {
    let candidates = [
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/SFNS.ttf",
    ];

    if let Ok(custom) = std::env::var("EASY_UI_FONT")
        && let Ok(bytes) = fs::read(&custom)
        && let Ok(ttf) = TtfFont::from_bytes(&bytes, 16.0, 22.0)
    {
        return SimFont::Ttf(Box::new(ttf));
    }

    for path in candidates {
        if let Ok(bytes) = fs::read(path)
            && let Ok(ttf) = TtfFont::from_bytes(&bytes, 16.0, 22.0)
        {
            return SimFont::Ttf(Box::new(ttf));
        }
    }

    SimFont::Fallback(BuiltinFont)
}

/// Custom anti-aliased circular status indicator widget.
struct StatusDot {
    radius: u16,
    style: Style,
}

impl StatusDot {
    const fn new(radius: u16) -> Self {
        Self {
            radius,
            style: Style::new(),
        }
    }
}

impl_styled!(StatusDot, style);

impl<State, Msg> Widget<State, Msg> for StatusDot {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, _available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let d = u32::from(self.radius).saturating_mul(2);
        Size::new(d, d)
    }

    fn render<R: Renderer>(
        &mut self,
        _state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let cx = rect.left().saturating_add((rect.size.width / 2) as i32);
        let cy = rect.top().saturating_add((rect.size.height / 2) as i32);
        let fill = self
            .style
            .bg
            .map_or_else(|| ctx.theme.color(ColorToken::Primary), |c| c.resolve(ctx.theme));
        ctx.renderer.draw_circle(
            Point::new(cx, cy),
            self.radius,
            Some(fill),
            Some((2, ctx.theme.color(ColorToken::Surface))),
        )
    }
}

/// Bottom interactive canvas painter: demonstrates circles, lines, translucent rectangles, text, and freehand polylines.
struct DemoCanvasPainter;

impl CanvasPaint<AppState> for DemoCanvasPainter {
    fn paint<R: Renderer>(
        &self,
        state: &AppState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let sz = p.size();
        // Background hint text (with alpha)
        p.draw_text(
            Point::new(10, 8),
            "画板区：拖拽鼠标手绘（演示画线/画圆/透明叠加）",
            FontId::SMALL,
            Color::rgba(128, 138, 155, 190),
        )?;

        // Built-in demo shapes on the right: anti-aliased circle + translucent rounded box + anti-aliased line
        let rx = (sz.width as i32).saturating_sub(56);
        p.draw_circle(
            Point::new(rx, 66),
            20,
            Some(Color::rgb(59, 130, 246)),
            Some((2, p.theme().color(ColorToken::Surface))),
        )?;
        p.fill_rect(
            Rect::new(rx.saturating_sub(14), 52, 40, 28),
            Color::rgba(249, 115, 22, 120),
        )?;
        p.draw_line(
            Point::new(14, (sz.height as i32).saturating_sub(18)),
            Point::new(140, (sz.height as i32).saturating_sub(18)),
            3,
            Color::rgba(34, 197, 94, 210),
        )?;

        // Draw user freehand strokes
        let stroke_color = p.theme().color(ColorToken::Primary);
        for stroke in &state.strokes {
            if stroke.len() == 1
                && let Some(&pt) = stroke.first()
            {
                p.draw_circle(pt, 2, Some(stroke_color), None)?;
            } else {
                p.draw_polyline(stroke, 3, stroke_color)?;
            }
        }
        Ok(())
    }
}

fn map_canvas_pointer(pe: PointerEvent) -> Option<Msg> {
    match pe {
        PointerEvent::PressDown(pos) => Some(Msg::CanvasStrokeStart(pos)),
        PointerEvent::DragStart { current, .. } | PointerEvent::DragMove { current, .. } => {
            Some(Msg::CanvasStrokeMove(current))
        }
        PointerEvent::PressUp(_) | PointerEvent::DragEnd { .. } | PointerEvent::Cancel => {
            Some(Msg::CanvasStrokeEnd)
        }
        _ => None,
    }
}

const ACTION_BTN_STYLE: Style = Style::new()
    .bg_token(ColorToken::Primary)
    .text_color(ColorValue::Token(ColorToken::OnPrimary))
    .radius(8)
    .padding(Edges::xy(10, 7));

fn build_ui() -> impl Widget<AppState, Msg> {
    Column::new()
        .padding(Edges::all(12))
        .gap(Px(9))
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().gap(Px(8)).cross_align(CrossAlign::Center).children((
                StatusDot::new(9).bg(Color::rgb(34, 197, 94)),
                Label::new("Easy UI 嵌入式框架")
                    .font(FontId::MEDIUM)
                    .text_token(ColorToken::Primary),
            )),
            Label::new("1:1物理像素")
                .absolute(298, 4)
                .bg(ColorToken::Surface)
                .border(1, ColorToken::Border)
                .radius(6)
                .padding(Edges::xy(6, 3))
                .text_token(ColorToken::TextMuted),
            DynamicLabel::new(|s: &AppState| s.status)
                .bg(ColorToken::Surface)
                .border(1, ColorToken::Border)
                .radius(8)
                .padding(Edges::xy(10, 7)),
            Row::new().gap(Px(6)).children((
                Button::new("切换主题")
                    .style(ACTION_BTN_STYLE)
                    .focus_bg(ColorValue::overlay(Color::WHITE, 65))
                    .focus_text_color(ColorValue::overlay(Color::rgb(255, 240, 150), 110))
                    .on_click(Msg::ToggleTheme),
                Button::new("焦点框")
                    .style(ACTION_BTN_STYLE)
                    .bg(ColorToken::Surface)
                    .text_token(ColorToken::Text)
                    .border(1, ColorToken::Border)
                    .focus_bg(ColorValue::overlay(Color::rgb(37, 99, 235), 45))
                    .focus_text_color(ColorToken::Primary)
                    .focus_border(1, ColorToken::Primary)
                    .on_click(Msg::ToggleFocusRing),
                Button::new("扫描(长按)")
                    .style(ACTION_BTN_STYLE)
                    .bg(ColorToken::Surface)
                    .text_token(ColorToken::Text)
                    .border(1, ColorToken::Border)
                    .focus_bg(ColorValue::overlay(Color::rgb(249, 115, 22), 55))
                    .focus_border(1, ColorToken::FocusRing)
                    .on_click(Msg::RescanWifi)
                    .on_long_press(Msg::LongPressScan),
                Button::new("清画板")
                    .style(ACTION_BTN_STYLE)
                    .bg(ColorToken::Surface)
                    .text_token(ColorToken::Text)
                    .border(1, ColorToken::Border)
                    .focus_bg(ColorValue::overlay(Color::rgb(239, 68, 68), 55))
                    .focus_border(1, Color::rgb(239, 68, 68))
                    .on_click(Msg::ClearCanvas),
            )),
            Label::new("附近 Wi-Fi 列表（拖拽 / 滚轮 / 编码器）:").text_token(ColorToken::TextMuted),
            ListView::new(AppState::wifis, |item: &WifiInfo| item.ssid)
                .height(Length::Px(200))
                .item_height(Px(30))
                .item_gap(Px(4))
                .overflow(Overflow::Auto(Axis::Vertical))
                .on_select(Msg::SelectWifi),
            Canvas::new(DemoCanvasPainter)
                .height(Length::Px(150))
                .padding(Edges::all(4))
                .on_pointer(map_canvas_pointer),
        ))
}

struct SimulatorApp<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    app: App<Root, SimFont>,
    state: AppState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<AppState, Msg>> SimulatorApp<Root> {
    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::SelectWifi(idx) => {
                if let Some(wifi) = self.state.wifis().get(idx) {
                    self.state.status = wifi.ssid;
                    self.app.mark_dirty();
                }
            }
            Msg::ToggleTheme => {
                self.state.dark_mode = !self.state.dark_mode;
                if self.state.dark_mode {
                    self.app.set_theme(Theme::dark());
                    self.state.status = "当前主题：暗色模式 (Dark)";
                } else {
                    self.app.set_theme(Theme::light());
                    self.state.status = "当前主题：亮色模式 (Light)";
                }
            }
            Msg::ToggleFocusRing => {
                self.state.show_focus_ring = !self.state.show_focus_ring;
                if self.state.show_focus_ring {
                    self.app.set_focus_ring(FocusRingStyle::default_outline());
                    self.state.status = "焦点框：已开启默认滑动外框";
                } else {
                    self.app.set_focus_ring(FocusRingStyle::None);
                    self.state.status = "焦点框：已隐藏 (FocusRingStyle::None)";
                }
            }
            Msg::RescanWifi => {
                self.state.wifi_count = if self.state.wifi_count == FULL_WIFIS.len() {
                    3
                } else {
                    FULL_WIFIS.len()
                };
                self.state.status = if self.state.wifi_count == 3 {
                    "扫描完成：发现 3 个 Wi-Fi 网络"
                } else {
                    "扫描完成：发现 10 个 Wi-Fi 网络"
                };
                self.app.mark_dirty();
            }
            Msg::LongPressScan => {
                self.state.status = "长按触发：进入高级 Wi-Fi 配置模式！";
                self.app.mark_dirty();
            }
            Msg::ClearCanvas => {
                self.state.strokes.clear();
                self.state.status = "画板已清空";
                self.app.mark_dirty();
            }
            Msg::CanvasStrokeStart(pt) => {
                self.state.drawing = true;
                self.state.strokes.push(vec![pt]);
                self.app.mark_dirty();
            }
            Msg::CanvasStrokeMove(pt) => {
                if self.state.drawing {
                    if let Some(last) = self.state.strokes.last_mut() {
                        last.push(pt);
                    }
                    self.app.mark_dirty();
                }
            }
            Msg::CanvasStrokeEnd => {
                self.state.drawing = false;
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
        let mut renderer = Rgb32Framebuffer::new(&mut buffer, w.get(), h.get());
        let _ = self.app.render(&self.state, &mut renderer);
        let _ = buffer.present();
    }
}

impl<Root: Widget<AppState, Msg>> ApplicationHandler for SimulatorApp<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI 模拟器 (winit+softbuffer 1:1 物理像素)")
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
                    KeyCode::Escape => event_loop.exit(),
                    KeyCode::KeyT => self.handle_msg(Msg::ToggleTheme),
                    KeyCode::KeyF => self.handle_msg(Msg::ToggleFocusRing),
                    KeyCode::KeyR => self.handle_msg(Msg::RescanWifi),
                    KeyCode::KeyC => self.handle_msg(Msg::ClearCanvas),
                    _ => {
                        let raw = match code {
                            KeyCode::ArrowUp => Some(RawInput::Encoder {
                                delta: -1,
                                pressed: false,
                            }),
                            KeyCode::ArrowDown => Some(RawInput::Encoder {
                                delta: 1,
                                pressed: false,
                            }),
                            KeyCode::Tab => Some(RawInput::Key {
                                code: DefaultKey::Tab,
                                state: KeyState::Down,
                            }),
                            KeyCode::Enter => Some(RawInput::Encoder {
                                delta: 0,
                                pressed: true,
                            }),
                            KeyCode::Space => Some(RawInput::Key {
                                code: DefaultKey::Enter,
                                state: KeyState::Down,
                            }),
                            _ => None,
                        };
                        if let Some(r) = raw
                            && let Some(msg) =
                                self.app.handle_raw_input(&mut self.state, r, &self.mapper)
                        {
                            self.handle_msg(msg);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
            }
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

    let fonts = load_simulator_font();
    let app = App::with_fonts(build_ui(), Theme::light(), fonts);

    let mut runner = SimulatorApp {
        window: None,
        surface: None,
        app,
        state: AppState {
            wifi_count: FULL_WIFIS.len(),
            status: "1:1 真实物理像素：试试拖拽底部画板或方向键切换焦点",
            dark_mode: false,
            show_focus_ring: true,
            strokes: Vec::new(),
            drawing: false,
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
