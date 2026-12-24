//! Interactive PC all-widgets QA testbed (`easy_ui_widget_testbed`).
//!
//! Run on desktop:
//!   `cargo run --release -p easy_ui_widget_testbed`
//!
//! Covers EVERY widget and core capability in `easy_ui_core` + `easy_ui_soft`:
//! - Page 1 (表单文本): `Label`, `MarqueeLabel`, `DynamicLabel`, `FormatLabel`, `Divider`,
//!   `Button` (click + long-press), `Switch`, `Checkbox`, `Radio`, `Select`, `Slider`,
//!   `SpinBox`, `Roller`, `TextInput` + `VirtualKeyboard` (ASCII & ZH labels).
//! - Page 2 (布局滚动): `Stack` (Z-layer + absolute anchors + top-down hit test), `Grid`,
//!   Horizontal `Row` scroll + inertial fling, Vertical `Column` scroll + inertial fling.
//! - Page 3 (图表图像): `ProgressBar`, `RingGauge`, `Spinner`, `Chart`, `Sparkline`,
//!   `Image` (`Mono`, `Alpha4`, `Alpha8`, `Rgb565`, `Rgba8`), `DynamicImage`, `Canvas` sketch pad.
//! - Page 4 (列表导航): `ListView` (100 virtual rows + `.empty_text()` toggle), `CustomListView`,
//!   `Tabs`, `TabView`, `Carousel` (infinite loop), nested `Router` (`NavStack`), `BottomNav`.
//! - Page 5 (测试清单): Live 24-item interactive QA checklist, `MonoPageFramebuffer` 1-bit OLED
//!   live preview, `TouchCalibration` self-check, `App::next_tick_in_ms()` sleep readout.
//! - Global Bar: Theme cycle (`Dark` / `Light` / `Mono OLED`), live `RotatedRenderer`
//!   (`0°` / `90°` / `180°` / `270°`), `PerfOverlay` toggle, `ToastOverlay`, `Modal`.

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use easy_ui_core::prelude::*;
use easy_ui_soft::{MonoPageFramebuffer, Rgb32Framebuffer};
use easy_ui_ttf::TtfFont;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// Square viewport so 0 / 90 / 180 / 270 degree `RotatedRenderer` fills the window 1:1.
const WIN_SIZE: u32 = 820;

const CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(8)
    .padding(Edges::all(10));

/// Card growing proportionally along its parent Flex main axis (`Row` or `Column`).
const CARD_GROW: Style = CARD_STYLE.flex(1);

/// Stable focus IDs demonstrating `WithFocusId` + `App::focus_by_id(...)`.
const FOCUS_SPINBOX: FocusId = FocusId::const_id(1);
const FOCUS_MODAL_BTN: FocusId = FocusId::const_id(2);
const FOCUS_VSCROLL_LAST: FocusId = FocusId::const_id(3);

const SELECT_OPTIONS: &[&str] = &["Balanced (均衡)", "Performance (性能)", "Eco (省电)", "Custom (自定义)"];
const ROLLER_MODES: &[&str] = &["OFF 关机", "AUTO 自动", "HEAT 制热", "COOL 制冷", "DRY 除湿", "FAN 送风"];
const SUB_TAB_LABELS: &[&str] = &["Carousel 轮播", "Router 路由", "Standalone Tabs"];

const QA_NAMES: [&str; 24] = [
    "Button 点击",
    "Button 长按",
    "Switch 开关",
    "Checkbox 复选",
    "Radio 单选",
    "Select 下拉",
    "Slider 滑块",
    "SpinBox 步进",
    "Roller 滚轮",
    "TextInput 键盘",
    "Stack 层叠命中",
    "Grid 网格",
    "Row 横向滚动",
    "Column 纵向滚动",
    "Progress/Ring",
    "Chart/Spark",
    "Image/DynImg",
    "Canvas 涂鸦",
    "ListView 列表",
    "CustomList 行绘",
    "Carousel 轮播",
    "Tabs/Router",
    "Toast/Modal",
    "Theme/Rotate",
];

/// Bit indices for the 24 interactive QA checks.
mod qa {
    pub const BTN_CLICK: u32 = 0;
    pub const BTN_LONG: u32 = 1;
    pub const SWITCH: u32 = 2;
    pub const CHECKBOX: u32 = 3;
    pub const RADIO: u32 = 4;
    pub const SELECT: u32 = 5;
    pub const SLIDER: u32 = 6;
    pub const SPINBOX: u32 = 7;
    pub const ROLLER: u32 = 8;
    pub const TEXT_INPUT: u32 = 9;
    pub const STACK: u32 = 10;
    pub const GRID: u32 = 11;
    pub const ROW_SCROLL: u32 = 12;
    pub const COL_SCROLL: u32 = 13;
    pub const GAUGE: u32 = 14;
    pub const CHART: u32 = 15;
    pub const IMAGE: u32 = 16;
    pub const CANVAS: u32 = 17;
    pub const LIST_VIEW: u32 = 18;
    pub const CUSTOM_LIST: u32 = 19;
    pub const CAROUSEL: u32 = 20;
    pub const TABS_ROUTER: u32 = 21;
    pub const TOAST_MODAL: u32 = 22;
    pub const THEME_ROT: u32 = 23;
}

/// 16x16 1-bit monochrome star icon (`Mono` format: 16 rows x 2 bytes = 32 B).
const ICON_MONO_16: [u8; 32] = [
    0x01, 0x80, 0x01, 0x80, 0x03, 0xC0, 0x03, 0xC0,
    0x7F, 0xFE, 0x3F, 0xFC, 0x1F, 0xF8, 0x0F, 0xF0,
    0x0F, 0xF0, 0x1F, 0xF8, 0x1D, 0xB8, 0x38, 0x1C,
    0x70, 0x0E, 0x60, 0x06, 0x00, 0x00, 0x00, 0x00,
];

/// Procedural zero-copy test textures covering all 5 `ImageFormat` variants.
struct TestAssets {
    alpha4: [u8; 16 * 16 / 2],
    alpha8: [u8; 16 * 16],
    rgb565: [u8; 16 * 16 * 2],
    rgba8: [u8; 16 * 16 * 4],
}

impl TestAssets {
    fn build() -> Self {
        let mut alpha4 = [0u8; 16 * 16 / 2];
        let mut alpha8 = [0u8; 16 * 16];
        let mut rgb565 = [0u8; 16 * 16 * 2];
        let mut rgba8 = [0u8; 16 * 16 * 4];

        for y in 0..16usize {
            for x in 0..16usize {
                let idx = y * 16 + x;
                let dx = (x as i32) * 2 - 15;
                let dy = (y as i32) * 2 - 15;
                let dist_sq = dx * dx + dy * dy;

                // Smooth anti-aliased disc for Alpha8 & Alpha4
                let cov = if dist_sq <= 100 {
                    255u8
                } else if dist_sq >= 225 {
                    0u8
                } else {
                    (((225 - dist_sq) * 255) / 125).clamp(0, 255) as u8
                };
                if let Some(slot) = alpha8.get_mut(idx) {
                    *slot = cov;
                }
                let q4 = (cov >> 4) & 0x0F;
                if let Some(slot) = alpha4.get_mut(idx / 2) {
                    if idx.is_multiple_of(2) {
                        *slot = (*slot & 0x0F) | (q4 << 4);
                    } else {
                        *slot = (*slot & 0xF0) | q4;
                    }
                }

                // Colorful RGB565 diagonal gradient
                let r = (x * 17) as u8;
                let g = (y * 17) as u8;
                let b = 220u8.saturating_sub(((x + y) * 6) as u8);
                let px565 = Rgb565::from_rgb8(r, g, b).0.to_be_bytes();
                if let Some(dst) = rgb565.get_mut(idx * 2..idx * 2 + 2) {
                    dst.copy_from_slice(&px565);
                }

                // Translucent RGBA8 ring badge
                let ring_a = if (64..=196).contains(&dist_sq) { 230u8 } else if dist_sq < 64 { 90u8 } else { 0u8 };
                if let Some(dst) = rgba8.get_mut(idx * 4..idx * 4 + 4) {
                    dst.copy_from_slice(&[34, 197, 94, ring_a]);
                }
            }
        }
        Self {
            alpha4,
            alpha8,
            rgb565,
            rgba8,
        }
    }

