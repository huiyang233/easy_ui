//! Easy UI text input + floating soft keyboard demo (`easy_ui_input_demo`).
//!
//! Demonstrates:
//! 1. Standard text input (`InputMode::Text`): click or press Enter to open full keyboard (supports `⇧` case toggle, `123` digits/symbols, backspace, clear, done)
//! 2. Password input (`InputMode::Text` + `.password(true)`): automatically masks characters with `*`
//! 3. Numeric input (`InputMode::Numeric`): click or press Enter to open large-key numeric keypad
//! 4. Supports both pointer/touch taps on the virtual keyboard and arrow-key/Enter encoder key selection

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
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const WIDTH: u32 = 420;
const HEIGHT: u32 = 540;

#[derive(Clone, Copy, Debug)]
enum Msg {
    ToggleTheme,
    SaveConfig,
}

struct InputState {
    dark_mode: bool,
    ssid: TextBuf<24>,
    password: TextBuf<24>,
    port: TextBuf<8>,
    status: String,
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

fn build_ui() -> impl Widget<InputState, Msg> {
    Column::new()
        .padding(Edges::all(14))
        .gap(Px(10))
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new()
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Label::new("输入框 + 软键盘示例")
                        .font(FontId::MEDIUM)
                        .text_token(ColorToken::Primary),
                    Button::new("换肤")
                        .padding(Edges::xy(10, 5))
                        .on_click(Msg::ToggleTheme),
                )),
            DynamicLabel::new(|s: &InputState| s.status.as_str())
                .bg(ColorToken::Surface)
                .border(1, ColorToken::Border)
                .radius(6)
                .padding(Edges::xy(10, 6)),
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(8))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("1. Wi-Fi 名称（正常全键盘 InputMode::Text）").text_token(ColorToken::TextMuted),
                    TextInput::new(|s: &InputState| &s.ssid, |s: &mut InputState| &mut s.ssid)
                        .mode(InputMode::Text)
                        .placeholder("点击弹出全键盘输入 SSID...")
                        .on_submit_state(|s| {
                            s.status = format!("SSID 已更新：{}", s.ssid.as_str());
                        }),
                    Label::new("2. Wi-Fi 密码（全键盘 + 掩码显示）").text_token(ColorToken::TextMuted),
                    TextInput::new(
                        |s: &InputState| &s.password,
                        |s: &mut InputState| &mut s.password,
                    )
                    .mode(InputMode::Text)
                    .password(true)
                    .placeholder("请输入密码...")
                    .on_submit_state(|s| {
                        s.status = format!("密码长度：{} 位", s.password.as_str().chars().count());
                    }),
                    Label::new("3. 服务端口 / PIN（纯数字键盘 InputMode::Numeric）").text_token(ColorToken::TextMuted),
                    TextInput::new(|s: &InputState| &s.port, |s: &mut InputState| &mut s.port)
                        .mode(InputMode::Numeric)
                        .placeholder("点击弹出纯数字键盘...")
                        .on_submit_state(|s| {
                            s.status = format!("端口已更新：{}", s.port.as_str());
                        }),
                )),
            Button::new("保存并查看当前配置")
                .focus_bg(ColorValue::overlay(Color::WHITE, 55))
                .on_click(Msg::SaveConfig),
        ))
}

struct InputDemoRunner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    app: App<Root, SimFont>,
    state: InputState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<InputState, Msg>> InputDemoRunner<Root> {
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
            Msg::SaveConfig => {
                self.state.status = format!(
                    "已保存 -> SSID:[{}] 密码:[{}位] 端口:[{}]",
                    self.state.ssid.as_str(),
                    self.state.password.as_str().chars().count(),
                    self.state.port.as_str(),
                );
                self.app.mark_dirty();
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

impl<Root: Widget<InputState, Msg>> ApplicationHandler for InputDemoRunner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI 输入框 + 悬浮软键盘示例 (1:1 物理像素)")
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
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed || event.repeat {
                    return;
                }
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let raw = match code {
                    KeyCode::Escape => Some(RawInput::Key {
                        code: DefaultKey::Back,
                        state: KeyState::Down,
                    }),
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
                    && let Some(msg) = self.app.handle_raw_input(&mut self.state, r, &self.mapper)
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

    let app = App::with_fonts(build_ui(), Theme::light(), load_font());
    let mut runner = InputDemoRunner {
        window: None,
        surface: None,
        app,
        state: InputState {
            dark_mode: false,
            ssid: TextBuf::from_str_truncated("EasyUI-AP"),
            password: TextBuf::new(),
            port: TextBuf::from_str_truncated("8080"),
            status: "点击任意输入框弹出对应软键盘（支持全键盘与纯数字）".to_string(),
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
