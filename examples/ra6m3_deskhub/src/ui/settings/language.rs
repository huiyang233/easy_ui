//! Language settings sub-page using strongly-typed `Radio` buttons bound directly to `Locale`.

use crate::i18n::{Locale, t};
use crate::state::DeskHubState;
use crate::ui::Msg;
use easy_ui_core::prelude::*;

const CARD_STYLE: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(10)
    .padding(Edges::xy(16, 12));

fn locale_radio_row(loc: Locale) -> impl Widget<DeskHubState, Msg> {
    Container::new(
        Row::new()
            .main_align(MainAlign::SpaceBetween)
            .cross_align(CrossAlign::Center)
            .children((
                Radio::new(loc.native_name(), loc, |s: &DeskHubState| s.locale())
                    .on_select(|l| Msg::SetLocale(l as usize)),
                Label::new(loc.code()).text_token(ColorToken::TextMuted),
            )),
    )
    .style(CARD_STYLE)
    .width(452.px())
    .height(44.px())
}

/// Builds the Language selector page with `Radio` buttons bound to `DeskHubState::locale()`.
pub fn build_language_page() -> impl Widget<DeskHubState, Msg> {
    let options = Column::new()
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            locale_radio_row(Locale::Zh),
            locale_radio_row(Locale::En),
            locale_radio_row(Locale::Ja),
        ));

    Container::new(
        Column::new()
            .gap(16.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                options,
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), lang_hint))
                    .text_token(ColorToken::TextMuted),
            )),
    )
    .padding(Edges::xy(14, 16))
    .width(480.px())
    .height(244.px())
}
