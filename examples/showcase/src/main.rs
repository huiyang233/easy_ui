//! Easy UI full widget gallery demo (`easy_ui_showcase`).
//!
//! Showcases all 11 core widgets at once (true 1:1 physical pixels + anti-aliased CJK text + alpha blending + floating dropdown + encoder edit mode):
//! - `Label` / `DynamicLabel`
//! - `Button` (focus overlay color + long press)
//! - `Switch` (smooth sliding knob: direct touch tap / encoder two-step edit mode)
//! - `Slider` (drag / encoder two-step edit mode stepping)
//! - `Checkbox` (anti-aliased checkbox)
//! - `Radio` (strongly typed radio group)
//! - `Select` (true top-layer floating dropdown without pushing down surrounding layout)
//! - `ListView` (zero-copy dynamic slice list)
//! - `Canvas` (freehand drawing pad + anti-aliased circles/lines/text)
//! - `Modal` (translucent backdrop confirmation dialog)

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

const WIDTH: u32 = 440;
const HEIGHT: u32 = 740;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PowerMode {
    Performance,
    Balanced,
    Eco,
}

#[derive(Clone, Copy, Debug)]
enum Msg {
    ToggleTheme,
    OpenModal,
    ConfirmModal,
    CancelModal,
    ToggleWifi(bool),
    SetBrightness(i32),
    ToggleAutoConnect(bool),
    ToggleLowPower(bool),
    SelectPowerMode(PowerMode),
    SelectLanguage(usize),
    SelectDevice(usize),
    ClearCanvas,
    CanvasStart(Point),
    CanvasMove(Point),
    CanvasEnd,
}

const LANGUAGES: &[&str] = &["简体中文", "English", "日本語", "Français"];
const DEVICES: &[&str] = &[
    "ESP32-S3 温湿度节点 (-45dBm)",
    "STM32H7 电机控制器 (-58dBm)",
    "nRF52840 低功耗手环 (-64dBm)",
    "RP2040 桌面小屏 (-71dBm)",
];

const TAB_LABELS: &[&str] = &["控制", "仪表", "关于"];

/// 8x8 monochrome bitmap icon (zero-copy, statically compiled into firmware)
const WIFI_ICON_MONO: [u8; 8] = [
    0b0011_1100,
    0b0100_0010,
    0b1001_1001,
    0b0010_0100,
    0b0000_0000,
    0b0001_1000,
    0b0001_1000,
    0b0000_0000,
];

struct ShowcaseState {
    dark_mode: bool,
    modal_open: bool,
    wifi_enabled: bool,
    brightness: i32,
    auto_connect: bool,
    low_power: bool,
    power_mode: PowerMode,
    language_idx: usize,
    active_tab: usize,
    toasts: ToastManager<4>,
    status: String,
    strokes: Vec<Vec<Point>>,
    drawing: bool,
}

impl ShowcaseState {
    fn devices(&self) -> &[&'static str] {
        DEVICES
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
            && let Ok(ttf) = TtfFont::from_bytes(&bytes, 15.0, 20.0)
        {
            return SimFont::Ttf(Box::new(ttf));
        }
    }
    SimFont::Fallback(BuiltinFont)
}

struct SketchPainter;

impl CanvasPaint<ShowcaseState> for SketchPainter {
    fn paint<R: Renderer>(
        &self,
        state: &ShowcaseState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        p.draw_text(
            Point::new(8, 6),
            "画板（鼠标拖拽手绘）",
            FontId::SMALL,
            Color::rgba(130, 140, 155, 200),
        )?;
        let sz = p.size();
        let rx = (sz.width as i32).saturating_sub(36);
        p.draw_circle(
            Point::new(rx, 44),
            16,
            Some(Color::rgb(59, 130, 246)),
            Some((2, p.theme().color(ColorToken::Surface))),
        )?;
        p.draw_line(
            Point::new(10, (sz.height as i32).saturating_sub(14)),
            Point::new(110, (sz.height as i32).saturating_sub(14)),
            3,
            Color::rgba(34, 197, 94, 210),
        )?;

        let ink = p.theme().color(ColorToken::Primary);
        for stroke in &state.strokes {
            if stroke.len() == 1
                && let Some(&pt) = stroke.first()
            {
                p.draw_circle(pt, 2, Some(ink), None)?;
            } else {
                p.draw_polyline(stroke, 3, ink)?;
            }
        }
        Ok(())
    }
}