    fn mono_data(&self) -> ImageData<'static> {
        ImageData::from_mono(16, 16, &ICON_MONO_16)
    }
    fn alpha4_data(&self) -> ImageData<'_> {
        ImageData::from_alpha4(16, 16, &self.alpha4)
    }
    fn alpha8_data(&self) -> ImageData<'_> {
        ImageData::from_alpha8(16, 16, &self.alpha8)
    }
    fn rgb565_data(&self) -> ImageData<'_> {
        ImageData::from_rgb565(16, 16, &self.rgb565)
    }
    fn rgba8_data(&self) -> ImageData<'_> {
        ImageData::from_rgba8(16, 16, &self.rgba8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RadioOpt {
    Low,
    Med,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemeKind {
    Dark,
    Light,
    MonoOled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SubRoute {
    Root,
    Detail,
    Deep,
}

#[derive(Clone, Copy, Debug)]
struct WifiItem {
    ssid: &'static str,
    rssi: u8, // 1..=4 bars
    locked: bool,
}

const WIFI_ITEMS: &[WifiItem] = &[
    WifiItem { ssid: "EasyUI-Lab-5G", rssi: 4, locked: true },
    WifiItem { ssid: "STM32-Spark-AP", rssi: 4, locked: true },
    WifiItem { ssid: "ESP32C6-Mesh", rssi: 3, locked: true },
    WifiItem { ssid: "Factory-HMI-Net", rssi: 3, locked: false },
    WifiItem { ssid: "Guest-IoT", rssi: 2, locked: false },
    WifiItem { ssid: "Warehouse-Edge", rssi: 1, locked: true },
    WifiItem { ssid: "TestBench-07", rssi: 4, locked: true },
    WifiItem { ssid: "SensorNode-08", rssi: 2, locked: false },
];

#[derive(Clone, Copy, Debug)]
enum Msg {
    CycleTheme,
    CycleRotation,
    TogglePerfOverlay,
    TriggerToast(u8),
    OpenModal,
    ConfirmModal,
    CancelModal,
    ToggleModalAck(bool),
    JumpFocusSpinBox,
    JumpFocusVScrollEnd,
    ResetQa,
    MarkAllQa,
    ButtonClick,
    ButtonLongPress,
    ToggleSwitch(bool),
    ToggleCheck(bool),
    PickRadio(RadioOpt),
    PickSelect(usize),
    ChangeSlider(i32),
    ChangeSpinBox(i32),
    ChangeRoller(usize),
    SubmitText,
    SubmitPin,
    StackTopClick,
    StackBgClick,
    GridClick(u8),
    HorizontalCardClick(u8),
    VerticalCardClick(u8),
    StepProgress(i32),
    ToggleAutoWave,
    PushWaveSample,
    CycleDynamicImage,
    ClearCanvas,
    CanvasDown(Point),
    CanvasDrag(Point),
    CanvasUp,
    ToggleListEmpty,
    SelectListItem(usize),
    SelectCustomItem(usize),
    CarouselChange(usize),
    CarouselActivate(usize),
    SwitchSubTab(usize),
    StandaloneTabChange(usize),
    RouterPush(SubRoute),
    RouterPop,
    SwitchMainPage(usize),
    ToggleOledInvert,
}

struct TestState {
    // Global & QA tracking
    main_page: usize,
    theme_kind: ThemeKind,
    rotation: Rotation,
    perf_enabled: bool,
    modal_open: bool,
    modal_ack: bool,
    toasts: ToastManager<4>,
    qa_mask: u32,
    last_event_text: String,
    next_tick_ms: Option<u32>,
    tick_counter: u32,

    // Page 1: Forms & Text
    click_count: u32,
    long_press_count: u32,
    switch_on: bool,
    checked: bool,
    radio: RadioOpt,
    select_idx: usize,
    slider_val: i32,
    spin_temp_deci: i32,
    roller_idx: usize,
    name_buf: TextBuf<24>,
    pin_buf: TextBuf<12>,

    // Page 2: Layout & Scroll
    stack_hits_top: u32,
    stack_hits_bg: u32,
    grid_last: u8,
    hscroll_last: u8,
    vscroll_last: u8,

    // Page 3: Charts, Gauges, Images, Canvas
    progress_val: u32,
    auto_wave: bool,
    wave_phase: u32,
    chart_samples: [i32; 20],
    dyn_img_idx: usize,
    assets: TestAssets,
    strokes: Vec<Vec<Point>>,
    drawing: bool,

    // Page 4: Lists & Navigation
    list_empty: bool,
    list_items: Vec<String>,
    list_selected: Option<usize>,
    custom_selected: Option<usize>,
    sub_tab: usize,
    standalone_tab: usize,
    carousel_idx: usize,
    sub_nav: NavStack<SubRoute, 4>,

    // Page 5: Diagnostics
    oled_inverted: bool,
    cal_ok: bool,
}

impl TestState {
    fn new() -> Self {
        let mut list_items = Vec::with_capacity(100);
        for i in 0..100usize {
            list_items.push(format!("Virtual Row #{i:03}  [O(visible) 虚拟列表项]"));
        }
        // Run TouchCalibration self-check once at startup
        let cal = TouchCalibration::from_three_points(
            [Point::new(100, 100), Point::new(3900, 100), Point::new(100, 3900)],
            [Point::new(20, 20), Point::new(220, 20), Point::new(20, 300)],
        );
        let cal_ok = cal.is_some_and(|c| {
            let p = c.apply(Point::new(2000, 2000));
            (p.x - 120).abs() <= 1 && (p.y - 160).abs() <= 1
        });

        Self {
            main_page: 0,
            theme_kind: ThemeKind::Dark,
            rotation: Rotation::Deg0,
            perf_enabled: true,
            modal_open: false,
            modal_ack: true,
            toasts: ToastManager::new(ToastPolicy::Stack(3)),
            qa_mask: 0,
            last_event_text: "就绪：点击任意控件开始测试，第 5 页可查看 24 项实时通过率".to_string(),
            next_tick_ms: None,
            tick_counter: 0,

            click_count: 0,
            long_press_count: 0,
            switch_on: true,
            checked: true,
            radio: RadioOpt::Med,
            select_idx: 0,
            slider_val: 65,
            spin_temp_deci: 235,
            roller_idx: 1,
            name_buf: TextBuf::from_str_truncated("EasyUI"),
            pin_buf: TextBuf::from_str_truncated("1234"),

            stack_hits_top: 0,
            stack_hits_bg: 0,
            grid_last: 0,
            hscroll_last: 0,
            vscroll_last: 0,

            progress_val: 68,
            auto_wave: false,
            wave_phase: 0,
            chart_samples: [22, 30, 44, 38, 52, 68, 60, 74, 82, 70, 58, 64, 78, 88, 72, 62, 54, 66, 75, 80],
            dyn_img_idx: 0,
            assets: TestAssets::build(),
            strokes: Vec::new(),
            drawing: false,

            list_empty: false,
            list_items,
            list_selected: None,
            custom_selected: None,
            sub_tab: 0,
            standalone_tab: 0,
            carousel_idx: 0,
            sub_nav: NavStack::new(SubRoute::Root),

            oled_inverted: false,
            cal_ok,
        }
    }

    fn mark_qa(&mut self, bit: u32, detail: impl Into<String>) {
        if bit < 32 {
            self.qa_mask |= 1u32 << bit;
        }
        self.last_event_text = detail.into();
    }

    fn qa_passed_count(&self) -> u32 {
        (self.qa_mask & ((1u32 << 24) - 1)).count_ones()
    }

    fn push_wave_sample(&mut self) {
        self.wave_phase = self.wave_phase.wrapping_add(1);
        // Pure integer triangle + harmonic wave in [15, 95]
        let p = (self.wave_phase * 7) % 60;
        let tri = if p < 30 { p as i32 } else { (60 - p) as i32 };
        let val = 20 + tri * 2 + ((self.wave_phase % 5) as i32) * 3;
        self.chart_samples.rotate_left(1);
        if let Some(last) = self.chart_samples.last_mut() {
            *last = val.clamp(10, 98);
        }
    }

    fn visible_list(&self) -> &[String] {
        if self.list_empty {
            &[]
        } else {
            &self.list_items
        }
    }

    fn active_dynamic_image(&self) -> Option<ImageData<'_>> {
        Some(match self.dyn_img_idx % 5 {
            0 => self.assets.mono_data(),
            1 => self.assets.alpha4_data(),
            2 => self.assets.alpha8_data(),
            3 => self.assets.rgb565_data(),
            _ => self.assets.rgba8_data(),
        })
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
            Self::Fallback(b) => b.line_height(font),
        }
    }

    fn advance_x(&self, font: FontId, ch: char) -> Option<u16> {
        match self {
            Self::Ttf(f) => f.advance_x(font, ch),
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
            Self::Ttf(ttf) => ttf.with_glyph(font, ch, f),
            Self::Fallback(b) => b.with_glyph(font, ch, f),
        }
    }
}

fn load_font() -> SimFont {
    let candidates = [
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/SFNS.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = fs::read(path)
            && let Ok(ttf) = TtfFont::from_bytes(&bytes, 14.0, 18.0)
        {
            return SimFont::Ttf(Box::new(ttf));
        }
    }
    SimFont::Fallback(BuiltinFont)
}

/// Custom freehand sketch painter for `Canvas`.
struct SketchPainter;

impl CanvasPaint<TestState> for SketchPainter {
    fn paint<R: Renderer>(
        &self,
        state: &TestState,
        painter: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let sz = painter.size();
        // Subtle dot grid
        let dot_col = painter.theme().color(ColorToken::Border);
        let mut y = 16i32;
        while y < sz.height as i32 {
            let mut x = 16i32;
            while x < sz.width as i32 {
                painter.draw_pixel(Point::new(x, y), dot_col)?;
                x += 24;
            }
            y += 24;
        }
        if state.strokes.is_empty() {
            painter.draw_text(
                Point::new(12, 12),
                "在此按住鼠标拖拽自由涂鸦 (Canvas)",
                FontId::SMALL,
                painter.theme().color(ColorToken::TextMuted),
            )?;
        }
        let ink = painter.theme().color(ColorToken::Primary);
        for stroke in &state.strokes {
            if let Some(&first) = stroke.first() {
                painter.draw_circle(first, 2, Some(ink), None)?;
            }
            for seg in stroke.windows(2) {
                if let (Some(&a), Some(&b)) = (seg.first(), seg.get(1)) {
                    painter.draw_line(a, b, 3, ink)?;
                }
            }
        }
        Ok(())
    }
}

/// Live 1-bit `MonoPageFramebuffer` (128x64 SSD1306 layout) visual preview painter.
struct MonoOledPreviewPainter;

impl CanvasPaint<TestState> for MonoOledPreviewPainter {
    fn paint<R: Renderer>(
        &self,
        state: &TestState,
        painter: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        // Render real UI primitives into an actual 1024-byte SSD1306 MonoPageFramebuffer!
        let mut gddram = [0u8; 128 * 8];
        let mut oled = if state.oled_inverted {
            MonoPageFramebuffer::new_inverted(&mut gddram, 128, 64)
        } else {
            MonoPageFramebuffer::new(&mut gddram, 128, 64)
        };
        let _ = oled.fill_rect(Rect::new(0, 0, 128, 64), Color::BLACK);
        let _ = oled.draw_border(Rect::new(0, 0, 128, 64), 1, Color::WHITE);
        let _ = oled.draw_text(Point::new(6, 6), "SSD1306 128x64", FontId::SMALL, Color::WHITE);
        let bar_w = (state.progress_val.min(100) * 112) / 100;
        let _ = oled.draw_border(Rect::new(6, 22, 116, 12), 1, Color::WHITE);
        let _ = oled.fill_rect(Rect::new(8, 24, bar_w, 8), Color::WHITE);
        let mut buf = TextBuf::<20>::new();
        let _ = buf.push_str("QA: ");
        let _ = buf.push_u32(state.qa_passed_count());
        let _ = buf.push_str("/24  1KB");
        let _ = oled.draw_text(Point::new(6, 42), buf.as_str(), FontId::SMALL, Color::WHITE);
        let dirty_pages = oled.dirty_pages_mask().count_ones();

        // Magnify 2x onto the Canvas so every 1-bit OLED pixel & page is crystal clear
        let scale = 2i32;
        let ox = 8i32;
        let oy = 8i32;
        let bg_px = Color::rgb(12, 18, 28);
        let lit_px = Color::rgb(56, 220, 255);
        painter.fill_rect(Rect::new(ox - 2, oy - 2, 260, 132), bg_px)?;
        for page in 0..8usize {
            if let Some(slice) = oled.page_slice(page) {
                for (x, &byte) in slice.iter().enumerate() {
                    if byte == 0 {
                        continue;
                    }
                    for bit in 0..8usize {
                        if (byte & (1u8 << bit)) != 0 {
                            let py = (page * 8 + bit) as i32;
                            painter.fill_rect(
                                Rect::new(ox + (x as i32) * scale, oy + py * scale, scale as u32, scale as u32),
                                lit_px,
                            )?;
                        }
                    }
                }
            }
        }
        let mut info = TextBuf::<48>::new();
        let _ = info.push_str("MonoPageFramebuffer: 1024B | dirty pages: ");
        let _ = info.push_u32(dirty_pages);
        let _ = info.push_str("/8");
        painter.draw_text(
            Point::new(8, 146),
            info.as_str(),
            FontId::SMALL,
            painter.theme().color(ColorToken::TextMuted),
        )
    }
}

/// Live 24-item QA checklist grid painter for Page 5.
struct QaChecklistPainter;

impl CanvasPaint<TestState> for QaChecklistPainter {
    fn paint<R: Renderer>(
        &self,
        state: &TestState,
        painter: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let sz = painter.size();
        let cols = 3usize;
        let rows = 8usize;
        let col_w = (sz.width / cols as u32).max(1);
        let row_h = (sz.height / rows as u32).max(24);
        let ok_col = Color::rgb(34, 197, 94);
        let ok_bg = Color::rgba(34, 197, 94, 34);
        let todo_bg = painter.theme().color(ColorToken::Background);
        let border = painter.theme().color(ColorToken::Border);
        let muted = painter.theme().color(ColorToken::TextMuted);

        for (i, &name) in QA_NAMES.iter().enumerate() {
            let c = (i % cols) as i32;
            let r = (i / cols) as i32;
            let cell = Rect::new(
                c * (col_w as i32) + 3,
                r * (row_h as i32) + 3,
                col_w.saturating_sub(6),
                row_h.saturating_sub(6),
            );
            let passed = (state.qa_mask & (1u32 << i)) != 0;
            painter.draw_rounded_rect(
                cell,
                5,
                Some(if passed { ok_bg } else { todo_bg }),
                Some((1, if passed { ok_col } else { border })),
            )?;
            let mut label = TextBuf::<32>::new();
            let _ = label.push_str(if passed { "[OK] " } else { "[  ] " });
            let _ = label.push_str(name);
            painter.draw_text(
                Point::new(cell.left() + 8, cell.top() + ((cell.size.height.saturating_sub(14)) / 2) as i32),
                label.as_str(),
                FontId::SMALL,
                if passed { ok_col } else { muted },
            )?;
        }
        Ok(())
    }
}

/// Custom row painter for `CustomListView` (Wi-Fi SSID + lock tag + 4-bar signal meter).
struct WifiRowPainter;

impl ListItemPaint<WifiItem> for WifiRowPainter {
    fn paint_item<R: Renderer>(
        &self,
        item: &WifiItem,
        _index: usize,
        focused: bool,
        painter: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let sz = painter.size();
        let bg = if focused {
            painter.theme().color(ColorToken::Primary)
        } else {
            painter.theme().color(ColorToken::Background)
        };
        let fg = if focused {
            painter.theme().color(ColorToken::OnPrimary)
        } else {
            painter.theme().color(ColorToken::Text)
        };
        let muted = if focused {
            painter.theme().color(ColorToken::OnPrimary)
        } else {
            painter.theme().color(ColorToken::TextMuted)
        };

        painter.draw_rounded_rect(Rect::from_origin_size(Point::ZERO, sz), 5, Some(bg), None)?;
        painter.draw_text(Point::new(10, 6), item.ssid, FontId::SMALL, fg)?;
        painter.draw_text(
            Point::new(10, 22),
            if item.locked { "WPA2 Encrypted" } else { "Open Network" },
            FontId::SMALL,
            muted,
        )?;

        // 4-bar signal strength meter on right
        let base_x = (sz.width as i32).saturating_sub(36);
        let base_y = (sz.height as i32).saturating_sub(8);
        for b in 0..4u8 {
            let bh = u32::from(b + 1) * 5;
            let col = if b < item.rssi {
                if focused { fg } else { Color::rgb(34, 197, 94) }
            } else {
                painter.theme().color(ColorToken::Border)
            };
            painter.fill_rect(
                Rect::new(base_x + i32::from(b) * 7, base_y - bh as i32, 4, bh),
                col,
            )?;
        }
        Ok(())
    }
}

fn build_page_forms() -> impl Widget<TestState, Msg> {
    let left = Column::new()
        .flex(1)
        .gap(8.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            // Text & Zero-heap formatting showcase
            Column::new()
                .static_style(&CARD_STYLE)
                .gap(5.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("1. 文本与零堆格式化")
                        .text_token(ColorToken::Primary),
                    Label::new("MarqueeLabel 跑马灯测试：超长文本会自动在容器内停顿并平滑循环滚动显示 >>> Easy UI Embedded!")
                        .marquee()
                        .text_token(ColorToken::TextMuted),
                    DynamicLabel::new(|s: &TestState| s.last_event_text.as_str()).wrap(),
                    FormatLabel::<TestState, 48>::new(|s, b| {
                        let _ = b.push_str("FormatLabel: T=");
                        let _ = b.push_fixed(s.spin_temp_deci, 1);
                        let _ = b.push_str("C  Slider=");
                        let _ = b.push_i32(s.slider_val);
                        let _ = b.push_str("  0x");
                        let _ = b.push_hex_u32(s.qa_mask, true);
                    })
                    .wrap()
                    .text_token(ColorToken::Success),
                    Divider::horizontal(),
                )),
            // Button + Switch + Checkbox + Radio
            Column::new()
                .static_style(&CARD_STYLE)
                .gap(8.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("2. 按钮与开关 (Button/Switch/Check/Radio)")
                        .text_token(ColorToken::Primary),
                    Row::new().gap(8.px()).children((
                        Button::new("短按 / 长按测试")
                            .flex(1)
                            .focus_bg(ColorValue::overlay(Color::WHITE, 45))
                            .on_click(Msg::ButtonClick)
                            .on_long_press(Msg::ButtonLongPress),
                        Button::new("跳焦SpinBox")
                            .padding(Edges::xy(8, 4))
                            .bg(ColorToken::SurfaceAlt)
                            .text_token(ColorToken::Primary)
                            .on_click(Msg::JumpFocusSpinBox),
                        FormatLabel::<TestState, 24>::new(|s, b| {
                            let _ = b.push_str("点:");
                            let _ = b.push_u32(s.click_count);
                            let _ = b.push_str(" 长:");
                            let _ = b.push_u32(s.long_press_count);
                        })
                        .align_self(CrossAlign::Center),
                    )),
                    Row::new().gap(14.px()).cross_align(CrossAlign::Center).children((
                        Switch::new(|s: &TestState| s.switch_on)
                            .label("Wi-Fi 开关")
                            .on_toggle(Msg::ToggleSwitch),
                        Checkbox::new("自动重连", |s: &TestState| s.checked)
                            .on_toggle(Msg::ToggleCheck),
                    )),
                    Row::new().gap(12.px()).children((
                        Radio::new("低功耗", RadioOpt::Low, |s: &TestState| s.radio)
                            .on_select(Msg::PickRadio),
                        Radio::new("均衡", RadioOpt::Med, |s: &TestState| s.radio)
                            .on_select(Msg::PickRadio),
                        Radio::new("高性能", RadioOpt::High, |s: &TestState| s.radio)
                            .on_select(Msg::PickRadio),
                    )),
                )),
            // Floating Select
            Column::new()
                .static_style(&CARD_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("3. 顶层悬浮下拉框 (Select)").text_token(ColorToken::Primary),
                    Select::new(SELECT_OPTIONS, |s: &TestState| s.select_idx)
                        .placeholder("请选择电源模式...")
                        .on_change(Msg::PickSelect),
                )),
        ));

    let right = Column::new()
        .flex(1)
        .gap(8.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            // Slider + SpinBox
            Column::new()
                .static_style(&CARD_STYLE)
                .gap(8.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("4. 滑块与工业步进器 (Slider / SpinBox)")
                        .text_token(ColorToken::Primary),
                    Row::new().gap(8.px()).cross_align(CrossAlign::Center).children((
                        Slider::new(|s: &TestState| s.slider_val, 0, 100)
                            .flex(1)
                            .step(5)
                            .on_change(Msg::ChangeSlider),
                        FormatLabel::<TestState, 12>::new(|s, b| {
                            let _ = b.push_i32(s.slider_val);
                            let _ = b.push_str("%");
                        }),
                    )),
                    Label::new("SpinBox (已绑定 FocusId，可点击左栏“跳焦SpinBox”测试)")
                        .text_token(ColorToken::TextMuted),
                    SpinBox::new(|s: &TestState| s.spin_temp_deci, 150, 350)
                        .step(5)
                        .decimals(1)
                        .unit(" °C")
                        .height(34.px())
                        .on_change(Msg::ChangeSpinBox)
                        .with_focus_id(FOCUS_SPINBOX),
                )),
            // Roller wheel
            Column::new()
                .static_style(&CARD_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("5. 滚轮选择器 (Roller · 循环 / 拖拽)")
                        .text_token(ColorToken::Primary),
                    Roller::new(ROLLER_MODES, |s: &TestState| s.roller_idx)
                        .visible_rows(3)
                        .row_height(28.px())
                        .wrap_around(true)
                        .on_change(Msg::ChangeRoller),
                )),
            // TextInput + VirtualKeyboard (ZH + ASCII numeric)
            Column::new()
                .static_style(&CARD_STYLE)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("6. 输入框与软键盘 (TextInput / Keyboard)")
                        .text_token(ColorToken::Primary),
                    TextInput::new(
                        |s: &TestState| &s.name_buf,
                        |s: &mut TestState| &mut s.name_buf,
                    )
                    .placeholder("点击弹出中文标签全键盘...")
                    .keyboard_labels(&KeyboardLabels::ZH)
                    .on_submit(Msg::SubmitText),
                    TextInput::new(
                        |s: &TestState| &s.pin_buf,
                        |s: &mut TestState| &mut s.pin_buf,
                    )
                    .mode(InputMode::Numeric)
                    .password(true)
                    .placeholder("点击弹出 ASCII 数字密码键盘...")
                    .keyboard_labels(&KeyboardLabels::ASCII)
                    .on_submit(Msg::SubmitPin),
                )),
        ));

    Row::new()
        .padding(Edges::all(10))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((left, right))
}

