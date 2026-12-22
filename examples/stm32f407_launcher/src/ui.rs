//! Full-featured 240x240 `#![no_std]` Launcher UI for STM32F407ZGT6 (RT-Spark V1).
//!
//! Layout:
//! - Persistent 24px top taskbar (time, page tag, SD badge, live RW007 Wi-Fi icon + RSSI signal bars)
//! - Page router with smooth slide transitions:
//!   - `Home`: Large digital clock + date, press Confirm (`KEY_UP`) to enter Launcher
//!   - `Launcher`: Magnetic horizontal `Carousel` (Wi-Fi / Settings / Album)
//!   - `Wifi` & `WifiPassword`: Real RW007 power, scan, AP list, `TextInput` + built-in `VirtualKeyboard`, connect/disconnect
//!   - `Settings`: PWM brightness slider, Debug overlay toggle, corner selector (TL/TR/BL/BR), FPS/CPU/MEM toggles, theme
//!   - `Album`, `ImageViewer`, `TextViewer`: SDIO FAT32 file browser, BMP/JPG/PNG viewer, TXT viewer, unsupported format toast

extern crate alloc;

use alloc::boxed::Box;
use core::fmt::Write as _;

use easy_ui_core::impl_styled;
use easy_ui_core::prelude::*;
use easy_ui_core::render::{draw_text_with, measure_text_with};
use heapless::{String, Vec};

use crate::album_decoder::DecodedImage;
use crate::drivers::rw007::{ApInfo, MAX_SCAN_APS, rssi_to_bars};
use crate::drivers::sd_card::{FileKind, MAX_SD_FILES, SdFileEntry};

pub const SCREEN_WIDTH: u32 = 240;
pub const SCREEN_HEIGHT: u32 = 240;
pub const TASKBAR_HEIGHT: u32 = 24;

const CORNER_LABELS: &[&str] = &["TopLeft", "TopRight", "BottomLeft", "BottomRight"];

/// Active page in the Launcher router.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Launcher,
    Wifi,
    WifiPassword,
    Settings,
    Album,
    ImageViewer,
    TextViewer,
}

impl Page {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Home => "HOME",
            Self::Launcher => "APPS",
            Self::Wifi | Self::WifiPassword => "WIFI",
            Self::Settings => "SET",
            Self::Album => "ALBUM",
            Self::ImageViewer => "IMG",
            Self::TextViewer => "TXT",
        }
    }

    pub const fn depth(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Launcher => 1,
            Self::Wifi | Self::Settings | Self::Album => 2,
            Self::WifiPassword | Self::ImageViewer | Self::TextViewer => 3,
        }
    }
}

/// Live Wi-Fi connection state synced from the async `wifi_task`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WifiStatus {
    Off,
    Booting,
    Idle,
    Scanning,
    Connecting,
    Connected,
    Error,
}

/// Messages emitted by the UI to the Embassy platform runner in `main.rs`.
#[derive(Clone, Copy, Debug)]
pub enum Msg {
    OpenPage(Page),
    GoBack,
    ToggleTheme,
    SetBrightness(u8),
    UpdateDebugOverlay,
    WifiToggle(bool),
    WifiScan,
    WifiSelectAp(usize),
    WifiConnectWithPassword,
    WifiDisconnect,
    SdRefresh,
    OpenSdFile(usize),
}

/// Complete application state shared between UI widgets and Embassy async tasks.
pub struct LauncherState {
    pub page: Page,
    pub launcher_idx: usize,
    pub dark_mode: bool,

    // Clock (updated every second; starts at 2026-12-22 18:30:00)
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub weekday: u8, // 0=Sun..6=Sat
    pub hour: u8,
    pub minute: u8,
    pub second: u8,

    // Settings
    pub brightness: i32,
    pub debug_enabled: bool,
    pub debug_corner_idx: usize,
    pub debug_fps: bool,
    pub debug_cpu: bool,
    pub debug_mem: bool,

    // Wi-Fi (RW007)
    pub wifi_enabled: bool,
    pub wifi_status: WifiStatus,
    pub wifi_rssi: i16,
    pub wifi_connected_ssid: String<32>,
    pub wifi_aps: Vec<ApInfo, MAX_SCAN_APS>,
    pub wifi_selected_ap: usize,
    pub wifi_password: TextBuf<32>,

    // SD Card / Album
    pub sd_mounted: bool,
    pub sd_busy: bool,
    pub sd_files: Vec<SdFileEntry, MAX_SD_FILES>,
    pub sd_selected_file: usize,
    pub viewer_title: String<24>,
    pub viewer_image: Option<Box<DecodedImage>>,
    pub viewer_text: String<3072>,
    pub viewer_text_scroll: usize,

    pub toasts: ToastManager<4>,
}

impl LauncherState {
    pub fn new() -> Self {
        Self {
            page: Page::Home,
            launcher_idx: 0,
            dark_mode: true,

            year: 2026,
            month: 12,
            day: 22,
            weekday: 2, // Tue
            hour: 18,
            minute: 30,
            second: 0,

            brightness: 80,
            debug_enabled: true,
            debug_corner_idx: 3, // BottomRight
            debug_fps: true,
            debug_cpu: true,
            debug_mem: true,

            wifi_enabled: false,
            wifi_status: WifiStatus::Off,
            wifi_rssi: -100,
            wifi_connected_ssid: String::new(),
            wifi_aps: Vec::new(),
            wifi_selected_ap: 0,
            wifi_password: TextBuf::new(),

            sd_mounted: false,
            sd_busy: false,
            sd_files: Vec::new(),
            sd_selected_file: 0,
            viewer_title: String::new(),
            viewer_image: None,
            viewer_text: String::new(),
            viewer_text_scroll: 0,

            toasts: ToastManager::new(ToastPolicy::Replace),
        }
    }

