//! Horizontally swipeable App Launcher (`Carousel`) with crisp `Alpha4` `Image` icons + localized text.

use crate::i18n::t;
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
    title: fn(&DeskHubState) -> &str,
    subtitle: fn(&DeskHubState) -> &str,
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
                DynamicLabel::new(title).text_token(ColorToken::Text),
                DynamicLabel::new(subtitle).text_token(ColorToken::TextMuted),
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
        |s| t!(s.locale(), page_settings),
        |s| t!(s.locale(), launcher_settings_sub),
    );
    let about_card = app_card(
        icons::ICON_ABOUT,
        Color::rgb(52, 211, 153),
        |s| t!(s.locale(), page_about),
        |s| t!(s.locale(), launcher_about_sub),
    );
    let clock_card = app_card(
        icons::ICON_CLOCK,
        Color::rgb(251, 191, 36),
        |s| t!(s.locale(), launcher_clock),
        |s| t!(s.locale(), launcher_clock_sub),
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
                Row::new().main_align(MainAlign::Center).children((
                    DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), launcher_hint))
                        .text_token(ColorToken::TextMuted),
                )),
            )),
    )
    .padding(Edges::xy(8, 6))
    .width(480.px())
    .height(244.px())
}
