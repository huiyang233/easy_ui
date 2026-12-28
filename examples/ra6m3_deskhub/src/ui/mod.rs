//! Root UI Shell for `ra6m3-deskhub`:
//! - Permanent Android-style Status Bar (`status_bar.rs`)
//! - Page Router (`Home`, `Launcher`, `Settings*`, `About`)
//! - Global non-blocking `ToastOverlay` for dynamic network & save notifications

pub mod about;
pub mod font;
pub mod home;
pub mod icons;
pub mod launcher;
pub mod settings;
pub mod status_bar;

use crate::i18n::TextKey;
use crate::state::{DeskHubState, Page};
use easy_ui_core::prelude::*;

/// Strongly-typed UI actions emitted by touch widgets across all screens.
#[derive(Clone, Copy, Debug)]
pub enum Msg {
    Go(Page),
    Back,
    ActivateLauncher(usize),
    OpenSetting(usize),
    SetEthEnabled(bool),
    SetEthIpMode(usize),
    ApplyStaticIp,
    SetWifiEnabled(bool),
    RefreshWifi,
    SelectWifiAp(usize),
    ConfirmWifiJoin,
    CancelWifiModal,
    SetBacklight(i32),
    SetTheme(bool),
    SetLocale(usize),
    TriggerNtpSync,
}

/// Interactive button whose label dynamically translates via `easy_ui_i18n::TextKey`.
pub struct LocaleButton {
    key: TextKey,
    msg: Msg,
    pressed: bool,
    style: Style,
}

impl LocaleButton {
    pub const fn new(key: TextKey, msg: Msg) -> Self {
        Self {
            key,
            msg,
            pressed: false,
            style: Style::new()
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6),
        }
    }

    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.style = self.style.width(w.into());
        self
    }

    pub fn height(mut self, h: impl Into<Length>) -> Self {
        self.style = self.style.height(h.into());
        self
    }
}

impl Widget<DeskHubState, Msg> for LocaleButton {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &DeskHubState, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let w = match self.style.width {
            Length::Px(px) => u32::from(px),
            _ => available.width,
        };
        let h = match self.style.height {
            Length::Px(px) => u32::from(px),
            _ => 30,
        };
        Size::new(w, h)
    }

    fn render<R: Renderer>(
        &mut self,
        state: &DeskHubState,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let base_bg = ctx.theme.color(ColorToken::Surface);
        let border = if self.pressed {
            ctx.theme.color(ColorToken::Primary)
        } else {
            ctx.theme.color(ColorToken::Border)
        };
        let fg = ctx.theme.color(ColorToken::Text);
        ctx.renderer
            .draw_rounded_rect(rect, 6, Some(base_bg), Some((1, border)))?;
        if self.pressed && ctx.theme.pressed_overlay.a > 0 {
            ctx.renderer
                .draw_rounded_rect(rect, 6, Some(ctx.theme.pressed_overlay), None)?;
        }

        let text = self.key.translate(state.locale());
        let tw = easy_ui_core::render::measure_text_with(ctx.fonts, text, FontId(0)).width as i32;
        let th = i32::from(ctx.fonts.line_height(FontId(0)));
        let tx = rect.origin.x + ((rect.size.width as i32) - tw) / 2;
        let ty = rect.origin.y + ((rect.size.height as i32) - th) / 2;
        ctx.draw_text(Point::new(tx.max(rect.origin.x + 2), ty), text, FontId(0), fg)
    }

    fn handle_event(
        &mut self,
        _state: &mut DeskHubState,
        rect: Rect,
        event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if let UiEvent::Pointer(pe) = event {
            match pe {
                PointerEvent::PressDown(p) if rect.contains(p) => {
                    self.pressed = true;
                    return EventResult::Consumed;
                }
                PointerEvent::PressUp(p) => {
                    if self.pressed {
                        self.pressed = false;
                        if rect.contains(p) {
                            return EventResult::Emit(self.msg);
                        }
                        return EventResult::Consumed;
                    }
                }
                PointerEvent::Click(p) if rect.contains(p) => {
                    self.pressed = false;
                    return EventResult::Emit(self.msg);
                }
                PointerEvent::DragEnd { .. } | PointerEvent::Cancel => {
                    if self.pressed {
                        self.pressed = false;
                        return EventResult::Consumed;
                    }
                }
                _ => {}
            }
        }
        EventResult::Ignored
    }
}

/// Zero-allocation conditional visibility wrapper widget.
pub struct ShowIf<W, F> {
    inner: W,
    pred: F,
    hidden_style: Style,
}

/// Extension trait adding `.visible_if(|s| ...)` to any `easy_ui_core::Widget`.
pub trait ShowIfExt: Sized {
    fn visible_if<F>(self, pred: F) -> ShowIf<Self, F>;
}

impl<W> ShowIfExt for W {
    #[inline]
    fn visible_if<F>(self, pred: F) -> ShowIf<Self, F> {
        ShowIf {
            inner: self,
            pred,
            hidden_style: Style::new(),
        }
    }
}

impl<State, Msg, W, F> Widget<State, Msg> for ShowIf<W, F>
where
    W: Widget<State, Msg>,
    F: Fn(&State) -> bool,
{
    fn widget_style(&self) -> &Style {
        self.inner.widget_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        if (self.pred)(state) {
            self.inner.measure(state, available, ctx)
        } else {
            Size::ZERO
        }
    }

    fn focus_count(&self, state: &State) -> usize {
        if (self.pred)(state) {
            self.inner.focus_count(state)
        } else {
            0
        }
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if (self.pred)(state) {
            self.inner.render(state, rect, ctx)
        } else {
            Ok(())
        }
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if (self.pred)(state) {
            self.inner.render_overlay(state, rect, ctx)
        } else {
            Ok(())
        }
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if (self.pred)(state) {
            self.inner.handle_event(state, rect, event, ctx)
        } else {
            EventResult::Ignored
        }
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if (self.pred)(state) {
            self.inner.handle_overlay_event(state, rect, event, ctx)
        } else {
            EventResult::Ignored
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.inner.tick(dt_ms)
    }
}

/// Builds the root DeskHub OS widget tree wrapped in a global `ToastOverlay`.
pub fn build_root() -> impl Widget<DeskHubState, Msg> {
    let page_router = Router::with_depth(|s: &DeskHubState| (s.page, s.page.depth()))
        .transition(PageTransition::SlideHorizontal)
        .page(Page::Home, home::build_home_page())
        .page(Page::Launcher, launcher::build_launcher_page())
        .page(Page::SettingsList, settings::build_settings_list_page())
        .page(
            Page::SettingsEthernet,
            settings::ethernet::build_ethernet_page(),
        )
        .page(Page::SettingsWifi, settings::wifi::build_wifi_page())
        .page(
            Page::SettingsBrightness,
            settings::display::build_brightness_page(),
        )
        .page(Page::SettingsTheme, settings::display::build_theme_page())
        .page(
            Page::SettingsLanguage,
            settings::language::build_language_page(),
        )
        .page(Page::SettingsNtp, settings::ntp::build_ntp_page())
        .page(Page::About, about::build_about_page())
        .width(480.px())
        .height(244.px());

    let shell = Container::new(
        Column::new()
            .cross_align(CrossAlign::Stretch)
            .children((status_bar::build_status_bar(), page_router)),
    )
    .bg(ColorToken::Background);

    ToastOverlay::new(shell, |s: &DeskHubState| &s.toasts)
}