    pub fn tick_one_second(&mut self) {
        self.second += 1;
        if self.second >= 60 {
            self.second = 0;
            self.minute += 1;
            if self.minute >= 60 {
                self.minute = 0;
                self.hour = (self.hour + 1) % 24;
                if self.hour == 0 {
                    self.weekday = (self.weekday + 1) % 7;
                    self.day += 1;
                    if self.day > 31 {
                        self.day = 1;
                        self.month = (self.month % 12) + 1;
                    }
                }
            }
        }
    }

    pub fn perf_overlay_config(&self) -> PerfOverlayConfig {
        let corner = match self.debug_corner_idx {
            0 => OverlayCorner::TopLeft,
            1 => OverlayCorner::TopRight,
            2 => OverlayCorner::BottomLeft,
            _ => OverlayCorner::BottomRight,
        };
        if !self.debug_enabled {
            return PerfOverlayConfig::none().corner(corner);
        }
        PerfOverlayConfig::all()
            .show_fps(self.debug_fps)
            .show_cpu(self.debug_cpu)
            .show_mem(self.debug_mem)
            .corner(corner)
    }

    pub fn route_with_depth(&self) -> (Page, usize) {
        (self.page, self.page.depth())
    }
}

const LAUNCHER_CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(12)
    .padding(Edges::all(10));

// ---------------------------------------------------------------------------
// Persistent Top Taskbar (24px)
// ---------------------------------------------------------------------------

struct TaskbarPainter;

impl CanvasPaint<LauncherState> for TaskbarPainter {
    fn paint<R: Renderer>(
        &self,
        state: &LauncherState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let sz = p.size();
        let bar_bg = Color::blend(
            p.theme().color(ColorToken::Background),
            p.theme().color(ColorToken::Surface),
            220,
        );
        p.clear(bar_bg)?;
        p.fill_rect(
            Rect::new(0, sz.height.saturating_sub(1) as i32, sz.width, 1),
            p.theme().color(ColorToken::Border),
        )?;

        // Left: HH:MM + page tag
        let mut time_buf: String<16> = String::new();
        let _ = write!(time_buf, "{:02}:{:02} {}", state.hour, state.minute, state.page.tag());
        p.draw_text(
            Point::new(6, 8),
            time_buf.as_str(),
            FontId::SMALL,
            p.theme().color(ColorToken::Text),
        )?;

        // Right: SD badge
        let sd_color = if state.sd_mounted {
            Color::rgb(34, 197, 94)
        } else {
            p.theme().color(ColorToken::TextMuted)
        };
        let sd_rect = Rect::new(sz.width as i32 - 80, 5, 22, 14);
        p.draw_rounded_rect(sd_rect, 3, None, Some((1, sd_color)))?;
        p.draw_text(
            Point::new(sd_rect.left() + 3, sd_rect.top() + 3),
            "SD",
            FontId::SMALL,
            sd_color,
        )?;

        // Right: Wi-Fi icon
        let wx = sz.width as i32 - 52;
        let wy = 5;
        let wifi_col = match state.wifi_status {
            WifiStatus::Connected => Color::rgb(34, 197, 94),
            WifiStatus::Scanning | WifiStatus::Connecting | WifiStatus::Booting => {
                Color::rgb(245, 158, 11)
            }
            WifiStatus::Idle => p.theme().color(ColorToken::Primary),
            WifiStatus::Off | WifiStatus::Error => p.theme().color(ColorToken::TextMuted),
        };
        p.fill_rect(Rect::new(wx + 2, wy + 1, 12, 2), wifi_col)?;
        p.fill_rect(Rect::new(wx + 4, wy + 5, 8, 2), wifi_col)?;
        p.fill_rect(Rect::new(wx + 6, wy + 9, 4, 2), wifi_col)?;
        p.fill_rect(Rect::new(wx + 7, wy + 12, 2, 2), wifi_col)?;
        if state.wifi_status == WifiStatus::Off {
            for k in 0..10 {
                p.fill_rect(Rect::new(wx + 3 + k, wy + 2 + k, 2, 1), Color::rgb(239, 68, 68))?;
            }
        }

        // Rightmost: 4-bar live RSSI signal strength when connected, or short status tag
        if state.wifi_status == WifiStatus::Connected {
            let bars = rssi_to_bars(state.wifi_rssi);
            let bar_x = sz.width as i32 - 28;
            let base_y = 19;
            let active_col = match bars {
                3..=4 => Color::rgb(34, 197, 94),
                2 => Color::rgb(245, 158, 11),
                _ => Color::rgb(239, 68, 68),
            };
            let dim_col = p.theme().color(ColorToken::Border);
            for i in 0..4u8 {
                let h = u32::from(i + 1) * 3;
                let bx = bar_x + i32::from(i) * 5;
                let by = base_y - h as i32;
                p.fill_rect(Rect::new(bx, by, 3, h), if i < bars { active_col } else { dim_col })?;
            }
        } else {
            let status_txt = match state.wifi_status {
                WifiStatus::Off => "OFF",
                WifiStatus::Booting => "..",
                WifiStatus::Scanning => "SCN",
                WifiStatus::Connecting => "CON",
                WifiStatus::Idle => "RDY",
                WifiStatus::Error => "ERR",
                WifiStatus::Connected => "",
            };
            p.draw_text(
                Point::new(sz.width as i32 - 30, 8),
                status_txt,
                FontId::SMALL,
                p.theme().color(ColorToken::TextMuted),
            )?;
        }
        Ok(())
    }
}

