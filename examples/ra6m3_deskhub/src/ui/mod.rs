//! Root UI Shell for `ra6m3-deskhub`:
//! - Permanent Android-style Status Bar (`status_bar.rs`)
//! - Page Router (`Home`, `Launcher`, `Settings*`, `About`)
//! - Global non-blocking `ToastOverlay` for dynamic network & save notifications

pub mod about;
pub mod home;
pub mod icons;
pub mod launcher;
pub mod settings;
pub mod status_bar;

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
    TriggerNtpSync,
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
    let page_stack = Stack::new()
        .children((
            home::build_home_page().visible_if(|s: &DeskHubState| s.page == Page::Home),
            launcher::build_launcher_page()
                .visible_if(|s: &DeskHubState| s.page == Page::Launcher),
            settings::build_settings_list_page()
                .visible_if(|s: &DeskHubState| s.page == Page::SettingsList),
            settings::ethernet::build_ethernet_page()
                .visible_if(|s: &DeskHubState| s.page == Page::SettingsEthernet),
            settings::wifi::build_wifi_page()
                .visible_if(|s: &DeskHubState| s.page == Page::SettingsWifi),
            settings::display::build_brightness_page()
                .visible_if(|s: &DeskHubState| s.page == Page::SettingsBrightness),
            settings::display::build_theme_page()
                .visible_if(|s: &DeskHubState| s.page == Page::SettingsTheme),
            settings::ntp::build_ntp_page()
                .visible_if(|s: &DeskHubState| s.page == Page::SettingsNtp),
            about::build_about_page().visible_if(|s: &DeskHubState| s.page == Page::About),
        ))
        .width(480.px())
        .height(244.px());

    let shell = Container::new(
        Column::new()
            .cross_align(CrossAlign::Stretch)
            .children((status_bar::build_status_bar(), page_stack)),
    )
    .bg(ColorToken::Background);

    ToastOverlay::new(shell, |s: &DeskHubState| &s.toasts)
}