fn map_canvas_pointer(pe: PointerEvent) -> Option<Msg> {
    match pe {
        PointerEvent::PressDown(pos) => Some(Msg::CanvasStart(pos)),
        PointerEvent::DragStart { current, .. } | PointerEvent::DragMove { current, .. } => {
            Some(Msg::CanvasMove(current))
        }
        PointerEvent::PressUp(_) | PointerEvent::DragEnd { .. } | PointerEvent::Cancel => {
            Some(Msg::CanvasEnd)
        }
        _ => None,
    }
}

const CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(8)
    .padding(Edges::all(10));

fn build_showcase_ui() -> impl Widget<ShowcaseState, Msg> {
    let icon_data = ImageData::from_mono(8, 8, &WIFI_ICON_MONO);
    let page = Column::new()
        .padding(Edges::all(12))
        .gap(Px(10))
        .cross_align(CrossAlign::Stretch)
        .overflow(Overflow::Auto(Axis::Vertical))
        .children((
            // Title and top-bar action buttons
            Row::new()
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Row::new().gap(Px(6)).cross_align(CrossAlign::Center).children((
                        Image::new(icon_data)
                            .size(Px(18), Px(18))
                            .tint(ColorToken::Primary),
                        Label::new("Easy UI 全组件画廊")
                            .font(FontId::MEDIUM)
                            .text_token(ColorToken::Primary),
                    )),
                    Row::new().gap(Px(6)).children((
                        Button::new("换肤")
                            .focus_bg(ColorValue::overlay(Color::WHITE, 55))
                            .on_click(Msg::ToggleTheme),
                        Button::new("弹窗")
                            .bg(ColorToken::Surface)
                            .text_token(ColorToken::Text)
                            .border(1, ColorToken::Border)
                            .focus_bg(ColorValue::overlay(Color::rgb(249, 115, 22), 55))
                            .on_click(Msg::OpenModal),
                    )),
                )),
            // Tabs bar
            Tabs::new(TAB_LABELS, |s: &ShowcaseState| s.active_tab).on_change_state(|s, idx| {
                s.active_tab = idx;
                let name = TAB_LABELS.get(idx).copied().unwrap_or("-");
                s.toasts.info(name);
            }),
            // Live status bar
            DynamicLabel::new(|s: &ShowcaseState| s.status.as_str())
                .bg(ColorToken::Surface)
                .border(1, ColorToken::Border)
                .radius(6)
                .padding(Edges::xy(10, 6)),
            // 1. Switch / Slider / ProgressBar / RingGauge dashboard card
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(8))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("开关 / 滑块 / 进度条 / 环形仪表盘").text_token(ColorToken::TextMuted),
                    Switch::new(|s: &ShowcaseState| s.wifi_enabled)
                        .label("启用 Wi-Fi 模块")
                        .on_toggle(Msg::ToggleWifi),
                    Slider::new(|s: &ShowcaseState| s.brightness, 0, 100)
                        .step(5)
                        .on_change(Msg::SetBrightness),
                    Divider::horizontal(),
                    Row::new()
                        .gap(Px(12))
                        .cross_align(CrossAlign::Center)
                        .children((
                            RingGauge::new(|s: &ShowcaseState| s.brightness.max(0) as u32, 100)
                                .size(Px(68), Px(68))
                                .thickness(7)
                                .label("亮度"),
                            Column::new()
                                .flex_grow(1)
                                .gap(Px(6))
                                .cross_align(CrossAlign::Stretch)
                                .children((
                                    Label::new("平滑进度条 (ProgressBar)")
                                        .text_token(ColorToken::TextMuted),
                                    ProgressBar::new(
                                        |s: &ShowcaseState| s.brightness.max(0) as u32,
                                        100,
                                    )
                                    .show_percent(true),
                                )),
                        )),
                )),
            // 2. Checkbox & Radio card
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(8))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("复选框 (Checkbox) 与 单选框 (Radio)").text_token(ColorToken::TextMuted),
                    Row::new().gap(Px(16)).children((
                        Checkbox::new("开机自动重连", |s: &ShowcaseState| s.auto_connect)
                            .on_toggle(Msg::ToggleAutoConnect),
                        Checkbox::new("低功耗休眠", |s: &ShowcaseState| s.low_power)
                            .on_toggle(Msg::ToggleLowPower),
                    )),
                    Row::new().gap(Px(16)).children((
                        Radio::new("性能", PowerMode::Performance, |s: &ShowcaseState| {
                            s.power_mode
                        })
                        .on_select(Msg::SelectPowerMode),
                        Radio::new("均衡", PowerMode::Balanced, |s: &ShowcaseState| {
                            s.power_mode
                        })
                        .on_select(Msg::SelectPowerMode),
                        Radio::new("节能", PowerMode::Eco, |s: &ShowcaseState| s.power_mode)
                            .on_select(Msg::SelectPowerMode),
                    )),
                )),
            // 3. Select floating dropdown card
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(8))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("悬浮下拉框 (Select，展开浮在最顶层)").text_token(ColorToken::TextMuted),
                    Select::new(LANGUAGES, |s: &ShowcaseState| s.language_idx)
                        .on_change(Msg::SelectLanguage),
                )),
            // 4. ListView dynamic list
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(6))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("动态列表 (ListView)").text_token(ColorToken::TextMuted),
                    ListView::new(ShowcaseState::devices, |item: &&'static str| *item)
                        .height(Length::Px(110))
                        .item_height(Px(28))
                        .item_gap(Px(4))
                        .on_select(Msg::SelectDevice),
                )),
            // 5. Canvas drawing pad
            Column::new()
                .style(CARD_STYLE)
                .gap(Px(6))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Row::new()
                        .main_align(MainAlign::SpaceBetween)
                        .cross_align(CrossAlign::Center)
                        .children((
                            Label::new("自由画板 (Canvas)").text_token(ColorToken::TextMuted),
                            Button::new("清空")
                                .padding(Edges::xy(8, 3))
                                .bg(ColorToken::Background)
                                .text_token(ColorToken::Text)
                                .border(1, ColorToken::Border)
                                .on_click(Msg::ClearCanvas),
                        )),
                    Canvas::new(SketchPainter)
                        .height(Length::Px(96))
                        .padding(Edges::all(4))
                        .on_pointer(map_canvas_pointer),
                )),
        ));

    // 6. Modal + ToastOverlay top-level wrappers
    let modal = Modal::new(page, |s: &ShowcaseState| s.modal_open)
        .title("恢复出厂设置")
        .message("确认要重置所有演示控件状态吗？")
        .confirm_text("确认重置")
        .cancel_text("取消")
        .backdrop(Color::BLACK, 130)
        .on_confirm(Msg::ConfirmModal)
        .on_cancel(Msg::CancelModal);

    ToastOverlay::new(modal, |s: &ShowcaseState| &s.toasts)
}