fn build_page_layouts() -> impl Widget<TestState, Msg> {
    // 1. Stack Z-layer + top-down pointer hit-test
    let stack_card = Column::new()
        .static_style(&CARD_STYLE)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("1. Stack Z轴层叠容器 (点击背景层 vs 右上角徽章验证自顶向下命中)")
                .text_token(ColorToken::Primary),
            Stack::new()
                .height(94.px())
                .radius(8)
                .bg_gradient(
                    Color::rgb(30, 58, 138),
                    Color::rgb(88, 28, 135),
                    GradientDir::Horizontal,
                )
                .children((
                    Button::new("底层大按钮 (点空白处命中背景)")
                        .bg(Color::TRANSPARENT)
                        .text_color(Color::WHITE)
                        .on_click(Msg::StackBgClick),
                    Button::new("顶层角标 +1")
                        .absolute_anchored(Anchor::TopRight, 8, 8)
                        .size(106.px(), 30.px())
                        .bg(ColorToken::Danger)
                        .text_color(Color::WHITE)
                        .on_click(Msg::StackTopClick),
                    FormatLabel::<TestState, 36>::new(|s, b| {
                        let _ = b.push_str("顶层命中:");
                        let _ = b.push_u32(s.stack_hits_top);
                        let _ = b.push_str("  底层命中:");
                        let _ = b.push_u32(s.stack_hits_bg);
                    })
                    .absolute_anchored(Anchor::BottomLeft, 10, 8)
                    .text_color(Color::rgb(226, 232, 240)),
                )),
        ));

    // 2. Grid 3x2 interactive tiles
    let grid_card = Column::new()
        .static_style(&CARD_STYLE)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().main_align(MainAlign::SpaceBetween).children((
                Label::new("2. Grid 固定列网格 (3列 x 2行)").text_token(ColorToken::Primary),
                FormatLabel::<TestState, 24>::new(|s, b| {
                    let _ = b.push_str("最后点击: Tile #");
                    let _ = b.push_u32(u32::from(s.grid_last));
                })
                .text_token(ColorToken::TextMuted),
            )),
            Grid::new(3)
                .col_gap(8.px())
                .row_gap(8.px())
                .cell_height(36.px())
                .children((
                    Button::new("Tile 1").bg(Color::rgb(37, 99, 235)).on_click(Msg::GridClick(1)),
                    Button::new("Tile 2").bg(Color::rgb(16, 185, 129)).on_click(Msg::GridClick(2)),
                    Button::new("Tile 3").bg(Color::rgb(245, 158, 11)).on_click(Msg::GridClick(3)),
                    Button::new("Tile 4").bg(Color::rgb(139, 92, 246)).on_click(Msg::GridClick(4)),
                    Button::new("Tile 5").bg(Color::rgb(236, 72, 153)).on_click(Msg::GridClick(5)),
                    Button::new("Tile 6").bg(Color::rgb(6, 182, 212)).on_click(Msg::GridClick(6)),
                )),
        ));

    // 3. Horizontal Row Scroll + Inertial Fling
    let hscroll_card = Column::new()
        .static_style(&CARD_STYLE)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().main_align(MainAlign::SpaceBetween).children((
                Label::new("3. Row 横向滚动 + 惯性滑动 (按住左右快速甩动测试 Fling)")
                    .text_token(ColorToken::Primary),
                FormatLabel::<TestState, 20>::new(|s, b| {
                    let _ = b.push_str("选中卡片 #");
                    let _ = b.push_u32(u32::from(s.hscroll_last));
                })
                .text_token(ColorToken::TextMuted),
            )),
            Row::new()
                .height(66.px())
                .gap(8.px())
                .padding(Edges::all(4))
                .bg(ColorToken::Background)
                .radius(6)
                .overflow(Overflow::Auto(Axis::Horizontal))
                .children((
                    Button::new("Card 1").size(130.px(), 48.px()).on_click(Msg::HorizontalCardClick(1)),
                    Button::new("Card 2").size(130.px(), 48.px()).on_click(Msg::HorizontalCardClick(2)),
                    Button::new("Card 3").size(130.px(), 48.px()).on_click(Msg::HorizontalCardClick(3)),
                    Button::new("Card 4").size(130.px(), 48.px()).on_click(Msg::HorizontalCardClick(4)),
                    Button::new("Card 5").size(130.px(), 48.px()).on_click(Msg::HorizontalCardClick(5)),
                    Button::new("Card 6").size(130.px(), 48.px()).on_click(Msg::HorizontalCardClick(6)),
                    Button::new("Card 7").size(130.px(), 48.px()).on_click(Msg::HorizontalCardClick(7)),
                    Button::new("Card 8").size(130.px(), 48.px()).on_click(Msg::HorizontalCardClick(8)),
                )),
        ));

    // 4. Vertical Column Scroll + Inertial Fling
    let vscroll_card = Column::new()
        .static_style(&CARD_GROW)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().main_align(MainAlign::SpaceBetween).cross_align(CrossAlign::Center).children((
                Label::new("4. Column 纵向滚动 + 惯性滑动 (滚轮或上下甩动)")
                    .text_token(ColorToken::Primary),
                Row::new().gap(8.px()).cross_align(CrossAlign::Center).children((
                    Button::new("跳焦到底部 #08")
                        .padding(Edges::xy(8, 2))
                        .on_click(Msg::JumpFocusVScrollEnd),
                    FormatLabel::<TestState, 20>::new(|s, b| {
                        let _ = b.push_str("点击行 #");
                        let _ = b.push_u32(u32::from(s.vscroll_last));
                    })
                    .text_token(ColorToken::TextMuted),
                )),
            )),
            Column::new()
                .flex(1)
                .gap(6.px())
                .padding(Edges::all(6))
                .bg(ColorToken::Background)
                .radius(6)
                .overflow(Overflow::Auto(Axis::Vertical))
                .cross_align(CrossAlign::Stretch)
                .children((
                    Button::new("纵向滚动画板项目 #01").on_click(Msg::VerticalCardClick(1)),
                    Button::new("纵向滚动画板项目 #02").on_click(Msg::VerticalCardClick(2)),
                    Button::new("纵向滚动画板项目 #03").on_click(Msg::VerticalCardClick(3)),
                    Button::new("纵向滚动画板项目 #04").on_click(Msg::VerticalCardClick(4)),
                    Button::new("纵向滚动画板项目 #05").on_click(Msg::VerticalCardClick(5)),
                    Button::new("纵向滚动画板项目 #06").on_click(Msg::VerticalCardClick(6)),
                    Button::new("纵向滚动画板项目 #07").on_click(Msg::VerticalCardClick(7)),
                    Button::new("纵向滚动画板项目 #08 (FocusId 锚点)")
                        .on_click(Msg::VerticalCardClick(8))
                        .with_focus_id(FOCUS_VSCROLL_LAST),
                )),
        ));

    Column::new()
        .padding(Edges::all(10))
        .gap(8.px())
        .cross_align(CrossAlign::Stretch)
        .children((stack_card, grid_card, hscroll_card, vscroll_card))
}