fn build_taskbar() -> impl Widget<LauncherState, Msg> {
    Canvas::new(TaskbarPainter)
        .size(SCREEN_WIDTH.px(), TASKBAR_HEIGHT.px())
        .border(0, ColorToken::Border)
        .radius(0)
}

// ---------------------------------------------------------------------------
// Page 0: Home Screen (Clock & Date)
// ---------------------------------------------------------------------------

struct HomeClockPainter;

impl CanvasPaint<LauncherState> for HomeClockPainter {
    fn paint<R: Renderer>(
        &self,
        state: &LauncherState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let sz = p.size();
        let fg = p.theme().color(ColorToken::Primary);
        let digits = [
            state.hour / 10,
            state.hour % 10,
            10, // colon
            state.minute / 10,
            state.minute % 10,
        ];
        let total_w = 4 * 22 + 10 + 4 * 6;
        let start_x = (sz.width as i32 - total_w) / 2 - 10;
        let top_y = 18;
        let mut cx = start_x;
        for &d in &digits {
            if d == 10 {
                if state.second % 2 == 0 {
                    p.fill_rect(Rect::new(cx + 3, top_y + 10, 4, 4), fg)?;
                    p.fill_rect(Rect::new(cx + 3, top_y + 22, 4, 4), fg)?;
                }
                cx += 16;
            } else {
                draw_big_digit(p, cx, top_y, d, fg)?;
                cx += 26;
            }
        }

        let mut sec_buf: String<8> = String::new();
        let _ = write!(sec_buf, ":{:02}", state.second);
        p.draw_text(
            Point::new(cx + 2, top_y + 26),
            sec_buf.as_str(),
            FontId::SMALL,
            p.theme().color(ColorToken::TextMuted),
        )?;

        let dow = match state.weekday % 7 {
            0 => "SUN",
            1 => "MON",
            2 => "TUE",
            3 => "WED",
            4 => "THU",
            5 => "FRI",
            _ => "SAT",
        };
        let mut date_buf: String<24> = String::new();
        let _ = write!(
            date_buf,
            "{:04}-{:02}-{:02}  {}",
            state.year, state.month, state.day, dow
        );
        let date_x = (sz.width as i32 - (date_buf.len() as i32 * 8)) / 2;
        p.draw_text(
            Point::new(date_x.max(6), top_y + 52),
            date_buf.as_str(),
            FontId::SMALL,
            p.theme().color(ColorToken::Text),
        )?;

        let mut info_buf: String<28> = String::new();
        if state.wifi_status == WifiStatus::Connected {
            let ssid_s = &state.wifi_connected_ssid.as_str()[..state.wifi_connected_ssid.len().min(10)];
            let _ = write!(info_buf, "WiFi:{} ({}dBm)", ssid_s, state.wifi_rssi);
        } else {
            let _ = write!(info_buf, "SD:{} files | WiFi:OFF", state.sd_files.len());
        }
        let info_x = (sz.width as i32 - (info_buf.len() as i32 * 8)) / 2;
        p.draw_text(
            Point::new(info_x.max(6), top_y + 74),
            info_buf.as_str(),
            FontId::SMALL,
            p.theme().color(ColorToken::TextMuted),
        )?;
        Ok(())
    }
}

fn draw_big_digit<R: Renderer>(
    p: &mut CanvasPainter<'_, R>,
    x: i32,
    y: i32,
    digit: u8,
    color: Color,
) -> Result<(), R::Error> {
    const SEG: [u8; 10] = [
        0b011_1111, 0b000_0110, 0b101_1011, 0b100_1111, 0b110_0110, 0b110_1101, 0b111_1101,
        0b000_0111, 0b111_1111, 0b110_1111,
    ];
    let m = SEG.get(usize::from(digit)).copied().unwrap_or(0);
    let t = 4u32;
    if (m & 0x01) != 0 {
        p.fill_rect(Rect::new(x + 3, y, 14, t), color)?;
    }
    if (m & 0x02) != 0 {
        p.fill_rect(Rect::new(x + 16, y + 3, t, 13), color)?;
    }
    if (m & 0x04) != 0 {
        p.fill_rect(Rect::new(x + 16, y + 20, t, 13), color)?;
    }
    if (m & 0x08) != 0 {
        p.fill_rect(Rect::new(x + 3, y + 32, 14, t), color)?;
    }
    if (m & 0x10) != 0 {
        p.fill_rect(Rect::new(x, y + 20, t, 13), color)?;
    }
    if (m & 0x20) != 0 {
        p.fill_rect(Rect::new(x, y + 3, t, 13), color)?;
    }
    if (m & 0x40) != 0 {
        p.fill_rect(Rect::new(x + 3, y + 16, 14, t), color)?;
    }
    Ok(())
}

fn build_home_page() -> impl Widget<LauncherState, Msg> {
    Column::new()
        .padding(Edges::all(10))
        .gap(8.px())
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            Canvas::new(HomeClockPainter)
                .size(220.px(), 126.px())
                .bg(ColorToken::Surface)
                .border(1, ColorToken::Border)
                .radius(12),
            Button::new("Enter Launcher [OK]")
                .bg(ColorToken::Primary)
                .text_color(Color::WHITE)
                .radius(10)
                .padding(Edges::xy(18, 9))
                .on_click(Msg::OpenPage(Page::Launcher)),
            Label::new("Press UP/OK to enter Apps")
                .font(FontId::SMALL)
                .text_token(ColorToken::TextMuted),
        ))
}

