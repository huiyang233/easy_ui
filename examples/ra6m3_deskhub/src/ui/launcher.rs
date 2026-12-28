//! Horizontally swipeable App Launcher (`Carousel`) with crisp `Alpha4` `Image` icons + text.

use crate::state::DeskHubState;
use crate::ui::{icons, Msg};
use easy_ui_core::prelude::*;

const LAUNCHER_CARD: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(14)
    .padding(Edges::all(14));

fn app_card(
    icon: ImageData<'static>,
    tint: Color,
    title: &'static str,
    subtitle: &'static str,
) -> impl Widget<DeskHubState, Msg> {
    Container::new(
        Column::new()
            .gap(8.px())
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((
                Image::new(icon)
                    .tint(tint)
                    .width(48.px())
                    .height(48.px()),
                Label::new(title).text_token(ColorToken::Text),
                Label::new(subtitle).text_token(ColorToken::TextMuted),
            )),
    )
    .style(LAUNCHER_CARD)
    .main_align(MainAlign::Center)
    .cross_align(CrossAlign::Center)
    .width(196.px())
    .height(172.px())
}

/// Builds the horizontally swipeable Launcher page (tap centered card to open).
pub fn build_launcher_page() -> impl Widget<DeskHubState, Msg> {
    let settings_card = app_card(
        icons::ICON_SETTINGS,
        Color::rgb(56, 189, 248),
        "Settings",
        "Net, WiFi, Display",
    );
    let about_card = app_card(
        icons::ICON_ABOUT,
        Color::rgb(52, 211, 153),
        "About",
        "RA6M3 HMI-Board",
    );
    let clock_card = app_card(
        icons::ICON_CLOCK,
        Color::rgb(251, 191, 36),
        "Clock",
        "Back to Home",
    );

    Container::new(
        Column::new()
            .gap(4.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                Carousel::<DeskHubState, Msg>::new()
                    .card_size(196.px(), 172.px())
                    .slot_step(214.px())
                    .show_dots(true)
                    .direct_nav(true)
                    .on_activate(Msg::ActivateLauncher)
                    .children((settings_card, about_card, clock_card))
                    .width(464.px())
                    .height(210.px()),
                Row::new()
                    .main_align(MainAlign::Center)
                    .children((Label::new("Swipe left/right, tap card to open")
                        .text_token(ColorToken::TextMuted),)),
            )),
    )
    .padding(Edges::xy(8, 6))
    .width(480.px())
    .height(244.px())
}