fn build_page_visuals() -> impl Widget<TestState, Msg> {
    // Top row: Gauges + Spinner (left) | Chart + Sparkline (right)
    let gauges = Column::new()
        .static_style(&CARD_GROW)
        .gap(8.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("1. ProgressBar / RingGauge / Spinner").text_token(ColorToken::Primary),
            ProgressBar::new(|s: &TestState| s.progress_val, 100)
                .show_percent(true)
                .height(22.px()),
            Row::new().gap(12.px()).main_align(MainAlign::SpaceEvenly).cross_align(CrossAlign::Center).children((
                RingGauge::new(|s: &TestState| s.progress_val, 100)
                    .label("负载")
                    .size(86.px(), 86.px()),
                Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                    Spinner::new().size(42.px(), 42.px()),
                    Label::new("Spinner").text_token(ColorToken::TextMuted),
                )),
            )),
            Row::new().gap(8.px()).children((
                Button::new("-15%").flex(1).on_click(Msg::StepProgress(-15)),
                Button::new("+15%").flex(1).on_click(Msg::StepProgress(15)),
            )),
        ));

    let charts = Column::new()
        .static_style(&CARD_GROW)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().main_align(MainAlign::SpaceBetween).children((
                Label::new("2. Chart + Sparkline").text_token(ColorToken::Primary),
                Row::new().gap(6.px()).children((
                    Button::new("+采样").padding(Edges::xy(8, 3)).on_click(Msg::PushWaveSample),
                    Button::new("自动波形").padding(Edges::xy(8, 3)).on_click(Msg::ToggleAutoWave),
                )),
            )),
            Chart::new(|s: &TestState| &s.chart_samples)
                .range(0, 100)
                .show_dots(true)
                .height(102.px()),
            Sparkline::new(|s: &TestState| &s.chart_samples)
                .height(34.px()),
        ));

    // Bottom row: All 5 Image formats + DynamicImage (left) | Interactive Canvas (right)
    let images = Column::new()
        .static_style(&CARD_GROW)
        .gap(8.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("3. 全 5 种 Image 格式")
                .text_token(ColorToken::Primary),
            Row::new().gap(8.px()).main_align(MainAlign::SpaceEvenly).children((
                Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                    Image::new(ImageData::from_mono(16, 16, &ICON_MONO_16))
                        .size(40.px(), 40.px())
                        .tint(ColorToken::Warning),
                    Label::new("Mono").text_token(ColorToken::TextMuted),
                )),
                Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                    DynamicImage::new(|s: &TestState| Some(s.assets.alpha4_data()))
                        .size(40.px(), 40.px())
                        .tint(ColorToken::Primary),
                    Label::new("Alpha4").text_token(ColorToken::TextMuted),
                )),
                Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                    DynamicImage::new(|s: &TestState| Some(s.assets.alpha8_data()))
                        .size(40.px(), 40.px())
                        .tint(ColorToken::Danger),
                    Label::new("Alpha8").text_token(ColorToken::TextMuted),
                )),
                Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                    DynamicImage::new(|s: &TestState| Some(s.assets.rgb565_data()))
                        .size(40.px(), 40.px()),
                    Label::new("RGB565").text_token(ColorToken::TextMuted),
                )),
                Column::new().gap(4.px()).cross_align(CrossAlign::Center).children((
                    DynamicImage::new(|s: &TestState| Some(s.assets.rgba8_data()))
                        .size(40.px(), 40.px()),
                    Label::new("RGBA8").text_token(ColorToken::TextMuted),
                )),
            )),
            Divider::horizontal(),
            Row::new().gap(12.px()).cross_align(CrossAlign::Center).children((
                DynamicImage::new(|s: &TestState| s.active_dynamic_image())
                    .size(64.px(), 64.px())
                    .tint(ColorToken::Primary)
                    .bg(ColorToken::Background)
                    .border(1, ColorToken::Border)
                    .radius(6),
                Column::new().flex(1).gap(6.px()).cross_align(CrossAlign::Stretch).children((
                    Label::new("DynamicImage 动态切换测试"),
                    Button::new("切换格式 (5种轮换)")
                        .on_click(Msg::CycleDynamicImage),
                )),
            )),
        ));

    let canvas_card = Column::new()
        .static_style(&CARD_GROW)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().main_align(MainAlign::SpaceBetween).children((
                Label::new("4. Canvas 交互画板").text_token(ColorToken::Primary),
                Button::new("清空画板")
                    .padding(Edges::xy(10, 3))
                    .on_click(Msg::ClearCanvas),
            )),
            Canvas::new(SketchPainter)
                .flex(1)
                .bg(ColorToken::Background)
                .border(1, ColorToken::Border)
                .radius(6)
                .on_pointer(|ev| match ev {
                    PointerEvent::PressDown(p) => Some(Msg::CanvasDown(p)),
                    PointerEvent::DragStart { current, .. }
                    | PointerEvent::DragMove { current, .. } => Some(Msg::CanvasDrag(current)),
                    PointerEvent::PressUp(_)
                    | PointerEvent::DragEnd { .. }
                    | PointerEvent::Cancel => Some(Msg::CanvasUp),
                    _ => None,
                }),
        ));

    Column::new()
        .padding(Edges::all(10))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().gap(10.px()).height(215.px()).cross_align(CrossAlign::Stretch).children((gauges, charts)),
            Row::new().gap(10.px()).flex(1).cross_align(CrossAlign::Stretch).children((images, canvas_card)),
        ))
}