// ---------------------------------------------------------------------------
// Page 1: Horizontal Sliding Carousel Launcher
// ---------------------------------------------------------------------------

struct WifiIconPainter;
impl CanvasPaint<LauncherState> for WifiIconPainter {
    fn paint<R: Renderer>(
        &self,
        state: &LauncherState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let accent = if state.wifi_status == WifiStatus::Connected {
            Color::rgb(34, 197, 94)
        } else {
            Color::rgb(59, 130, 246)
        };
        p.clear(Color::rgba(accent.r, accent.g, accent.b, 38))?;
        p.fill_rect(Rect::new(10, 10, 24, 3), accent)?;
        p.fill_rect(Rect::new(14, 17, 16, 3), accent)?;
        p.fill_rect(Rect::new(18, 24, 8, 3), accent)?;
        p.fill_rect(Rect::new(20, 30, 4, 4), accent)?;
        Ok(())
    }
}

struct SettingsIconPainter;
impl CanvasPaint<LauncherState> for SettingsIconPainter {
    fn paint<R: Renderer>(
        &self,
        _state: &LauncherState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let accent = Color::rgb(245, 158, 11);
        p.clear(Color::rgba(accent.r, accent.g, accent.b, 38))?;
        for row in 0..3i32 {
            let ry = 11 + row * 10;
            p.fill_rect(Rect::new(8, ry + 1, 28, 2), accent)?;
            let knob_x = 12 + ((row * 9) % 20);
            p.fill_rect(Rect::new(knob_x, ry - 2, 6, 8), accent)?;
        }
        Ok(())
    }
}

struct AlbumIconPainter;
impl CanvasPaint<LauncherState> for AlbumIconPainter {
    fn paint<R: Renderer>(
        &self,
        state: &LauncherState,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let accent = if state.sd_mounted {
            Color::rgb(16, 185, 129)
        } else {
            Color::rgb(148, 163, 184)
        };
        p.clear(Color::rgba(accent.r, accent.g, accent.b, 38))?;
        p.draw_rounded_rect(Rect::new(8, 10, 28, 24), 3, None, Some((2, accent)))?;
        p.fill_rect(Rect::new(13, 15, 5, 5), accent)?;
        p.fill_rect(Rect::new(12, 26, 20, 4), accent)?;
        Ok(())
    }
}

fn build_launcher_page() -> impl Widget<LauncherState, Msg> {
    let card_wifi = Column::new()
        .style(LAUNCHER_CARD_STYLE)
        .gap(10.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center)
        .children((
            Canvas::new(WifiIconPainter)
                .size(48.px(), 48.px())
                .border(0, ColorToken::Border)
                .radius(12),
            Label::new("Wi-Fi").font(FontId::MEDIUM),
            DynamicLabel::new(|s: &LauncherState| match s.wifi_status {
                WifiStatus::Connected => "Connected",
                WifiStatus::Scanning => "Scanning...",
                WifiStatus::Connecting => "Joining...",
                WifiStatus::Idle => "RW007 Ready",
                WifiStatus::Booting => "Booting...",
                WifiStatus::Error => "Init Error",
                WifiStatus::Off => "Radio OFF",
            })
            .font(FontId::SMALL)
            .text_token(ColorToken::TextMuted),
        ));

    let card_settings = Column::new()
        .style(LAUNCHER_CARD_STYLE)
        .gap(10.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center)
        .children((
            Canvas::new(SettingsIconPainter)
                .size(48.px(), 48.px())
                .border(0, ColorToken::Border)
                .radius(12),
            Label::new("Settings").font(FontId::MEDIUM),
            Label::new("BL & Debug")
                .font(FontId::SMALL)
                .text_token(ColorToken::TextMuted),
        ));

    let card_album = Column::new()
        .style(LAUNCHER_CARD_STYLE)
        .gap(10.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center)
        .children((
            Canvas::new(AlbumIconPainter)
                .size(48.px(), 48.px())
                .border(0, ColorToken::Border)
                .radius(12),
            Label::new("Album").font(FontId::MEDIUM),
            DynamicLabel::new(|s: &LauncherState| {
                if s.sd_mounted {
                    "SD Ready"
                } else {
                    "Insert SD"
                }
            })
            .font(FontId::SMALL)
            .text_token(ColorToken::TextMuted),
        ));

    Column::new()
        .padding(Edges::xy(4, 6))
        .gap(4.px())
        .cross_align(CrossAlign::Center)
        .children((
            Carousel::new()
                .height(176.px())
                .card_size(144.px(), 150.px())
                .slot_step(138.px())
                .side_scale(740)
                .side_opacity(115)
                .direct_nav(true)
                .on_change_state(|s: &mut LauncherState, idx| s.launcher_idx = idx)
                .on_activate(|idx| match idx {
                    0 => Msg::OpenPage(Page::Wifi),
                    1 => Msg::OpenPage(Page::Settings),
                    _ => Msg::OpenPage(Page::Album),
                })
                .children((card_wifi, card_settings, card_album)),
            Label::new("< Slide > OK:Enter DN:Home")
                .font(FontId::SMALL)
                .text_token(ColorToken::TextMuted),
        ))
}

// ---------------------------------------------------------------------------
// Page 2: Wi-Fi (Real RW007 SPI2)
// ---------------------------------------------------------------------------

struct ApListWidget {
    style: Style,
}

impl ApListWidget {
    const fn new() -> Self {
        Self {
            style: Style::new(),
        }
    }
}