struct ShowcaseRunner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    app: App<Root, SimFont>,
    state: ShowcaseState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<ShowcaseState, Msg>> ShowcaseRunner<Root> {
    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::ToggleTheme => {
                self.state.dark_mode = !self.state.dark_mode;
                if self.state.dark_mode {
                    self.app.set_theme(Theme::dark());
                    self.state.status = "主题：暗色模式".to_string();
                    self.state.toasts.info("已切换到暗色主题");
                } else {
                    self.app.set_theme(Theme::light());
                    self.state.status = "主题：亮色模式".to_string();
                    self.state.toasts.info("已切换到亮色主题");
                }
            }
            Msg::OpenModal => {
                self.state.modal_open = true;
                self.app.mark_dirty();
            }
            Msg::ConfirmModal => {
                self.state.modal_open = false;
                self.state.wifi_enabled = true;
                self.state.brightness = 70;
                self.state.auto_connect = true;
                self.state.low_power = false;
                self.state.power_mode = PowerMode::Balanced;
                self.state.language_idx = 0;
                self.state.strokes.clear();
                self.state.status = "弹窗已确认：所有控件状态已重置".to_string();
                self.state.toasts.success("所有控件已重置");
                self.app.mark_dirty();
            }
            Msg::CancelModal => {
                self.state.modal_open = false;
                self.state.status = "弹窗已取消".to_string();
                self.app.mark_dirty();
            }
            Msg::ToggleWifi(v) => {
                self.state.wifi_enabled = v;
                self.state.status = if v { "Wi-Fi：已开启" } else { "Wi-Fi：已关闭" }.to_string();
                self.app.mark_dirty();
            }
            Msg::SetBrightness(v) => {
                self.state.brightness = v;
                self.state.status = format!("屏幕亮度：{v}%");
                self.app.mark_dirty();
            }
            Msg::ToggleAutoConnect(v) => {
                self.state.auto_connect = v;
                self.state.status = format!("自动重连：{}", if v { "勾选" } else { "取消" });
                self.app.mark_dirty();
            }
            Msg::ToggleLowPower(v) => {
                self.state.low_power = v;
                self.state.status = format!("低功耗休眠：{}", if v { "勾选" } else { "取消" });
                self.app.mark_dirty();
            }
            Msg::SelectPowerMode(mode) => {
                self.state.power_mode = mode;
                let name = match mode {
                    PowerMode::Performance => "性能模式",
                    PowerMode::Balanced => "均衡模式",
                    PowerMode::Eco => "节能模式",
                };
                self.state.status = format!("单选切换：{name}");
                self.app.mark_dirty();
            }
            Msg::SelectLanguage(idx) => {
                self.state.language_idx = idx;
                let lang = LANGUAGES.get(idx).copied().unwrap_or("-");
                self.state.status = format!("下拉框已选：{lang}");
                self.app.mark_dirty();
            }
            Msg::SelectDevice(idx) => {
                let dev = DEVICES.get(idx).copied().unwrap_or("-");
                self.state.status = format!("已选设备：{dev}");
                self.app.mark_dirty();
            }
            Msg::ClearCanvas => {
                self.state.strokes.clear();
                self.state.status = "画板已清空".to_string();
                self.app.mark_dirty();
            }
            Msg::CanvasStart(pt) => {
                self.state.drawing = true;
                self.state.strokes.push(vec![pt]);
                self.app.mark_dirty();
            }
            Msg::CanvasMove(pt) => {
                if self.state.drawing {
                    if let Some(last) = self.state.strokes.last_mut() {
                        last.push(pt);
                    }
                    self.app.mark_dirty();
                }
            }
            Msg::CanvasEnd => {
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

impl<Root: Widget<ShowcaseState, Msg>> ApplicationHandler for ShowcaseRunner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI 全组件画廊 (1:1 物理像素)")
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
                    MouseScrollDelta::LineDelta(_, y) => -(y * 28.0) as i32,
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
                let raw = match code {
                    KeyCode::Escape => {
                        if self.state.modal_open {
                            Some(RawInput::Key {
                                code: DefaultKey::Back,
                                state: KeyState::Down,
                            })
                        } else {
                            event_loop.exit();
                            None
                        }
                    }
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

    let app = App::with_fonts(build_showcase_ui(), Theme::light(), load_font());

    let mut runner = ShowcaseRunner {
        window: None,
        surface: None,
        app,
        state: ShowcaseState {
            dark_mode: false,
            modal_open: false,
            wifi_enabled: true,
            brightness: 70,
            auto_connect: true,
            low_power: false,
            power_mode: PowerMode::Balanced,
            language_idx: 0,
            active_tab: 0,
            toasts: ToastManager::new(ToastPolicy::Stack(2)),
            status: "全组件画廊就绪（支持统一 Color / 元组 children / 仪表盘 / Toast）".to_string(),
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