fn build_page_lists_nav() -> impl Widget<TestState, Msg> {
    // Top row: ListView (100 items + empty toggle) | CustomListView (Wi-Fi painter)
    let list_col = Column::new()
        .static_style(&CARD_GROW)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().main_align(MainAlign::SpaceBetween).children((
                Label::new("1. ListView (100项 · 确认后翻动)").text_token(ColorToken::Primary),
                Button::new("切空/恢复")
                    .padding(Edges::xy(8, 3))
                    .on_click(Msg::ToggleListEmpty),
            )),
            ListView::new(|s: &TestState| s.visible_list(), |item: &String| item.as_str())
                .empty_text("列表已清空 (.empty_text 生效)")
                .item_height(26.px())
                .confirm_to_scroll(true)
                .flex(1)
                .on_select(Msg::SelectListItem),
        ));

    let custom_col = Column::new()
        .static_style(&CARD_GROW)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("2. CustomListView (信号格行绘)").text_token(ColorToken::Primary),
            CustomListView::new(|_: &TestState| WIFI_ITEMS, WifiRowPainter)
                .item_height(42.px())
                .flex(1)
                .on_select(Msg::SelectCustomItem),
        ));

    // Bottom: TabView hosting Carousel | nested Router | standalone Tabs
    let carousel_tab = Column::new()
        .padding(Edges::all(8))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("拖拽左右切换或点击居中卡片 (Carousel 无限循环)")
                .text_token(ColorToken::TextMuted),
            Carousel::new()
                .card_size(180.px(), 108.px())
                .slot_step(160.px())
                .loop_scroll(true)
                .on_change(Msg::CarouselChange)
                .on_activate(Msg::CarouselActivate)
                .children((
                    Column::new()
                        .bg(Color::rgb(37, 99, 235))
                        .radius(10)
                        .main_align(MainAlign::Center)
                        .cross_align(CrossAlign::Center)
                        .children((Label::new("卡片 A · 仪表").text_color(Color::WHITE),)),
                    Column::new()
                        .bg(Color::rgb(16, 185, 129))
                        .radius(10)
                        .main_align(MainAlign::Center)
                        .cross_align(CrossAlign::Center)
                        .children((Label::new("卡片 B · 传感器").text_color(Color::WHITE),)),
                    Column::new()
                        .bg(Color::rgb(245, 158, 11))
                        .radius(10)
                        .main_align(MainAlign::Center)
                        .cross_align(CrossAlign::Center)
                        .children((Label::new("卡片 C · 音频").text_color(Color::WHITE),)),
                    Column::new()
                        .bg(Color::rgb(139, 92, 246))
                        .radius(10)
                        .main_align(MainAlign::Center)
                        .cross_align(CrossAlign::Center)
                        .children((Label::new("卡片 D · 设置").text_color(Color::WHITE),)),
                )),
        ));

    let router_tab = Router::with_depth(|s: &TestState| s.sub_nav.snapshot())
        .transition(PageTransition::SlideHorizontal)
        .page(
            SubRoute::Root,
            Column::new()
                .padding(Edges::all(12))
                .gap(8.px())
                .children((
                    Label::new("Router 第 1 层（Root）"),
                    Label::new("测试平滑 SlideHorizontal 转场与 NavStack 堆栈导航")
                        .text_token(ColorToken::TextMuted),
                    Button::new("Push -> 进入第 2 层 (Detail)")
                        .on_click(Msg::RouterPush(SubRoute::Detail)),
                )),
        )
        .page(
            SubRoute::Detail,
            Column::new()
                .padding(Edges::all(12))
                .gap(8.px())
                .children((
                    Label::new("Router 第 2 层（Detail）").text_token(ColorToken::Primary),
                    Row::new().gap(8.px()).children((
                        Button::new("<- Pop 返回").on_click(Msg::RouterPop),
                        Button::new("Push -> 第 3 层 (Deep)")
                            .on_click(Msg::RouterPush(SubRoute::Deep)),
                    )),
                )),
        )
        .page(
            SubRoute::Deep,
            Column::new()
                .padding(Edges::all(12))
                .gap(8.px())
                .children((
                    Label::new("Router 第 3 层（Deep）").text_token(ColorToken::Success),
                    Button::new("<- Pop 返回第 2 层").on_click(Msg::RouterPop),
                )),
        );

    let standalone_tabs_tab = Column::new()
        .padding(Edges::all(12))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("独立 Tabs 控件测试（可与自定义 Router/LazyRouter 自由搭配）"),
            Tabs::new(SUB_TAB_LABELS, |s: &TestState| s.standalone_tab)
                .on_change(Msg::StandaloneTabChange),
            FormatLabel::<TestState, 40>::new(|s, b| {
                let _ = b.push_str("Standalone Tabs 当前选中索引: ");
                let _ = b.push_u32(s.standalone_tab as u32);
            })
            .text_token(ColorToken::Primary),
        ));

    let nav_tabs = TabView::new(|s: &TestState| s.sub_tab)
        .flex(1)
        .on_change(Msg::SwitchSubTab)
        .tab("Carousel 轮播", carousel_tab)
        .tab("Router 页面路由", router_tab)
        .tab("独立 Tabs", standalone_tabs_tab);

    Column::new()
        .padding(Edges::all(10))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().gap(10.px()).height(260.px()).cross_align(CrossAlign::Stretch).children((list_col, custom_col)),
            nav_tabs,
        ))
}