impl_styled!(ApListWidget, style);

impl Widget<LauncherState, Msg> for ApListWidget {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &LauncherState, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::new(available.width.min(224), 124)
    }

    fn focus_count(&self, state: &LauncherState) -> usize {
        state.wifi_aps.len()
    }

    fn render<R: Renderer>(
        &mut self,
        state: &LauncherState,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        ctx.renderer.draw_rounded_rect(
            rect,
            6,
            Some(ctx.theme.color(ColorToken::Surface)),
            Some((1, ctx.theme.color(ColorToken::Border))),
        )?;

        if state.wifi_aps.is_empty() {
            let msg = match state.wifi_status {
                WifiStatus::Off => "Turn Wi-Fi ON to scan",
                WifiStatus::Booting => "Initializing RW007...",
                WifiStatus::Scanning => "Scanning 2.4GHz APs...",
                _ => "No APs yet. Press Scan.",
            };
            draw_text_with(
                ctx.renderer,
                ctx.fonts,
                Point::new(rect.left() + 10, rect.top() + 54),
                msg,
                FontId::SMALL,
                ctx.theme.color(ColorToken::TextMuted),
            )?;
            return Ok(());
        }

        let row_h = 24i32;
        let visible_rows = (rect.size.height as i32 / row_h).max(1) as usize;
        let base_slot = ctx.focus_cursor;
        let local_focus = if ctx.focus.current() >= base_slot
            && ctx.focus.current() < base_slot + state.wifi_aps.len()
        {
            ctx.focus.current() - base_slot
        } else {
            state.wifi_selected_ap
        };
        let scroll = if local_focus >= visible_rows {
            local_focus + 1 - visible_rows
        } else {
            0
        };

        for (idx, ap) in state.wifi_aps.iter().enumerate() {
            let is_visible = idx >= scroll && idx < scroll + visible_rows;
            let slot = idx.saturating_sub(scroll);
            let ry = rect.top() + 4 + (slot as i32) * row_h;
            let row_rect = Rect::new(rect.left() + 4, ry, rect.size.width.saturating_sub(8), 22);
            let is_focused = ctx.next_focus_slot(if is_visible { row_rect } else { Rect::new(0, 0, 0, 0) });
            if !is_visible {
                continue;
            }

            let is_connected = state.wifi_status == WifiStatus::Connected
                && state.wifi_connected_ssid == ap.ssid;

            if is_focused {
                ctx.renderer.draw_rounded_rect(
                    row_rect,
                    4,
                    Some(ctx.theme.color(ColorToken::Primary)),
                    None,
                )?;
            } else if is_connected {
                ctx.renderer.draw_rounded_rect(
                    row_rect,
                    4,
                    None,
                    Some((1, Color::rgb(34, 197, 94))),
                )?;
            }

            let fg = if is_focused {
                Color::WHITE
            } else if is_connected {
                Color::rgb(34, 197, 94)
            } else {
                ctx.theme.color(ColorToken::Text)
            };

            let mut line: String<28> = String::new();
            let prefix = if is_connected {
                '+'
            } else if ap.is_open() {
                ' '
            } else {
                '*'
            };
            let ssid_trunc = &ap.ssid.as_str()[..ap.ssid.len().min(14)];
            let _ = write!(line, "{}{:<14} {:>4}", prefix, ssid_trunc, ap.rssi);
            draw_text_with(
                ctx.renderer,
                ctx.fonts,
                Point::new(row_rect.left() + 4, row_rect.top() + 7),
                line.as_str(),
                FontId::SMALL,
                fg,
            )?;
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut LauncherState,
        _rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> Option<Msg> {
        let count = state.wifi_aps.len();
        let base_slot = ctx.focus_cursor;
        ctx.focus_cursor = ctx.focus_cursor.saturating_add(count);

        if let UiEvent::Nav(NavEvent::Confirm) = event {
            let cur = ctx.focus.current();
            if cur >= base_slot && cur < base_slot + count {
                let idx = cur - base_slot;
                state.wifi_selected_ap = idx;
                ctx.changed = true;
                ctx.consume();
                return Some(Msg::WifiSelectAp(idx));
            }
        }
        None
    }
}

fn build_wifi_page() -> impl Widget<LauncherState, Msg> {
    Column::new()
        .padding(Edges::all(8))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new()
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Switch::new(|s: &LauncherState| s.wifi_enabled)
                        .label("WiFi")
                        .on_toggle(|v| Msg::WifiToggle(v)),
                    Row::new().gap(4.px()).children((
                        Button::new("Scan")
                            .bg(ColorToken::Primary)
                            .text_color(Color::WHITE)
                            .radius(5)
                            .padding(Edges::xy(8, 4))
                            .on_click(Msg::WifiScan),
                        Button::new("Disc")
                            .bg(ColorToken::Surface)
                            .border(1, ColorToken::Border)
                            .radius(5)
                            .padding(Edges::xy(6, 4))
                            .on_click(Msg::WifiDisconnect),
                    )),
                )),
            DynamicLabel::new(|s: &LauncherState| match s.wifi_status {
                WifiStatus::Off => "RW007 Powered OFF",
                WifiStatus::Booting => "Resetting RW007 SPI...",
                WifiStatus::Idle => "Ready - Press Scan",
                WifiStatus::Scanning => "Scanning nearby APs...",
                WifiStatus::Connecting => "Connecting to AP...",
                WifiStatus::Connected => "Connected! Live RSSI active",
                WifiStatus::Error => "RW007 SPI Error (retry ON)",
            })
            .font(FontId::SMALL)
            .text_token(ColorToken::TextMuted),
            ApListWidget::new(),
            Label::new("OK:Connect  DN:Back")
                .font(FontId::SMALL)
                .text_token(ColorToken::TextMuted),
        ))
}

