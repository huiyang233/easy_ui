//! Easy UI full image mode demo (`easy_ui_image_demo`).
//!
//! Showcases 3 image loading modes plus multiline/ellipsis/marquee text layout:
//! 1. **Compile-time static `image!` macro** (0 RAM / 0 runtime decode CPU):
//!    - Anti-aliased gradient SVG icon (`size = (48, 48)`, automatic `Rgba8`)
//!    - Monochrome OLED SVG bitmap (`format = mono`, automatically tinted by light/dark theme)
//!    - Transparent gradient PNG (automatic `Rgba8`)
//!    - Compile-time scaled JPG converted to `RGB565` with rounded-corner clipping
//! 2. **Heapless runtime `decode_bmp` (`no_std` + fixed stack buffer, 0 alloc)**
//! 3. **Runtime dynamic `decode_image` / `decode_image_rgb565` (PNG / JPG) + zero-copy `DynamicImage` switching**
//! 4. **Enhanced text layout**: word wrapping (`Wrap`), overflow ellipsis (`Ellipsis`), and scrolling marquee (`Marquee`)

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use easy_ui_core::prelude::*;
use easy_ui_image::{OwnedImage, decode_bmp, decode_image, decode_image_rgb565, image};
use easy_ui_soft::Rgb32Framebuffer;
use easy_ui_ttf::TtfFont;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const WIDTH: u32 = 450;
const HEIGHT: u32 = 580;

// ===== 1. Compile-time statically baked assets (stored directly in Flash, 0 RAM, 0 decode overhead) =====
const STATIC_SVG_BADGE: ImageData<'static> = image!("assets/badge.svg", size = (48, 48));
const STATIC_SVG_WIFI_ALPHA8: ImageData<'static> =
    image!("assets/wifi.svg", format = alpha8, size = (48, 48));
const STATIC_PNG_GRADIENT: ImageData<'static> = image!("assets/gradient.png");
const STATIC_JPG_RGB565: ImageData<'static> =
    image!("assets/photo.jpg", format = rgb565, size = (48, 48));

// ===== 2. Simulated raw compressed byte streams from SD card / network (for runtime dynamic decoding demo) =====
const RAW_BMP_BYTES: &[u8] = include_bytes!("../assets/checker.bmp");
const RAW_PNG_BYTES: &[u8] = include_bytes!("../assets/gradient.png");
const RAW_JPG_BYTES: &[u8] = include_bytes!("../assets/photo.jpg");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DynamicSource {
    /// Pure `no_std`, zero-heap-allocation `decode_bmp` -> fixed stack array RGB565
    NoAllocBmp,
    /// Runtime dynamic PNG decoding -> `OwnedImage` (RGBA8)
    RuntimePng,
    /// Runtime dynamic JPG decoding -> `OwnedImage` (RGB565)
    RuntimeJpg,
}

#[derive(Clone, Copy, Debug)]
enum Msg {
    ToggleTheme,
    LoadDynamic(DynamicSource),
}

struct ImageDemoState {
    dark_mode: bool,
    source: DynamicSource,
    /// Zero-heap fixed-capacity BMP decode buffer (32x32 RGB565 = 2048 bytes)
    bmp_stack_buf: [u8; 32 * 32 * 2],
    bmp_ready: bool,
    /// Runtime dynamically decoded image (PNG / JPG)
    runtime_img: Option<OwnedImage>,
    info_text: String,
    toasts: ToastManager<4>,
}

impl ImageDemoState {
    fn new() -> Self {
        let mut s = Self {
            dark_mode: false,
            source: DynamicSource::NoAllocBmp,
            bmp_stack_buf: [0; 32 * 32 * 2],
            bmp_ready: false,
            runtime_img: None,
            info_text: String::new(),
            toasts: ToastManager::new(ToastPolicy::Replace),
        };
        s.load_source(DynamicSource::NoAllocBmp);
        s
    }