fn build_page_qa() -> impl Widget<TestState, Msg> {
    let checklist_card = Column::new()
        .static_style(&CARD_GROW)
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new().main_align(MainAlign::SpaceBetween).children((
                FormatLabel::<TestState, 48>::new(|s, b| {
                    let _ = b.push_str("24 项组件交互测试清单 (已通过 ");
                    let _ = b.push_u32(s.qa_passed_count());
                    let _ = b.push_str("/24)");
                })
                .text_token(ColorToken::Primary),
                Row::new().gap(6.px()).children((
                    Button::new("全部标记通过").padding(Edges::xy(8, 3)).on_click(Msg::MarkAllQa),
                    Button::new("重置清单").padding(Edges::xy(8, 3)).on_click(Msg::ResetQa),
                )),
            )),
            Canvas::new(QaChecklistPainter).flex(1),
        ));

    let hw_sim_row = Row::new()
        .gap(10.px())
        .height(215.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Column::new()
                .static_style(&CARD_GROW)
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Row::new().main_align(MainAlign::SpaceBetween).children((
                        Label::new("MonoPageFramebuffer 实时 1-bit OLED 模拟")
                            .text_token(ColorToken::Primary),
                        Button::new("反色")
                            .padding(Edges::xy(8, 2))
                            .on_click(Msg::ToggleOledInvert),
                    )),
                    Canvas::new(MonoOledPreviewPainter).flex(1),
                )),
            Column::new()
                .style(CARD_STYLE)
                .width(290.px())
                .gap(6.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Label::new("低功耗调度与硬件自检").text_token(ColorToken::Primary),
                    FormatLabel::<TestState, 40>::new(|s, b| {
                        let _ = b.push_str("next_tick_in_ms: ");
                        match s.next_tick_ms {
                            None => {
                                let _ = b.push_str("None (DeepSleep)");
                            }
                            Some(ms) => {
                                let _ = b.push_u32(ms);
                                let _ = b.push_str(" ms");
                            }
                        }
                    })
                    .text_token(ColorToken::Success),
                    FormatLabel::<TestState, 40>::new(|s, b| {
                        let _ = b.push_str("TouchCalibration 3点仿射: ");
                        let _ = b.push_str(if s.cal_ok { "PASS" } else { "FAIL" });
                    }),
                    FormatLabel::<TestState, 40>::new(|s, b| {
                        let _ = b.push_str("RotatedRenderer 角度: ");
                        let deg = match s.rotation {
                            Rotation::Deg0 => 0u32,
                            Rotation::Deg90 => 90,
                            Rotation::Deg180 => 180,
                            Rotation::Deg270 => 270,
                        };
                        let _ = b.push_u32(deg);
                        let _ = b.push_str("°");
                    }),
                    Divider::horizontal(),
                    Label::new("Toast 级别测试:").text_token(ColorToken::TextMuted),
                    Row::new().gap(6.px()).children((
                        Button::new("Info").flex(1).padding(Edges::xy(4, 4)).on_click(Msg::TriggerToast(0)),
                        Button::new("OK").flex(1).padding(Edges::xy(4, 4)).bg(ColorToken::Success).on_click(Msg::TriggerToast(1)),
                        Button::new("Warn").flex(1).padding(Edges::xy(4, 4)).bg(ColorToken::Warning).on_click(Msg::TriggerToast(2)),
                        Button::new("Err").flex(1).padding(Edges::xy(4, 4)).bg(ColorToken::Danger).on_click(Msg::TriggerToast(3)),
                    )),
                )),
        ));

    Column::new()
        .padding(Edges::all(10))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((checklist_card, hw_sim_row))
}

fn build_testbed_ui() -> impl Widget<TestState, Msg> {
    let top_bar = Row::new()
        .padding(Edges::xy(10, 8))
        .gap(8.px())
        .bg(ColorToken::Surface)
        .border_bottom(1, ColorToken::Border)
        .cross_align(CrossAlign::Center)
        .children((
            Label::new("Easy UI 全组件测试台").font(FontId::MEDIUM).text_token(ColorToken::Primary),
            FormatLabel::<TestState, 36>::new(|s, b| {
                let _ = b.push_str("QA ");
                let _ = b.push_u32(s.qa_passed_count());
                let _ = b.push_str("/24");
            })
            .padding(Edges::xy(8, 3))
            .bg(ColorToken::Background)
            .border(1, ColorToken::Border)
            .radius(10),
            Container::empty().flex(1),
            Button::new("主题")
                .padding(Edges::xy(9, 4))
                .on_click(Msg::CycleTheme),
            Button::new("旋转90°")
                .padding(Edges::xy(9, 4))
                .on_click(Msg::CycleRotation),
            Button::new("FPS")
                .padding(Edges::xy(9, 4))
                .on_click(Msg::TogglePerfOverlay),
            Button::new("Toast")
                .padding(Edges::xy(9, 4))
                .on_click(Msg::TriggerToast(1)),
            Button::new("Modal")
                .padding(Edges::xy(9, 4))
                .bg(ColorToken::Danger)
                .on_click(Msg::OpenModal)
                .with_focus_id(FOCUS_MODAL_BTN),
        ));

    let pages = BottomNavView::new(|s: &TestState| s.main_page)
        .flex(1)
        .on_change(Msg::SwitchMainPage)
        .entry(BottomNavItem::new("1.表单文本"), build_page_forms())
        .entry(BottomNavItem::new("2.布局滚动"), build_page_layouts())
        .entry(BottomNavItem::new("3.图表图像"), build_page_visuals())
        .entry(BottomNavItem::new("4.列表导航"), build_page_lists_nav())
        .entry(BottomNavItem::new("5.测试清单").badge(true), build_page_qa());

    let main_shell = Column::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .cross_align(CrossAlign::Stretch)
        .children((top_bar, pages));

    let modal_body = Column::new()
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new()
                .gap(12.px())
                .cross_align(CrossAlign::Center)
                .children((
                    Image::new(ImageData::from_mono(16, 16, &ICON_MONO_16))
                        .size(40.px(), 40.px())
                        .tint(ColorToken::Primary)
                        .bg(ColorToken::Background)
                        .border(1, ColorToken::Border)
                        .radius(8)
                        .padding(Edges::all(8)),
                    Column::new()
                        .flex(1)
                        .gap(3.px())
                        .children((
                            Label::new("Modal 支持任意布局与组件").text_token(ColorToken::Text),
                            Label::new("图片 / 自动换行文本 / 表单控件均可直接嵌入")
                                .text_token(ColorToken::TextMuted),
                        )),
                )),
            Label::new("背景蒙层走 fill_rect_alpha 加速路径；点击确认或取消（或按 Esc）后，焦点会自动恢复到打开弹窗前的按钮。")
                .wrap()
                .text_token(ColorToken::TextMuted),
            Divider::horizontal(),
            Checkbox::new("弹窗内可交互控件：同时保留校验日志", |s: &TestState| s.modal_ack)
                .on_toggle(Msg::ToggleModalAck),
        ));

    let with_modal = Modal::new(main_shell, |s: &TestState| s.modal_open)
        .title("Modal 富布局弹窗与焦距恢复测试")
        .dialog_width(400.px())
        .body(modal_body)
        .confirm_text("确认通过")
        .cancel_text("取消")
        .on_confirm(Msg::ConfirmModal)
        .on_cancel(Msg::CancelModal);

    ToastOverlay::new(with_modal, |s: &TestState| &s.toasts)
}