fn build_wifi_password_page() -> impl Widget<LauncherState, Msg> {
    Column::new()
        .padding(Edges::all(10))
        .gap(8.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            DynamicLabel::new(|s: &LauncherState| {
                s.wifi_aps
                    .get(s.wifi_selected_ap)
                    .map(|ap| ap.ssid.as_str())
                    .unwrap_or("Wi-Fi Password")
            })
            .font(FontId::MEDIUM)
            .text_token(ColorToken::Primary),
            TextInput::new(
                |s: &LauncherState| &s.wifi_password,
                |s: &mut LauncherState| &mut s.wifi_password,
            )
            .mode(InputMode::Text)
            .keyboard_height(116.px())
            .placeholder("OK to open keyboard...")
            .on_submit(Msg::WifiConnectWithPassword),
            Button::new("Connect Wi-Fi")
                .bg(ColorToken::Primary)
                .text_color(Color::WHITE)
                .radius(8)
                .padding(Edges::xy(14, 8))
                .on_click(Msg::WifiConnectWithPassword),
            Label::new("OK:Edit/Join  DN:Back")
                .font(FontId::SMALL)
                .text_token(ColorToken::TextMuted),
        ))
}

// ---------------------------------------------------------------------------
// Page 3: Settings (PWM Brightness, Debug Overlay Corner & Metrics, Theme)
// ---------------------------------------------------------------------------

fn build_settings_page() -> impl Widget<LauncherState, Msg> {
    Column::new()
        .overflow(Overflow::Auto(Axis::Vertical))
        .padding(Edges::all(8))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("Brightness (PWM)")
                .font(FontId::SMALL)
                .text_token(ColorToken::Primary),
            Slider::new(|s: &LauncherState| s.brightness, 10, 100)
                .step(5)
                .on_change_state(|s: &mut LauncherState, v| s.brightness = v)
                .on_change(|v| Msg::SetBrightness(v as u8)),
            Divider::horizontal(),
            Label::new("Debug Overlay")
                .font(FontId::SMALL)
                .text_token(ColorToken::Primary),
            Switch::new(|s: &LauncherState| s.debug_enabled)
                .label("Enable Debug")
                .on_toggle_state(|s, v| s.debug_enabled = v)
                .on_toggle(|_| Msg::UpdateDebugOverlay),
            Select::new(CORNER_LABELS, |s: &LauncherState| s.debug_corner_idx)
                .on_change_state(|s, idx| s.debug_corner_idx = idx)
                .on_change(|_| Msg::UpdateDebugOverlay),
            Switch::new(|s: &LauncherState| s.debug_fps)
                .label("Show FPS")
                .on_toggle_state(|s, v| s.debug_fps = v)
                .on_toggle(|_| Msg::UpdateDebugOverlay),
            Switch::new(|s: &LauncherState| s.debug_cpu)
                .label("Show CPU")
                .on_toggle_state(|s, v| s.debug_cpu = v)
                .on_toggle(|_| Msg::UpdateDebugOverlay),
            Switch::new(|s: &LauncherState| s.debug_mem)
                .label("Show MEM")
                .on_toggle_state(|s, v| s.debug_mem = v)
                .on_toggle(|_| Msg::UpdateDebugOverlay),
            Divider::horizontal(),
            Switch::new(|s: &LauncherState| s.dark_mode)
                .label("Dark Theme")
                .on_toggle(|_| Msg::ToggleTheme),
        ))
}

// ---------------------------------------------------------------------------
// Page 4: Album (SDIO FAT32 File Browser + BMP/JPG/PNG/TXT Viewers)
// ---------------------------------------------------------------------------

struct SdFileListWidget {
    style: Style,
}

impl SdFileListWidget {
    const fn new() -> Self {
        Self {
            style: Style::new(),
        }
    }
}

impl_styled!(SdFileListWidget, style);