    fn load_source(&mut self, src: DynamicSource) {
        self.source = src;
        match src {
            DynamicSource::NoAllocBmp => {
                if let Some(bmp) = decode_bmp(RAW_BMP_BYTES)
                    && bmp.decode_rgb565_into(&mut self.bmp_stack_buf).is_some()
                {
                    self.bmp_ready = true;
                    self.info_text = format!(
                        "模式：no_std 零堆 BMP\n尺寸：{}×{} (RGB565)\n栈缓冲：{} 字节",
                        bmp.width(),
                        bmp.height(),
                        self.bmp_stack_buf.len()
                    );
                }
            }
            DynamicSource::RuntimePng => {
                if let Ok(img) = decode_image(RAW_PNG_BYTES) {
                    self.info_text = format!(
                        "模式：runtime 动态 PNG\n尺寸：{}×{} (RGBA8)\n堆缓冲：{} 字节",
                        img.width(),
                        img.height(),
                        img.as_image_data().pixels.len()
                    );
                    self.runtime_img = Some(img);
                }
            }
            DynamicSource::RuntimeJpg => {
                if let Ok(img) = decode_image_rgb565(RAW_JPG_BYTES) {
                    self.info_text = format!(
                        "模式：runtime 动态 JPG\n尺寸：{}×{} (RGB565)\n堆缓冲：{} 字节",
                        img.width(),
                        img.height(),
                        img.as_image_data().pixels.len()
                    );
                    self.runtime_img = Some(img);
                }
            }
        }
    }

    fn current_dynamic_image(&self) -> Option<ImageData<'_>> {
        match self.source {
            DynamicSource::NoAllocBmp => {
                if self.bmp_ready {
                    Some(ImageData::from_rgb565(32, 32, &self.bmp_stack_buf))
                } else {
                    None
                }
            }
            DynamicSource::RuntimePng | DynamicSource::RuntimeJpg => {
                self.runtime_img.as_ref().map(OwnedImage::as_image_data)
            }
        }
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
    .radius(10)
    .padding(Edges::all(12));

fn build_ui() -> impl Widget<ImageDemoState, Msg> {
    let page = Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            // Top bar
            Row::new()
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Label::new("Easy UI 图片全模式 + 文本排版")
                        .font(FontId::MEDIUM)
                        .text_token(ColorToken::Primary),
                    Button::new("换肤")
                        .padding(Edges::xy(10, 5))
                        .on_click(Msg::ToggleTheme),
                )),
            // Card 1: compile-time static `image!` macro (0 RAM, 0 decode CPU)
            Column::new()
                .style(CARD_STYLE)
                .gap(10.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("1. 编译期静态 image! 宏（SVG / Alpha8 / PNG / JPG）")
                        .text_token(ColorToken::TextMuted),
                    Row::new()
                        .main_align(MainAlign::SpaceBetween)
                        .cross_align(CrossAlign::Center)
                        .children((
                            Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                                Image::new(STATIC_SVG_BADGE).size(48.px(), 48.px()),
                                Label::new("SVG 渐变").text_token(ColorToken::TextMuted),
                            )),
                            Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                                Image::new(STATIC_SVG_WIFI_ALPHA8)
                                    .size(48.px(), 48.px())
                                    .tint(ColorToken::Primary),
                                Label::new("SVG 蒙版").text_token(ColorToken::TextMuted),
                            )),
                            Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                                Image::new(STATIC_PNG_GRADIENT).size(48.px(), 48.px()),
                                Label::new("PNG 透明").text_token(ColorToken::TextMuted),
                            )),
                            Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                                Image::new(STATIC_JPG_RGB565)
                                    .size(48.px(), 48.px())
                                    .radius(10),
                                Label::new("JPG 565").text_token(ColorToken::TextMuted),
                            )),
                        )),
                )),
            // Card 2: runtime dynamic decoding (`no_std` zero-heap BMP + runtime dynamic PNG/JPG)
            Column::new()
                .style(CARD_STYLE)
                .gap(10.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("2. 运行时动态解码（DynamicImage 零拷贝切换）")
                        .text_token(ColorToken::TextMuted),
                    Row::new().gap(8.px()).children((
                        Button::new("零堆 BMP")
                            .padding(Edges::xy(10, 5))
                            .on_click(Msg::LoadDynamic(DynamicSource::NoAllocBmp)),
                        Button::new("动态 PNG")
                            .padding(Edges::xy(10, 5))
                            .bg(ColorToken::Surface)
                            .text_token(ColorToken::Text)
                            .border(1, ColorToken::Border)
                            .on_click(Msg::LoadDynamic(DynamicSource::RuntimePng)),
                        Button::new("动态 JPG")
                            .padding(Edges::xy(10, 5))
                            .bg(ColorToken::Surface)
                            .text_token(ColorToken::Text)
                            .border(1, ColorToken::Border)
                            .on_click(Msg::LoadDynamic(DynamicSource::RuntimeJpg)),
                    )),
                    Row::new()
                        .gap(14.px())
                        .cross_align(CrossAlign::Center)
                        .children((
                            DynamicImage::new(ImageDemoState::current_dynamic_image)
                                .size(64.px(), 64.px())
                                .radius(10)
                                .bg(ColorToken::Background)
                                .border(1, ColorToken::Border)
                                .padding(Edges::all(4)),
                            DynamicLabel::new(|s: &ImageDemoState| s.info_text.as_str())
                                .flex_grow(1)
                                .wrap()
                                .line_spacing(4),
                        )),
                )),
            // Card 3: text overflow layout (`Wrap` / `Ellipsis` / `Marquee`)
            Column::new()
                .style(CARD_STYLE)
                .gap(8.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("3. 文本排版增强（Wrap / Ellipsis / Marquee）")
                        .text_token(ColorToken::TextMuted),
                    Label::new("【自动换行 Wrap】这是一段较长的嵌入式提示说明文本，超出容器宽度后会自动按字/空格折行显示，绝不会溢出裁剪。")
                        .wrap()
                        .line_spacing(3),
                    Divider::horizontal(),
                    Label::new("【省略号 Ellipsis】超长单行标题：ESP32-C6-SmartHome-5G-LivingRoom-Sensor-Node-01")
                        .ellipsis(),
                    Divider::horizontal(),
                    Label::new("【跑马灯 Marquee】欢迎使用 Easy UI 嵌入式框架 — 零拷贝、零 unsafe、脏矩形局部刷新、多后端支持！")
                        .marquee()
                        .marquee_speed(42)
                        .text_token(ColorToken::Primary),
                )),
        ));

    ToastOverlay::new(page, |s: &ImageDemoState| &s.toasts)
}