struct TestbedRunner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    app: App<Root, SimFont>,
    state: TestState,
    mapper: DefaultInputMapper,
    cursor_phys: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<TestState, Msg>> TestbedRunner<Root> {
    fn logical_cursor(&self) -> Point {
        self.state
            .rotation
            .physical_to_logical(self.cursor_phys, Size::new(WIN_SIZE, WIN_SIZE))
    }

    fn apply_theme(&mut self) {
        let theme = match self.state.theme_kind {
            ThemeKind::Dark => Theme::dark(),
            ThemeKind::Light => Theme::light(),
            ThemeKind::MonoOled => Theme::mono(),
        };
        self.app.set_theme(theme);
    }

    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::CycleTheme => {
                self.state.theme_kind = match self.state.theme_kind {
                    ThemeKind::Dark => ThemeKind::Light,
                    ThemeKind::Light => ThemeKind::MonoOled,
                    ThemeKind::MonoOled => ThemeKind::Dark,
                };
                self.apply_theme();
                self.state.mark_qa(qa::THEME_ROT, format!("切换主题: {:?}", self.state.theme_kind));
                self.state.toasts.push("主题已切换", ToastLevel::Info, 1600);
            }
            Msg::CycleRotation => {
                self.state.rotation = match self.state.rotation {
                    Rotation::Deg0 => Rotation::Deg90,
                    Rotation::Deg90 => Rotation::Deg180,
                    Rotation::Deg180 => Rotation::Deg270,
                    Rotation::Deg270 => Rotation::Deg0,
                };
                self.state.mark_qa(qa::THEME_ROT, format!("RotatedRenderer 切换为 {:?}", self.state.rotation));
                self.app.mark_dirty();
            }
            Msg::TogglePerfOverlay => {
                self.state.perf_enabled = !self.state.perf_enabled;
                if self.state.perf_enabled {
                    self.app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));
                } else {
                    self.app.set_perf_overlay(PerfOverlayConfig {
                        enabled: false,
                        ..PerfOverlayConfig::default()
                    });
                }
            }
            Msg::TriggerToast(kind) => {
                let (lvl, text) = match kind {
                    0 => (ToastLevel::Info, "Toast Info: 信息提示测试"),
                    1 => (ToastLevel::Success, "Toast Success: 测试成功"),
                    2 => (ToastLevel::Warning, "Toast Warning: 低电量警告"),
                    _ => (ToastLevel::Error, "Toast Error: 传感器超时"),
                };
                self.state.toasts.push(text, lvl, 2200);
                self.state.mark_qa(qa::TOAST_MODAL, text);
            }
            Msg::OpenModal => {
                self.state.modal_open = true;
                self.state.mark_qa(qa::TOAST_MODAL, "Modal 弹窗已打开");
            }
            Msg::ConfirmModal => {
                self.state.modal_open = false;
                self.state.mark_qa(qa::TOAST_MODAL, "Modal 点击确认");
                self.state.toasts.push("Modal 已确认", ToastLevel::Success, 1600);
            }
            Msg::CancelModal => {
                self.state.modal_open = false;
                self.state.mark_qa(qa::TOAST_MODAL, "Modal 点击取消");
            }
            Msg::ToggleModalAck(v) => {
                self.state.modal_ack = v;
                self.state.mark_qa(qa::TOAST_MODAL, format!("Modal 内置 Checkbox = {v}"));
            }
            Msg::JumpFocusSpinBox => {
                self.app.focus_by_id(FOCUS_SPINBOX);
                self.state.last_event_text = "已通过 App::focus_by_id(FOCUS_SPINBOX) 程序聚焦 SpinBox".to_string();
                self.state.toasts.push("已程序聚焦 SpinBox", ToastLevel::Info, 1400);
            }
            Msg::JumpFocusVScrollEnd => {
                self.app.focus_by_id(FOCUS_VSCROLL_LAST);
                self.state.last_event_text = "已通过 focus_by_id 跳焦到滚动列表底部 #08 并自动滚动".to_string();
                self.state.toasts.push("已跳焦并自动滚至 #08", ToastLevel::Info, 1400);
            }
            Msg::ResetQa => {
                self.state.qa_mask = 0;
                self.state.last_event_text = "测试清单已重置".to_string();
            }
            Msg::MarkAllQa => {
                self.state.qa_mask = (1u32 << 24) - 1;
                self.state.last_event_text = "已全部标记 24/24 通过".to_string();
            }
            Msg::ButtonClick => {
                self.state.click_count = self.state.click_count.saturating_add(1);
                let n = self.state.click_count;
                self.state.mark_qa(qa::BTN_CLICK, format!("Button 短按第 {n} 次"));
            }
            Msg::ButtonLongPress => {
                self.state.long_press_count = self.state.long_press_count.saturating_add(1);
                let n = self.state.long_press_count;
                self.state.mark_qa(qa::BTN_LONG, format!("Button 长按触发第 {n} 次"));
                self.state.toasts.push("长按事件触发!", ToastLevel::Success, 1600);
            }
            Msg::ToggleSwitch(v) => {
                self.state.switch_on = v;
                self.state.mark_qa(qa::SWITCH, format!("Switch = {v}"));
            }
            Msg::ToggleCheck(v) => {
                self.state.checked = v;
                self.state.mark_qa(qa::CHECKBOX, format!("Checkbox = {v}"));
            }
            Msg::PickRadio(opt) => {
                self.state.radio = opt;
                self.state.mark_qa(qa::RADIO, format!("Radio = {opt:?}"));
            }
            Msg::PickSelect(idx) => {
                self.state.select_idx = idx;
                let name = SELECT_OPTIONS.get(idx).copied().unwrap_or("?");
                self.state.mark_qa(qa::SELECT, format!("Select = {name}"));
            }
            Msg::ChangeSlider(v) => {
                self.state.slider_val = v;
                self.state.mark_qa(qa::SLIDER, format!("Slider = {v}%"));
            }
            Msg::ChangeSpinBox(v) => {
                self.state.spin_temp_deci = v;
                self.state.mark_qa(qa::SPINBOX, format!("SpinBox = {}.{} °C", v / 10, (v % 10).abs()));
            }
            Msg::ChangeRoller(idx) => {
                self.state.roller_idx = idx;
                let name = ROLLER_MODES.get(idx).copied().unwrap_or("?");
                self.state.mark_qa(qa::ROLLER, format!("Roller = {name}"));
            }
            Msg::SubmitText => {
                let s = self.state.name_buf.as_str().to_string();
                self.state.mark_qa(qa::TEXT_INPUT, format!("TextInput 提交: \"{s}\""));
                self.state.toasts.push("文本输入已提交", ToastLevel::Success, 1600);
            }
            Msg::SubmitPin => {
                let len = self.state.pin_buf.len();
                self.state.mark_qa(qa::TEXT_INPUT, format!("数字密码提交 ({len} 位)"));
                self.state.toasts.push("PIN 已提交", ToastLevel::Info, 1600);
            }
            Msg::StackTopClick => {
                self.state.stack_hits_top = self.state.stack_hits_top.saturating_add(1);
                self.state.mark_qa(qa::STACK, "Stack 顶层角标命中 (拦截成功)");
            }
            Msg::StackBgClick => {
                self.state.stack_hits_bg = self.state.stack_hits_bg.saturating_add(1);
                self.state.mark_qa(qa::STACK, "Stack 底层背景按钮命中");
            }
            Msg::GridClick(n) => {
                self.state.grid_last = n;
                self.state.mark_qa(qa::GRID, format!("Grid Tile #{n} 点击"));
            }
            Msg::HorizontalCardClick(n) => {
                self.state.hscroll_last = n;
                self.state.mark_qa(qa::ROW_SCROLL, format!("横向 Row Card #{n} 点击"));
            }
            Msg::VerticalCardClick(n) => {
                self.state.vscroll_last = n;
                self.state.mark_qa(qa::COL_SCROLL, format!("纵向 Column Row #{n} 点击"));
            }
            Msg::StepProgress(delta) => {
                let next = (self.state.progress_val as i32).saturating_add(delta).clamp(0, 100) as u32;
                self.state.progress_val = next;
                self.state.mark_qa(qa::GAUGE, format!("ProgressBar/RingGauge = {next}%"));
            }
            Msg::ToggleAutoWave => {
                self.state.auto_wave = !self.state.auto_wave;
                let on = self.state.auto_wave;
                self.state.mark_qa(qa::CHART, format!("Chart 自动波形 = {on}"));
            }
            Msg::PushWaveSample => {
                self.state.push_wave_sample();
                self.state.mark_qa(qa::CHART, "Chart/Sparkline 推入新采样点");
            }
            Msg::CycleDynamicImage => {
                self.state.dyn_img_idx = (self.state.dyn_img_idx + 1) % 5;
                let fmt = match self.state.dyn_img_idx {
                    0 => "Mono",
                    1 => "Alpha4",
                    2 => "Alpha8",
                    3 => "RGB565",
                    _ => "RGBA8",
                };
                self.state.mark_qa(qa::IMAGE, format!("DynamicImage 切换 -> {fmt}"));
            }
            Msg::ClearCanvas => {
                self.state.strokes.clear();
                self.state.mark_qa(qa::CANVAS, "Canvas 画板已清空");
            }
            Msg::CanvasDown(p) => {
                self.state.drawing = true;
                self.state.strokes.push(vec![p]);
                self.state.mark_qa(qa::CANVAS, "Canvas 开始绘制");
            }
            Msg::CanvasDrag(p) => {
                if self.state.drawing
                    && let Some(last) = self.state.strokes.last_mut()
                {
                    last.push(p);
                }
            }
            Msg::CanvasUp => {
                self.state.drawing = false;
            }
            Msg::ToggleListEmpty => {
                self.state.list_empty = !self.state.list_empty;
                self.state.mark_qa(qa::LIST_VIEW, if self.state.list_empty { "ListView 切换为空态" } else { "ListView 恢复 100 项" });
            }
            Msg::SelectListItem(idx) => {
                self.state.list_selected = Some(idx);
                self.state.mark_qa(qa::LIST_VIEW, format!("ListView 选中第 #{idx:03} 行"));
            }
            Msg::SelectCustomItem(idx) => {
                self.state.custom_selected = Some(idx);
                let ssid = WIFI_ITEMS.get(idx).map_or("?", |w| w.ssid);
                self.state.mark_qa(qa::CUSTOM_LIST, format!("CustomListView 选中 {ssid}"));
            }
            Msg::CarouselChange(idx) => {
                self.state.carousel_idx = idx;
                self.state.mark_qa(qa::CAROUSEL, format!("Carousel 滑动到第 {} 张卡", idx + 1));
            }
            Msg::CarouselActivate(idx) => {
                self.state.carousel_idx = idx;
                self.state.mark_qa(qa::CAROUSEL, format!("Carousel 激活第 {} 张卡", idx + 1));
                self.state.toasts.push("Carousel 卡片已激活", ToastLevel::Success, 1400);
            }
            Msg::SwitchSubTab(idx) => {
                self.state.sub_tab = idx;
                self.state.mark_qa(qa::TABS_ROUTER, format!("TabView 切换到标签 {idx}"));
            }
            Msg::StandaloneTabChange(idx) => {
                self.state.standalone_tab = idx;
                self.state.mark_qa(qa::TABS_ROUTER, format!("独立 Tabs 切换到索引 {idx}"));
            }
            Msg::RouterPush(r) => {
                let _ = self.state.sub_nav.push(r);
                self.state.mark_qa(qa::TABS_ROUTER, format!("Router Push -> {r:?}"));
            }
            Msg::RouterPop => {
                let _ = self.state.sub_nav.pop();
                self.state.mark_qa(qa::TABS_ROUTER, "Router Pop 返回上一页");
            }
            Msg::SwitchMainPage(idx) => {
                self.state.main_page = idx;
            }
            Msg::ToggleOledInvert => {
                self.state.oled_inverted = !self.state.oled_inverted;
                self.app.mark_dirty();
            }
        }
        self.app.mark_dirty();
    }

    fn render_frame(&mut self) {
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let (Some(w), Some(h)) = (NonZeroU32::new(WIN_SIZE), NonZeroU32::new(WIN_SIZE)) else {
            return;
        };
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };

        let mut fb = Rgb32Framebuffer::new(&mut buffer, WIN_SIZE, WIN_SIZE);
        if self.state.rotation == Rotation::Deg0 {
            let Ok(()) = self.app.render(&self.state, &mut fb);
        } else {
            let mut rot_fb = RotatedRenderer::new(&mut fb, self.state.rotation);
            let Ok(()) = self.app.render(&self.state, &mut rot_fb);
        }
        let _ = buffer.present();
        self.state.next_tick_ms = self.app.next_tick_in_ms();
    }
}