impl Widget<LauncherState, Msg> for SdFileListWidget {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &LauncherState, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::new(available.width.min(224), 148)
    }

    fn focus_count(&self, state: &LauncherState) -> usize {
        state.sd_files.len()
    }

    fn render<R: Renderer>(
        &mut self,
        state: &LauncherState,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        ctx.renderer.draw_rounded_rect(
            rect,
            6,
            Some(ctx.theme.color(ColorToken::Surface)),
            Some((1, ctx.theme.color(ColorToken::Border))),
        )?;

        if state.sd_busy {
            draw_text_with(
                ctx.renderer,
                ctx.fonts,
                Point::new(rect.left() + 18, rect.top() + 64),
                "Reading SD card...",
                FontId::SMALL,
                ctx.theme.color(ColorToken::Primary),
            )?;
            return Ok(());
        }

        if !state.sd_mounted {
            draw_text_with(
                ctx.renderer,
                ctx.fonts,
                Point::new(rect.left() + 12, rect.top() + 64),
                "No SD card. Press Reload.",
                FontId::SMALL,
                ctx.theme.color(ColorToken::TextMuted),
            )?;
            return Ok(());
        }

        if state.sd_files.is_empty() {
            draw_text_with(
                ctx.renderer,
                ctx.fonts,
                Point::new(rect.left() + 24, rect.top() + 64),
                "SD root dir is empty",
                FontId::SMALL,
                ctx.theme.color(ColorToken::TextMuted),
            )?;
            return Ok(());
        }

        let row_h = 24i32;
        let visible_rows = (rect.size.height as i32 / row_h).max(1) as usize;
        let base_slot = ctx.focus_cursor;
        let local_focus = if ctx.focus.current() >= base_slot
            && ctx.focus.current() < base_slot + state.sd_files.len()
        {
            ctx.focus.current() - base_slot
        } else {
            state.sd_selected_file
        };
        let scroll = if local_focus >= visible_rows {
            local_focus + 1 - visible_rows
        } else {
            0
        };

        for (idx, file) in state.sd_files.iter().enumerate() {
            let is_visible = idx >= scroll && idx < scroll + visible_rows;
            let slot = idx.saturating_sub(scroll);
            let ry = rect.top() + 4 + (slot as i32) * row_h;
            let row_rect = Rect::new(rect.left() + 4, ry, rect.size.width.saturating_sub(8), 22);
            let is_focused = ctx.next_focus_slot(if is_visible { row_rect } else { Rect::new(0, 0, 0, 0) });
            if !is_visible {
                continue;
            }

            if is_focused {
                ctx.renderer.draw_rounded_rect(
                    row_rect,
                    4,
                    Some(ctx.theme.color(ColorToken::Primary)),
                    None,
                )?;
            }

            let badge_col = match file.kind {
                FileKind::Bmp | FileKind::Jpg | FileKind::Png => Color::rgb(16, 185, 129),
                FileKind::Text => Color::rgb(59, 130, 246),
                FileKind::Unsupported => Color::rgb(148, 163, 184),
            };

            let tag_rect = Rect::new(row_rect.left() + 3, row_rect.top() + 4, 28, 14);
            ctx.renderer.draw_rounded_rect(
                tag_rect,
                3,
                Some(if is_focused { Color::rgba(255, 255, 255, 50) } else { badge_col }),
                None,
            )?;
            draw_text_with(
                ctx.renderer,
                ctx.fonts,
                Point::new(tag_rect.left() + 2, tag_rect.top() + 3),
                file.kind.tag(),
                FontId::SMALL,
                Color::WHITE,
            )?;

            let fg = if is_focused {
                Color::WHITE
            } else {
                ctx.theme.color(ColorToken::Text)
            };

            let mut line: String<24> = String::new();
            let name_trunc = &file.name.as_str()[..file.name.len().min(13)];
            let kb = (file.size + 1023) / 1024;
            let _ = write!(line, "{:<13} {:>3}K", name_trunc, kb.min(999));
            draw_text_with(
                ctx.renderer,
                ctx.fonts,
                Point::new(row_rect.left() + 35, row_rect.top() + 7),
                line.as_str(),
                FontId::SMALL,
                fg,
            )?;
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut LauncherState,
        _rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> Option<Msg> {
        let count = state.sd_files.len();
        let base_slot = ctx.focus_cursor;
        ctx.focus_cursor = ctx.focus_cursor.saturating_add(count);

        if let UiEvent::Nav(NavEvent::Confirm) = event {
            let cur = ctx.focus.current();
            if cur >= base_slot && cur < base_slot + count {
                let idx = cur - base_slot;
                state.sd_selected_file = idx;
                ctx.changed = true;
                ctx.consume();
                return Some(Msg::OpenSdFile(idx));
            }
        }
        None
    }
}

fn build_album_page() -> impl Widget<LauncherState, Msg> {
    Column::new()
        .padding(Edges::all(8))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new()
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Label::new("SD Card Files")
                        .font(FontId::SMALL)
                        .text_token(ColorToken::Primary),
                    Button::new("Reload")
                        .bg(ColorToken::Surface)
                        .border(1, ColorToken::Border)
                        .radius(5)
                        .padding(Edges::xy(8, 3))
                        .on_click(Msg::SdRefresh),
                )),
            SdFileListWidget::new(),
            Label::new("BMP/JPG/PNG/TXT  OK:Open")
                .font(FontId::SMALL)
                .text_token(ColorToken::TextMuted),
        ))
}

struct ImageViewerWidget {
    style: Style,
}

impl ImageViewerWidget {
    const fn new() -> Self {
        Self {
            style: Style::new(),
        }
    }
}

impl_styled!(ImageViewerWidget, style);

impl Widget<LauncherState, Msg> for ImageViewerWidget {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &LauncherState, _available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::new(SCREEN_WIDTH, SCREEN_HEIGHT - TASKBAR_HEIGHT)
    }

    fn render<R: Renderer>(
        &mut self,
        state: &LauncherState,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        ctx.renderer.fill_rect(rect, Color::rgb(12, 14, 18))?;

        let content_h = rect.size.height.saturating_sub(20);
        if let Some(img) = state.viewer_image.as_deref() {
            let ix = rect.left() + (rect.size.width as i32 - i32::from(img.width)) / 2;
            let iy = rect.top() + (content_h as i32 - i32::from(img.height)) / 2;
            let w = usize::from(img.width);
            for y in 0..usize::from(img.height) {
                let row_off = y * w * 2;
                let py = iy + y as i32;
                for x in 0..w {
                    let off = row_off + x * 2;
                    if off + 1 < img.pixels.len() {
                        let raw = u16::from_be_bytes([img.pixels[off], img.pixels[off + 1]]);
                        let col = Color::from_rgb565(Rgb565(raw));
                        ctx.renderer.draw_pixel(Point::new(ix + x as i32, py), col)?;
                    }
                }
            }
        } else {
            let msg = "Decoding image...";
            let ts = measure_text_with(ctx.fonts, msg, FontId::SMALL);
            let mx = rect.left() + (rect.size.width as i32 - ts.width as i32) / 2;
            draw_text_with(
                ctx.renderer,
                ctx.fonts,
                Point::new(mx, rect.top() + 88),
                msg,
                FontId::SMALL,
                Color::WHITE,
            )?;
        }

        let bar = Rect::new(rect.left(), rect.bottom() - 20, rect.size.width, 20);
        ctx.renderer.fill_rect(bar, Color::rgb(24, 28, 36))?;
        let mut info: String<32> = String::new();
        if let Some(img) = state.viewer_image.as_deref() {
            let _ = write!(
                info,
                "{} {}x{} [DN:Back]",
                &state.viewer_title.as_str()[..state.viewer_title.len().min(10)],
                img.width,
                img.height
            );
        } else {
            let _ = write!(info, "{} [DN:Back]", state.viewer_title.as_str());
        }
        draw_text_with(
            ctx.renderer,
            ctx.fonts,
            Point::new(bar.left() + 6, bar.top() + 6),
            info.as_str(),
            FontId::SMALL,
            Color::rgb(226, 232, 240),
        )?;
        Ok(())
    }
}

