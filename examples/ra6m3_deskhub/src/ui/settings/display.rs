//! Display settings sub-pages: Screen Brightness (PWM) and Theme (Light / Dark).

use crate::i18n::{TextKey, t};
use crate::state::DeskHubState;
use crate::ui::{LocaleButton, Msg};
use core::fmt::Write as _;
use easy_ui_core::prelude::*;

const PANEL: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(10)
    .padding(Edges::all(14));

/// Builds the Screen Brightness sub-page (15%..=100% hardware GPT PWM).
pub fn build_brightness_page() -> impl Widget<DeskHubState, Msg> {
    let presets = Row::new()
        .gap(12.px())
        .width(420.px())
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            Button::new("25%")
                .on_click(Msg::SetBacklight(25))
                .width(96.px())
                .height(34.px()),
            Button::new("50%")
                .on_click(Msg::SetBacklight(50))
                .width(96.px())
                .height(34.px()),
            Button::new("75%")
                .on_click(Msg::SetBacklight(75))
                .width(96.px())
                .height(34.px()),
            Button::new("100%")
                .on_click(Msg::SetBacklight(100))
                .width(96.px())
                .height(34.px()),
        ));

    Container::new(
        Container::new(
            Column::new()
                .gap(14.px())
                .width(420.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Row::new()
                        .width(420.px())
                        .main_align(MainAlign::SpaceBetween)
                        .cross_align(CrossAlign::Center)
                        .children((
                            DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), disp_pwm))
                                .text_token(ColorToken::Text),
                            FormatLabel::<DeskHubState, 10>::new(|s, buf| {
                                let _ = write!(buf, "{}%", s.cfg.backlight_pct);
                            })
                            .text_token(ColorToken::Primary),
                        )),
                    Slider::new(|s: &DeskHubState| i32::from(s.cfg.backlight_pct), 15, 100)
                        .step(5)
                        .on_change(Msg::SetBacklight),
                    presets,
                    DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), disp_auto_save))
                        .text_token(ColorToken::TextMuted),
                )),
        )
        .style(PANEL)
        .width(448.px())
        .height(212.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center),
    )
    .padding(Edges::all(16))
    .width(480.px())
    .height(244.px())
}

/// Builds the Theme sub-page (Light / Dark selector, persisted to Data Flash).
pub fn build_theme_page() -> impl Widget<DeskHubState, Msg> {
    let dark_card = Container::new(
        Column::new()
            .gap(10.px())
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), theme_dark))
                    .text_token(ColorToken::Text),
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), theme_dark_desc))
                    .text_token(ColorToken::TextMuted),
                LocaleButton::new(TextKey::ThemeUseDark, Msg::SetTheme(true))
                    .width(120.px())
                    .height(34.px()),
            )),
    )
    .style(PANEL)
    .width(216.px())
    .height(152.px())
    .main_align(MainAlign::Center)
    .cross_align(CrossAlign::Center);

    let light_card = Container::new(
        Column::new()
            .gap(10.px())
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), theme_light))
                    .text_token(ColorToken::Text),
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), theme_light_desc))
                    .text_token(ColorToken::TextMuted),
                LocaleButton::new(TextKey::ThemeUseLight, Msg::SetTheme(false))
                    .width(120.px())
                    .height(34.px()),
            )),
    )
    .style(PANEL)
    .width(216.px())
    .height(152.px())
    .main_align(MainAlign::Center)
    .cross_align(CrossAlign::Center);

    Container::new(
        Column::new()
            .width(448.px())
            .gap(14.px())
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((
                Row::new()
                    .width(448.px())
                    .gap(16.px())
                    .main_align(MainAlign::Center)
                    .children((dark_card, light_card)),
                FormatLabel::<DeskHubState, 40>::new(|s, buf| {
                    let loc = s.locale();
                    let mode = if s.cfg.dark_mode {
                        t!(loc, theme_dark_name)
                    } else {
                        t!(loc, theme_light_name)
                    };
                    let _ = write!(buf, "{}: {}", t!(loc, theme_active), mode);
                })
                .text_token(ColorToken::Primary),
            )),
    )
    .padding(Edges::all(16))
    .width(480.px())
    .height(244.px())
}