impl<Root: Widget<TestState, Msg>> ApplicationHandler for TestbedRunner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI 全组件交互测试台 (PC Widget Testbed)")
            .with_inner_size(PhysicalSize::new(WIN_SIZE, WIN_SIZE))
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
                self.cursor_phys = Point::new(position.x as i32, position.y as i32);
                if self.mouse_down {
                    let pos = self.logical_cursor();
                    let res = self.app.handle_raw_input_result(
                        &mut self.state,
                        RawInput::Touch {
                            pos,
                            state: TouchState::Move,
                        },
                        &self.mapper,
                    );
                    if let EventResult::Emit(msg) = res {
                        self.handle_msg(msg);
                    }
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
                let pos = self.logical_cursor();
                let res = self.app.handle_raw_input_result(
                    &mut self.state,
                    RawInput::Touch {
                        pos,
                        state: touch_state,
                    },
                    &self.mapper,
                );
                if let EventResult::Emit(msg) = res {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -(y * 30.0) as i32,
                    MouseScrollDelta::PixelDelta(p) => -(p.y as i32),
                };
                if dy != 0 {
                    let res = self.app.handle_raw_input_result(
                        &mut self.state,
                        RawInput::Wheel { delta_y: dy },
                        &self.mapper,
                    );
                    if let EventResult::Emit(msg) = res {
                        self.handle_msg(msg);
                    } else if matches!(res, EventResult::Consumed) && self.state.main_page == 1 {
                        self.state.mark_qa(qa::COL_SCROLL, "滚轮触发 Column 滚动");
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                if event.repeat {
                    return;
                }
                let key_state = match event.state {
                    ElementState::Pressed => KeyState::Down,
                    ElementState::Released => KeyState::Up,
                };
                let raw = match code {
                    KeyCode::Escape => Some(RawInput::Key {
                        code: DefaultKey::Back,
                        state: key_state,
                    }),
                    KeyCode::ArrowUp | KeyCode::ArrowLeft => Some(RawInput::Key {
                        code: DefaultKey::Up,
                        state: key_state,
                    }),
                    KeyCode::ArrowDown | KeyCode::ArrowRight | KeyCode::Tab => {
                        Some(RawInput::Key {
                            code: DefaultKey::Down,
                            state: key_state,
                        })
                    }
                    KeyCode::Enter | KeyCode::Space => Some(RawInput::EncoderButton(key_state)),
                    _ => None,
                };
                if let Some(r) = raw
                    && let EventResult::Emit(msg) =
                        self.app.handle_raw_input_result(&mut self.state, r, &self.mapper)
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
            self.state.tick_counter = self.state.tick_counter.saturating_add(dt_ms);

            if self.state.auto_wave && self.state.tick_counter >= 180 {
                self.state.tick_counter = 0;
                self.state.push_wave_sample();
                self.app.mark_dirty();
            }

            if let Some(msg) = self.app.tick_gestures(&mut self.state, dt_ms) {
                self.handle_msg(msg);
            }
            let _ = self.app.tick(dt_ms);
            if self.state.toasts.tick(dt_ms) {
                self.app.mark_dirty();
            }
            self.state.next_tick_ms = self.app.next_tick_in_ms();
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

    let mut app = App::with_fonts(build_testbed_ui(), Theme::dark(), load_font());
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));

    let mut runner = TestbedRunner {
        window: None,
        surface: None,
        app,
        state: TestState::new(),
        mapper: DefaultInputMapper,
        cursor_phys: Point::ZERO,
        mouse_down: false,
        last_tick: Instant::now(),
    };

    if let Err(err) = event_loop.run_app(&mut runner) {
        eprintln!("Event loop error: {err}");
    }
}
