//! Display settings sub-pages: Screen Brightness (PWM) and Theme (Light / Dark).

use crate::state::DeskHubState;
use crate::ui::Msg;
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
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            Button::new("25%")
                .on_click(Msg::SetBacklight(25))
                .width(90.px())
                .height(32.px()),
            Button::new("50%")
                .on_click(Msg::SetBacklight(50))
                .width(90.px())
                .height(32.px()),
            Button::new("75%")
                .on_click(Msg::SetBacklight(75))
                .width(90.px())
                .height(32.px()),
            Button::new("100%")
                .on_click(Msg::SetBacklight(100))
                .width(90.px())
                .height(32.px()),
        ));

    Container::new(
        Container::new(
            Column::new()
                .gap(16.px())
                .cross_align(CrossAlign::Stretch)
                .children((
                    Row::new()
                        .main_align(MainAlign::SpaceBetween)
                        .cross_align(CrossAlign::Center)
                        .children((
                            Label::new("Backlight PWM").text_token(ColorToken::Text),
                            FormatLabel::<DeskHubState, 10>::new(|s, buf| {
                                let _ = write!(buf, "{}%", s.cfg.backlight_pct);
                            })
                            .text_token(ColorToken::Primary),
                        )),
                    Slider::new(|s: &DeskHubState| i32::from(s.cfg.backlight_pct), 15, 100)
                        .step(5)
                        .on_change(Msg::SetBacklight),
                    presets,
                    Label::new("Changes are automatically saved to Data Flash.")
                        .text_token(ColorToken::TextMuted),
                )),
        )
        .style(PANEL),
    )
    .padding(Edges::all(16))
    .width(480.px())
    .height(244.px())
}

/// Builds the Theme sub-page (Light / Dark selector, persisted to Data Flash).
pub fn build_theme_page() -> impl Widget<DeskHubState, Msg> {
    let dark_card = Container::new(
        Column::new()
            .gap(12.px())
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((
                Label::new("Dark Mode").text_token(ColorToken::Text),
                Label::new("Low glare, high contrast").text_token(ColorToken::TextMuted),
                Button::new("Use Dark")
                    .on_click(Msg::SetTheme(true))
                    .width(120.px())
                    .height(34.px()),
            )),
    )
    .style(PANEL)
    .width(206.px())
    .height(148.px());

    let light_card = Container::new(
        Column::new()
            .gap(12.px())
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((
                Label::new("Light Mode").text_token(ColorToken::Text),
                Label::new("Crisp daytime visibility").text_token(ColorToken::TextMuted),
                Button::new("Use Light")
                    .on_click(Msg::SetTheme(false))
                    .width(120.px())
                    .height(34.px()),
            )),
    )
    .style(PANEL)
    .width(206.px())
    .height(148.px());

    Container::new(
        Column::new()
            .gap(12.px())
            .cross_align(CrossAlign::Center)
            .children((
                Row::new()
                    .gap(16.px())
                    .main_align(MainAlign::Center)
                    .children((dark_card, light_card)),
                FormatLabel::<DeskHubState, 32>::new(|s, buf| {
                    let _ = write!(
                        buf,
                        "Active Theme: {} (Persisted)",
                        if s.cfg.dark_mode { "Dark" } else { "Light" }
                    );
                })
                .text_token(ColorToken::Primary),
            )),
    )
    .padding(Edges::all(16))
    .width(480.px())
    .height(244.px())
}
