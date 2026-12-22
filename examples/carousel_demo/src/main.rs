//! Easy UI magnetic snap-carousel feature picker demo (`easy_ui_carousel_demo`).
//!
//! Demonstrates how to build smooth smartwatch/knob-screen carousel effects using `easy_ui_core`
//! custom `Widget`s + pure integer fixed-point math + `Animated`:
//! - Horizontal drag follows the pointer, then snaps smoothly to the center card on release based on distance and swipe direction (`EaseOutCubic`)
//! - Center card is full size (100%); side cards scale down smoothly (76% -> 58%)
//! - Side cards are semi-transparent and fade smoothly to 100% opaque as they approach the center (full-channel alpha blending across background, border, vector icons, and text)
//! - Supports mouse drag, scroll wheel switching, arrow keys/encoder rotation, clicking side cards to center, and clicking/pressing Enter to activate the current feature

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

const WIDTH: u32 = 450;
const HEIGHT: u32 = 400;

const MODE_TABS: &[&str] = &["通用组件 Carousel（零手绘）", "自定义手绘 Carousel"];

/// 8x8 monochrome bitmap icon (used for the `Image` widget demo inside the built-in `Carousel`)
const WIFI_MONO: [u8; 8] = [
    0b0011_1100,
    0b0100_0010,
    0b1001_1001,
    0b0010_0100,
    0b0000_0000,
    0b0001_1000,
    0b0001_1000,
    0b0000_0000,
];

#[derive(Clone, Copy, Debug)]
enum IconKind {
    Wifi,
    Bluetooth,
    Light,
    Music,
    Weather,
    Settings,
}

#[derive(Clone, Copy)]
struct FeatureCard {
    title: &'static str,
    subtitle: &'static str,
    accent: Color,
    icon: IconKind,
}