struct TextViewerWidget {
    style: Style,
}

impl TextViewerWidget {
    const fn new() -> Self {
        Self {
            style: Style::new(),
        }
    }
}

impl_styled!(TextViewerWidget, style);

impl Widget<LauncherState, Msg> for TextViewerWidget {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &LauncherState, _available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::new(SCREEN_WIDTH, SCREEN_HEIGHT - TASKBAR_HEIGHT)
    }

    fn focus_count(&self, _state: &LauncherState) -> usize {
        0
    }

    fn render<R: Renderer>(
        &mut self,
        state: &LauncherState,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        ctx.renderer
            .fill_rect(rect, ctx.theme.color(ColorToken::Background))?;

        let max_cols = 28usize;
        let visible_lines = 18usize;
        let mut line_idx = 0usize;
        let mut drawn = 0usize;

        for raw_line in state.viewer_text.as_str().split('\n') {
            let bytes = raw_line.as_bytes();
            if bytes.is_empty() {
                if line_idx >= state.viewer_text_scroll && drawn < visible_lines {
                    drawn += 1;
                }
                line_idx += 1;
                continue;
            }
            let mut offset = 0usize;
            while offset < bytes.len() {
                let end = (offset + max_cols).min(bytes.len());
                if line_idx >= state.viewer_text_scroll && drawn < visible_lines {
                    let slice = core::str::from_utf8(&bytes[offset..end]).unwrap_or("");
                    let y = rect.top() + 6 + (drawn as i32) * 10;
                    draw_text_with(
                        ctx.renderer,
                        ctx.fonts,
                        Point::new(rect.left() + 6, y),
                        slice,
                        FontId::SMALL,
                        ctx.theme.color(ColorToken::Text),
                    )?;
                    drawn += 1;
                }
                line_idx += 1;
                offset = end;
            }
        }

        let bar = Rect::new(rect.left(), rect.bottom() - 20, rect.size.width, 20);
        ctx.renderer
            .fill_rect(bar, ctx.theme.color(ColorToken::Surface))?;
        let mut info: String<32> = String::new();
        let _ = write!(
            info,
            "{} L{} <Scr> DN:Bk",
            &state.viewer_title.as_str()[..state.viewer_title.len().min(10)],
            state.viewer_text_scroll + 1
        );
        draw_text_with(
            ctx.renderer,
            ctx.fonts,
            Point::new(bar.left() + 6, bar.top() + 6),
            info.as_str(),
            FontId::SMALL,
            ctx.theme.color(ColorToken::TextMuted),
        )?;
        Ok(())
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut LauncherState,
        _rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> (bool, Option<Msg>) {
        match event {
            UiEvent::Nav(NavEvent::Next) => {
                state.viewer_text_scroll = state.viewer_text_scroll.saturating_add(4);
                ctx.changed = true;
                ctx.consume();
                (true, None)
            }
            UiEvent::Nav(NavEvent::Prev) => {
                state.viewer_text_scroll = state.viewer_text_scroll.saturating_sub(4);
                ctx.changed = true;
                ctx.consume();
                (true, None)
            }
            UiEvent::Nav(NavEvent::Back) => {
                ctx.consume();
                (true, Some(Msg::GoBack))
            }
            _ => (false, None),
        }
    }

    fn handle_event(
        &mut self,
        _state: &mut LauncherState,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> Option<Msg> {
        None
    }
}

/// Builds the full root widget tree: persistent top taskbar + page router + toast overlay.
pub fn build_root() -> impl Widget<LauncherState, Msg> {
    let router = Router::with_depth(LauncherState::route_with_depth)
        .transition(PageTransition::SlideHorizontal)
        .height(0.px())
        .flex_grow(1)
        .page(Page::Home, build_home_page())
        .page(Page::Launcher, build_launcher_page())
        .page(Page::Wifi, build_wifi_page())
        .page(Page::WifiPassword, build_wifi_password_page())
        .page(Page::Settings, build_settings_page())
        .page(Page::Album, build_album_page())
        .page(Page::ImageViewer, ImageViewerWidget::new())
        .page(Page::TextViewer, TextViewerWidget::new());

    let main_layout = Column::new()
        .bg(ColorToken::Background)
        .cross_align(CrossAlign::Stretch)
        .children((build_taskbar(), router));

    ToastOverlay::new(main_layout, |s: &LauncherState| &s.toasts)
}