struct ImageDemoRunner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    app: App<Root, SimFont>,
    state: ImageDemoState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<ImageDemoState, Msg>> ImageDemoRunner<Root> {
    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::ToggleTheme => {
                self.state.dark_mode = !self.state.dark_mode;
                if self.state.dark_mode {
                    self.app.set_theme(Theme::dark());
                    self.state.toasts.info("已切换暗色主题（SVG单色自动变色）");
                } else {
                    self.app.set_theme(Theme::light());
                    self.state.toasts.info("已切换亮色主题");
                }
            }
            Msg::LoadDynamic(src) => {
                self.state.load_source(src);
                let tip = match src {
                    DynamicSource::NoAllocBmp => "已零堆解析 BMP 到栈缓冲",
                    DynamicSource::RuntimePng => "已运行时动态解码 PNG (RGBA8)",
                    DynamicSource::RuntimeJpg => "已运行时动态解码 JPG (RGB565)",
                };
                self.state.toasts.success(tip);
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

impl<Root: Widget<ImageDemoState, Msg>> ApplicationHandler for ImageDemoRunner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI 图片全模式 + 文本排版示例 (1:1 物理像素)")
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
                match code {
                    KeyCode::Escape => event_loop.exit(),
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

    let app = App::with_fonts(build_ui(), Theme::light(), load_font());
    let mut runner = ImageDemoRunner {
        window: None,
        surface: None,
        app,
        state: ImageDemoState::new(),
        mapper: DefaultInputMapper,
        cursor_pos: Point::ZERO,
        mouse_down: false,
        last_tick: Instant::now(),
    };

    if let Err(err) = event_loop.run_app(&mut runner) {
        eprintln!("Event loop error: {err}");
    }
}