const FEATURES: &[FeatureCard] = &[
    FeatureCard {
        title: "无线网络",
        subtitle: "客厅 5G 已连接",
        accent: Color::rgb(37, 99, 235),
        icon: IconKind::Wifi,
    },
    FeatureCard {
        title: "蓝牙设备",
        subtitle: "已配对 2 台",
        accent: Color::rgb(99, 102, 241),
        icon: IconKind::Bluetooth,
    },
    FeatureCard {
        title: "智能灯光",
        subtitle: "暖白 · 亮度 80%",
        accent: Color::rgb(245, 158, 11),
        icon: IconKind::Light,
    },
    FeatureCard {
        title: "媒体音乐",
        subtitle: "点击播放列表",
        accent: Color::rgb(236, 72, 153),
        icon: IconKind::Music,
    },
    FeatureCard {
        title: "环境传感",
        subtitle: "24°C · 湿度 52%",
        accent: Color::rgb(16, 185, 129),
        icon: IconKind::Weather,
    },
    FeatureCard {
        title: "系统设置",
        subtitle: "固件 v0.1.0",
        accent: Color::rgb(100, 116, 139),
        icon: IconKind::Settings,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DemoTab {
    BuiltIn,
    Custom,
}

#[derive(Clone, Copy, Debug)]
enum Msg {
    ToggleTheme,
    OpenFeature(usize),
}

struct CarouselState {
    dark_mode: bool,
    tab_idx: usize,
    active_idx: usize,
    wifi_on: bool,
    brightness: u32,
    volume: u32,
    toasts: ToastManager<4>,
}

impl CarouselState {
    fn demo_tab(&self) -> (DemoTab, usize) {
        if self.tab_idx == 0 {
            (DemoTab::BuiltIn, 1)
        } else {
            (DemoTab::Custom, 1)
        }
    }
}

/// Simulator font wrapper: prefers system `.ttc`/`.ttf` fonts, falling back to the built-in 8x8 font on failure.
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

/// Magnetic snap-and-scale carousel widget (pure integer fixed-point math, `1000` = 1 card slot).
struct CarouselPicker<'a, State, Msg> {
    cards: &'a [FeatureCard],
    on_select: Option<fn(usize) -> Msg>,
    on_active_change: Option<fn(&mut State, usize)>,
    /// Continuous fixed-point position (`0` = card 0 centered, `1000` = card 1 centered, supporting smooth animation).
    pos_fp: Animated<i32>,
    dragging: bool,
    drag_start_fp: i32,
    drag_total_dx: i32,
    style: Style,
}

impl<'a, State, Msg> CarouselPicker<'a, State, Msg> {
    const SLOT_STEP_PX: i32 = 132;
    const BASE_CARD_W: i32 = 134;
    const BASE_CARD_H: i32 = 166;

    const fn new(cards: &'a [FeatureCard]) -> Self {
        Self {
            cards,
            on_select: None,
            on_active_change: None,
            pos_fp: Animated::new(0, 260, Easing::EaseOutCubic),
            dragging: false,
            drag_start_fp: 0,
            drag_total_dx: 0,
            style: Style::new(),
        }
    }

    const fn on_select(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_select = Some(f);
        self
    }

    const fn on_active_change(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_active_change = Some(f);
        self
    }

    fn max_fp(&self) -> i32 {
        (self.cards.len().saturating_sub(1) as i32).saturating_mul(1000)
    }

    fn snap_to_index(&mut self, state: &mut State, idx: usize) {
        if self.cards.is_empty() {
            return;
        }
        let clamped = idx.min(self.cards.len().saturating_sub(1));
        self.pos_fp.animate_to((clamped as i32).saturating_mul(1000));
        if let Some(f) = self.on_active_change {
            f(state, clamped);
        }
    }

    fn current_nearest_index(&self) -> usize {
        if self.cards.is_empty() {
            return 0;
        }
        let fp = self.pos_fp.current().clamp(0, self.max_fp());
        ((fp.saturating_add(500)) / 1000).clamp(0, self.cards.len().saturating_sub(1) as i32)
            as usize
    }

    /// Multiplies color alpha by card opacity (`0..=255`) for smooth fade-in from semi-transparent wings to opaque center.
    #[inline]
    const fn scale_alpha(color: Color, card_alpha: u8) -> Color {
        let a = (((color.a as u16) * (card_alpha as u16) + 127) / 255) as u8;
        Color::rgba(color.r, color.g, color.b, a)
    }

    /// Draws 256-level anti-aliased vector icons using integer math only (automatically scaled by `scale_permille`).
    fn draw_icon<R: Renderer>(
        renderer: &mut R,
        kind: IconKind,
        center: Point,
        scale_permille: i32,
        color: Color,
    ) -> Result<(), R::Error> {
        let s = |v: i32| (v * scale_permille) / 1000;
        let cx = center.x;
        let cy = center.y;
        let lw = if scale_permille >= 850 { 2 } else { 1 };

        match kind {
            IconKind::Wifi => {
                renderer.draw_circle(Point::new(cx, cy + s(7)), s(3).max(2) as u16, Some(color), None)?;
                renderer.draw_line(
                    Point::new(cx - s(6), cy + s(1)),
                    Point::new(cx, cy - s(3)),
                    lw,
                    color,
                )?;
                renderer.draw_line(
                    Point::new(cx, cy - s(3)),
                    Point::new(cx + s(6), cy + s(1)),
                    lw,
                    color,
                )?;
                renderer.draw_line(
                    Point::new(cx - s(11), cy - s(4)),
                    Point::new(cx, cy - s(10)),
                    lw,
                    color,
                )?;
                renderer.draw_line(
                    Point::new(cx, cy - s(10)),
                    Point::new(cx + s(11), cy - s(4)),
                    lw,
                    color,
                )
            }
            IconKind::Bluetooth => {
                let top = Point::new(cx, cy - s(10));
                let bot = Point::new(cx, cy + s(10));
                let rt = Point::new(cx + s(7), cy - s(4));
                let rb = Point::new(cx + s(7), cy + s(4));
                let lt = Point::new(cx - s(6), cy - s(4));
                let lb = Point::new(cx - s(6), cy + s(4));
                renderer.draw_line(top, bot, lw, color)?;
                renderer.draw_line(top, rt, lw, color)?;
                renderer.draw_line(rt, lb, lw, color)?;
                renderer.draw_line(lt, rb, lw, color)?;
                renderer.draw_line(rb, bot, lw, color)
            }
            IconKind::Light => {
                renderer.draw_circle(
                    Point::new(cx, cy - s(2)),
                    s(7).max(4) as u16,
                    None,
                    Some((lw, color)),
                )?;
                renderer.draw_line(
                    Point::new(cx - s(4), cy + s(8)),
                    Point::new(cx + s(4), cy + s(8)),
                    lw,
                    color,
                )?;
                renderer.draw_line(
                    Point::new(cx, cy - s(13)),
                    Point::new(cx, cy - s(11)),
                    lw,
                    color,
                )?;
                renderer.draw_line(
                    Point::new(cx - s(11), cy - s(2)),
                    Point::new(cx - s(9), cy - s(2)),
                    lw,
                    color,
                )?;
                renderer.draw_line(
                    Point::new(cx + s(9), cy - s(2)),
                    Point::new(cx + s(11), cy - s(2)),
                    lw,
                    color,
                )
            }
            IconKind::Music => {
                renderer.draw_circle(
                    Point::new(cx - s(5), cy + s(6)),
                    s(4).max(2) as u16,
                    Some(color),
                    None,
                )?;
                renderer.draw_circle(
                    Point::new(cx + s(6), cy + s(4)),
                    s(4).max(2) as u16,
                    Some(color),
                    None,
                )?;
                renderer.draw_line(
                    Point::new(cx - s(2), cy + s(6)),
                    Point::new(cx - s(2), cy - s(8)),
                    lw,
                    color,
                )?;
                renderer.draw_line(
                    Point::new(cx + s(9), cy + s(4)),
                    Point::new(cx + s(9), cy - s(10)),
                    lw,
                    color,
                )?;
                renderer.draw_line(
                    Point::new(cx - s(2), cy - s(8)),
                    Point::new(cx + s(9), cy - s(10)),
                    lw.saturating_add(1),
                    color,
                )
            }
            IconKind::Weather => {
                renderer.draw_circle(
                    Point::new(cx + s(4), cy - s(5)),
                    s(5).max(3) as u16,
                    Some(color),
                    None,
                )?;
                let cloud = Rect::new(
                    cx - s(11),
                    cy,
                    s(20).max(8) as u32,
                    s(9).max(5) as u32,
                );
                renderer.draw_rounded_rect(cloud, s(4).max(2) as u16, Some(color), None)
            }
            IconKind::Settings => {
                renderer.draw_circle(
                    center,
                    s(9).max(5) as u16,
                    None,
                    Some((lw.saturating_add(1), color)),
                )?;
                renderer.draw_circle(center, s(3).max(2) as u16, Some(color), None)
            }
        }
    }
}

impl_styled!(CarouselPicker<'a, State, Msg>, style);

impl<State, Msg> Widget<State, Msg> for CarouselPicker<'_, State, Msg> {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::new(
            self.style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            self.style.height.resolve(available.height).unwrap_or(210),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.cards.is_empty() { 0 } else { 1 }
    }

    fn render<R: Renderer>(
        &mut self,
        _state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if !self.cards.is_empty() {
            let _ = ctx.next_focus_slot(rect);
        }

        let content = render_box(ctx.renderer, rect, &self.style, ctx.theme)?;
        let pushed = ctx.renderer.push_clip(content);

        let cur_fp = self.pos_fp.current();
        let center_x = content.left().saturating_add((content.size.width / 2) as i32);
        let center_y = content
            .top()
            .saturating_add((content.size.height.saturating_sub(20) / 2) as i32);

        // Sort back-to-front by distance from center (painter's algorithm so the centered card overlaps side cards)
        let mut order: [usize; 16] = [0; 16];
        let count = self.cards.len().min(16);
        for (i, slot) in order.iter_mut().take(count).enumerate() {
            *slot = i;
        }
        // Simple insertion sort (<= 16 elements, zero heap allocation)
        for i in 1..count {
            let key = order.get(i).copied().unwrap_or(0);
            let key_dist = ((key as i32) * 1000 - cur_fp).abs();
            let mut j = i;
            while j > 0 {
                let prev = order.get(j - 1).copied().unwrap_or(0);
                let prev_dist = ((prev as i32) * 1000 - cur_fp).abs();
                if prev_dist < key_dist {
                    if let Some(dst) = order.get_mut(j) {
                        *dst = prev;
                    }
                    j -= 1;
                } else {
                    break;
                }
            }
            if let Some(dst) = order.get_mut(j) {
                *dst = key;
            }
        }

        for &idx in order.iter().take(count) {
            let Some(card) = self.cards.get(idx) else {
                continue;
            };
            let rel_fp = (idx as i32).saturating_mul(1000).saturating_sub(cur_fp);
            let abs_dist = rel_fp.abs();
            if abs_dist > 2300 {
                continue;
            }

            // 1. Scale ratio: center 1000 (100%) -> 1 slot away 760 (76%) -> 2 slots away 560 (56%)
            let scale = if abs_dist <= 1000 {
                1000 - (abs_dist * 240) / 1000
            } else {
                (760 - ((abs_dist - 1000) * 200) / 1000).max(520)
            };

            // 2. Opacity: center 255 (100% opaque) -> 1 slot away 135 (translucent) -> 2 slots away 45 (faded)
            let alpha = if abs_dist <= 1000 {
                (255 - (abs_dist * 120) / 1000) as u8
            } else {
                (135 - ((abs_dist - 1000) * 90) / 1000).max(30) as u8
            };

            // 3. Horizontal perspective compression (tighter spacing farther out for a cohesive look)
            let x_offset = (rel_fp * Self::SLOT_STEP_PX) / 1000;
            let cw = ((Self::BASE_CARD_W * scale) / 1000).max(40) as u32;
            let ch = ((Self::BASE_CARD_H * scale) / 1000).max(50) as u32;
            let cx = center_x.saturating_add(x_offset);
            let card_rect = Rect::new(
                cx.saturating_sub((cw / 2) as i32),
                center_y.saturating_sub((ch / 2) as i32),
                cw,
                ch,
            );

            // Center card gets a thin primary accent border and soft bottom glow
            let radius = ((16 * scale) / 1000).clamp(8, 16) as u16;
            let bg = Self::scale_alpha(ctx.theme.color(ColorToken::Surface), alpha);
            let border_color = if abs_dist < 280 {
                Self::scale_alpha(card.accent, alpha)
            } else {
                Self::scale_alpha(ctx.theme.color(ColorToken::Border), alpha)
            };
            let border_w = if abs_dist < 280 { 2 } else { 1 };

            // Soft shadow (rendered only for cards near the center)
            if abs_dist < 900 {
                let shadow_a = (((900 - abs_dist) * 26) / 900) as u8;
                let shadow_c = Color::rgba(15, 23, 42, shadow_a);
                ctx.renderer
                    .draw_rounded_rect(card_rect.translate(0, 4), radius, Some(shadow_c), None)?;
            }

            ctx.renderer.draw_rounded_rect(
                card_rect,
                radius,
                Some(bg),
                Some((border_w, border_color)),
            )?;

            // Circular icon badge (with alpha fade)
            let badge_r = ((28 * scale) / 1000).max(12) as u16;
            let badge_cy = card_rect
                .top()
                .saturating_add(((ch as i32) * 36) / 100);
            let badge_bg = Self::scale_alpha(
                Color::blend(ctx.theme.color(ColorToken::Surface), card.accent, 38),
                alpha,
            );
            ctx.renderer.draw_circle(
                Point::new(cx, badge_cy),
                badge_r,
                Some(badge_bg),
                None,
            )?;

            let icon_color = Self::scale_alpha(card.accent, alpha);
            Self::draw_icon(ctx.renderer, card.icon, Point::new(cx, badge_cy), scale, icon_color)?;

            // Title text (full-channel alpha fade)
            let title_font = if scale >= 880 {
                FontId::MEDIUM
            } else {
                FontId::SMALL
            };
            let ts = ctx.measure_text(card.title, title_font);
            let ty = card_rect
                .top()
                .saturating_add(((ch as i32) * 63) / 100);
            let title_c = Self::scale_alpha(ctx.theme.color(ColorToken::Text), alpha);
            ctx.draw_text(
                Point::new(cx.saturating_sub((ts.width / 2) as i32), ty),
                card.title,
                title_font,
                title_c,
            )?;

            // Subtitle fades in softly only when close to the center
            if abs_dist < 750 {
                let sub_alpha = (((750 - abs_dist) * i32::from(alpha)) / 750) as u8;
                let ss = ctx.measure_text(card.subtitle, FontId::SMALL);
                let sy = ty.saturating_add(ts.height as i32).saturating_add(4);
                let sub_c = Self::scale_alpha(ctx.theme.color(ColorToken::TextMuted), sub_alpha);
                ctx.draw_text(
                    Point::new(cx.saturating_sub((ss.width / 2) as i32), sy),
                    card.subtitle,
                    FontId::SMALL,
                    sub_c,
                )?;
            }
        }

        // Bottom dynamic indicator dots (active centered item stretches into a pill)
        if count > 1 {
            let dot_y = content.bottom().saturating_sub(10);
            let total_w = (count as u32).saturating_mul(14).saturating_add(10);
            let mut dx = center_x.saturating_sub((total_w / 2) as i32);
            let primary = ctx.theme.color(ColorToken::Primary);
            let muted = ctx.theme.color(ColorToken::Border);

            for i in 0..count {
                let d = ((i as i32) * 1000 - cur_fp).abs().min(1000);
                let pill_w = (6 + ((1000 - d) * 14) / 1000) as u32;
                let t = (((1000 - d) * 255) / 1000) as u8;
                let dot_c = Color::blend(muted, primary, t);
                ctx.renderer.draw_rounded_rect(
                    Rect::new(dx, dot_y, pill_w, 6),
                    3,
                    Some(dot_c),
                    None,
                )?;
                dx = dx.saturating_add(pill_w as i32).saturating_add(6);
            }
        }

        if pushed {
            ctx.renderer.pop_clip();
        }
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if self.cards.is_empty() {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = ctx.next_focus_slot();
        let max_fp = self.max_fp();

        match event {
            // Mouse/touch horizontal drag: 1:1 tracking + damped overscroll
            UiEvent::Pointer(PointerEvent::PressDown(pos)) if rect.contains(pos) => {
                ctx.focus.set_current(slot);
                self.dragging = true;
                self.drag_start_fp = self.pos_fp.current();
                self.drag_total_dx = 0;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::DragStart { start, current }) if rect.contains(start) => {
                self.dragging = true;
                self.drag_start_fp = self.pos_fp.current();
                let dx = current.x.saturating_sub(start.x);
                self.drag_total_dx = dx;
                let raw = self.drag_start_fp - (dx * 1000) / Self::SLOT_STEP_PX;
                self.pos_fp.snap(raw.clamp(-280, max_fp + 280));
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::DragMove { start, current, .. }) if self.dragging => {
                let dx = current.x.saturating_sub(start.x);
                self.drag_total_dx = dx;
                let raw = self.drag_start_fp - (dx * 1000) / Self::SLOT_STEP_PX;
                self.pos_fp.snap(raw.clamp(-280, max_fp + 280));
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::DragEnd { total_delta, .. }) if self.dragging => {
                self.dragging = false;
                // Snap to next/prev on clear horizontal swipe; otherwise snap to nearest card
                let start_idx = ((self.drag_start_fp + 500) / 1000)
                    .clamp(0, self.cards.len().saturating_sub(1) as i32)
                    as usize;
                let target_idx = if total_delta.x < -36 {
                    start_idx.saturating_add(1)
                } else if total_delta.x > 36 {
                    start_idx.saturating_sub(1)
                } else {
                    self.current_nearest_index()
                };
                self.snap_to_index(state, target_idx);
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::PressUp(_) | PointerEvent::Cancel) if self.dragging => {
                self.dragging = false;
                let idx = self.current_nearest_index();
                self.snap_to_index(state, idx);
                ctx.changed = true;
                EventResult::Consumed
            }
            // Click side card to smoothly center it; click center card to open the feature
            UiEvent::Pointer(PointerEvent::Click(pos)) if rect.contains(pos) => {
                ctx.focus.set_current(slot);
                let cx = rect.left().saturating_add((rect.size.width / 2) as i32);
                let dx = pos.x.saturating_sub(cx);
                let cur_idx = self.current_nearest_index();
                if dx.abs() <= Self::BASE_CARD_W / 2 {
                    ctx.changed = true;
                    return EventResult::consumed_or_emit(self.on_select.map(|f| f(cur_idx)));
                }
                let next_idx = if dx > 0 {
                    cur_idx.saturating_add(1)
                } else {
                    cur_idx.saturating_sub(1)
                };
                self.snap_to_index(state, next_idx);
                ctx.changed = true;
                EventResult::Consumed
            }
            // Switch cards directly via mouse wheel
            UiEvent::Pointer(PointerEvent::Scroll(delta)) if delta != 0 => {
                let cur = self.current_nearest_index();
                let next = if delta > 0 {
                    cur.saturating_add(1)
                } else {
                    cur.saturating_sub(1)
                };
                self.snap_to_index(state, next);
                ctx.changed = true;
                EventResult::Consumed
            }
            // Switch and confirm via encoder/arrow keys (arrow keys work immediately on launch)
            UiEvent::Nav(NavEvent::Adjust(delta)) if delta != 0 => {
                let cur = self.current_nearest_index() as i32;
                let next = (cur + i32::from(delta))
                    .clamp(0, self.cards.len().saturating_sub(1) as i32)
                    as usize;
                self.snap_to_index(state, next);
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                let cur = self.current_nearest_index();
                EventResult::consumed_or_emit(self.on_select.map(|f| f(cur)))
            }
            _ => EventResult::Ignored,
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.pos_fp.tick(dt_ms)
    }
}

const WIDGET_CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(14)
    .padding(Edges::all(10));

/// Built-in `Carousel` composed entirely from standard widgets (zero custom drawing; real interactive widgets inside cards)
fn build_builtin_carousel() -> impl Widget<CarouselState, Msg> {
    let wifi_icon = ImageData::from_mono(8, 8, &WIFI_MONO);

    let card_wifi = Column::new()
        .style(WIDGET_CARD_STYLE)
        .gap(8.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center)
        .children((
            Image::new(wifi_icon)
                .size(28.px(), 28.px())
                .tint(ColorToken::Primary),
            Label::new("无线网络").font(FontId::MEDIUM),
            Switch::new(|s: &CarouselState| s.wifi_on)
                .on_toggle_state(|s, v| {
                    s.wifi_on = v;
                    s.toasts
                        .info(if v { "Wi-Fi 已开启" } else { "Wi-Fi 已关闭" });
                }),
        ));

    let card_light = Column::new()
        .style(WIDGET_CARD_STYLE)
        .gap(6.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center)
        .children((
            RingGauge::new(|s: &CarouselState| s.brightness, 100)
                .size(64.px(), 64.px())
                .thickness(6)
                .label("亮度"),
            Label::new("智能灯光").font(FontId::MEDIUM),
            Button::new("+20%")
                .padding(Edges::xy(10, 4))
                .on_click_state(|s: &mut CarouselState| {
                    s.brightness = if s.brightness >= 100 { 20 } else { s.brightness + 20 };
                    s.toasts.success("亮度已调节");
                }),
        ));

    let card_music = Column::new()
        .style(WIDGET_CARD_STYLE)
        .gap(8.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("媒体音量").font(FontId::MEDIUM),
            ProgressBar::new(|s: &CarouselState| s.volume, 100)
                .show_percent(true)
                .bar_color(Color::rgb(236, 72, 153)),
            Button::new("调节音量")
                .padding(Edges::xy(8, 4))
                .on_click_state(|s: &mut CarouselState| {
                    s.volume = if s.volume >= 100 { 25 } else { s.volume + 25 };
                    s.toasts.info("音量已更新");
                }),
        ));

    let card_sys = Column::new()
        .style(WIDGET_CARD_STYLE)
        .gap(8.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center)
        .children((
            Label::new("系统信息").font(FontId::MEDIUM).text_token(ColorToken::Primary),
            Divider::horizontal(),
            Label::new("Easy UI v0.1").text_token(ColorToken::TextMuted),
            Button::new("检测更新")
                .padding(Edges::xy(8, 4))
                .on_click(Msg::OpenFeature(5)),
        ));

    Carousel::new()
        .height(220.px())
        .card_size(146.px(), 172.px())
        .slot_step(144.px())
        .side_scale(760)
        .side_opacity(125)
        .on_change_state(|s: &mut CarouselState, idx| s.active_idx = idx)
        .children((card_wifi, card_light, card_music, card_sys))
}

fn build_ui() -> impl Widget<CarouselState, Msg> {
    let switcher = Router::with_depth(CarouselState::demo_tab)
        .page(DemoTab::BuiltIn, build_builtin_carousel())
        .page(
            DemoTab::Custom,
            CarouselPicker::new(FEATURES)
                .height(220.px())
                .on_active_change(|s: &mut CarouselState, idx| s.active_idx = idx)
                .on_select(Msg::OpenFeature),
        );

    let page = Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Row::new()
                .main_align(MainAlign::SpaceBetween)
                .cross_align(CrossAlign::Center)
                .children((
                    Label::new("磁吸轮播 · 组件拼装 vs 自定义自绘")
                        .font(FontId::MEDIUM)
                        .text_token(ColorToken::Primary),
                    Button::new("换肤")
                        .padding(Edges::xy(10, 5))
                        .on_click(Msg::ToggleTheme),
                )),
            Tabs::new(MODE_TABS, |s: &CarouselState| s.tab_idx)
                .on_change_state(|s, idx| s.tab_idx = idx),
            Label::new("左右拖拽 / 滚轮 / 方向键切卡，松手磁吸居中；居中卡片内组件可直接点击")
                .text_token(ColorToken::TextMuted),
            switcher,
        ));

    ToastOverlay::new(page, |s: &CarouselState| &s.toasts)
}

struct CarouselRunner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    app: App<Root, SimFont>,
    state: CarouselState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
}

impl<Root: Widget<CarouselState, Msg>> CarouselRunner<Root> {
    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::ToggleTheme => {
                self.state.dark_mode = !self.state.dark_mode;
                if self.state.dark_mode {
                    self.app.set_theme(Theme::dark());
                    self.state.toasts.info("已切换暗色主题");
                } else {
                    self.app.set_theme(Theme::light());
                    self.state.toasts.info("已切换亮色主题");
                }
            }
            Msg::OpenFeature(idx) => {
                if let Some(card) = FEATURES.get(idx) {
                    let text = format!("已进入：{}", card.title);
                    self.state.toasts.success(&text);
                    self.app.mark_dirty();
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
        let mut renderer = Rgb32Framebuffer::new(&mut buffer, w.get(), h.get());
        let _ = self.app.render(&self.state, &mut renderer);
        let _ = buffer.present();
    }
}

impl<Root: Widget<CarouselState, Msg>> ApplicationHandler for CarouselRunner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Easy UI 磁吸缩放轮播选择器 (1:1 物理像素)")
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
                let d = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        let primary = if x.abs() > y.abs() { -x } else { -y };
                        if primary > 0.0 { 1 } else if primary < 0.0 { -1 } else { 0 }
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        let primary = if p.x.abs() > p.y.abs() { -p.x } else { -p.y };
                        if primary > 4.0 { 1 } else if primary < -4.0 { -1 } else { 0 }
                    }
                };
                if d != 0
                    && let Some(msg) = self.app.handle_raw_input(
                        &mut self.state,
                        RawInput::Wheel { delta_y: d },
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
                    KeyCode::ArrowLeft | KeyCode::ArrowUp => {
                        let _ = self.app.handle_event(
                            &mut self.state,
                            UiEvent::Nav(NavEvent::Adjust(-1)),
                        );
                    }
                    KeyCode::ArrowRight | KeyCode::ArrowDown => {
                        let _ = self.app.handle_event(
                            &mut self.state,
                            UiEvent::Nav(NavEvent::Adjust(1)),
                        );
                    }
                    KeyCode::Enter | KeyCode::Space => {
                        if let Some(msg) = self
                            .app
                            .handle_event(&mut self.state, UiEvent::Nav(NavEvent::Confirm))
                        {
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

    let mut app = App::with_fonts(build_ui(), Theme::dark(), load_font());
    app.set_focus_ring(FocusRingStyle::None);

    let mut runner = CarouselRunner {
        window: None,
        surface: None,
        app,
        state: CarouselState {
            dark_mode: true,
            tab_idx: 0,
            active_idx: 0,
            wifi_on: true,
            brightness: 60,
            volume: 50,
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
