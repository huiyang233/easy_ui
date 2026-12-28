//! Settings menu list using full-width `CustomListView` (tap any row directly, no extra buttons).

pub mod display;
pub mod ethernet;
pub mod language;
pub mod ntp;
pub mod wifi;

use crate::i18n::{Locale, t};
use crate::state::DeskHubState;
use crate::ui::Msg;
use easy_ui_core::prelude::*;

const SETTING_LABELS: [[&str; 6]; Locale::COUNT] = [
    [
        t!(Locale::Zh, set_eth),
        t!(Locale::Zh, set_wifi),
        t!(Locale::Zh, set_brightness),
        t!(Locale::Zh, set_theme),
        t!(Locale::Zh, set_language),
        t!(Locale::Zh, set_ntp),
    ],
    [
        t!(Locale::En, set_eth),
        t!(Locale::En, set_wifi),
        t!(Locale::En, set_brightness),
        t!(Locale::En, set_theme),
        t!(Locale::En, set_language),
        t!(Locale::En, set_ntp),
    ],
    [
        t!(Locale::Ja, set_eth),
        t!(Locale::Ja, set_wifi),
        t!(Locale::Ja, set_brightness),
        t!(Locale::Ja, set_theme),
        t!(Locale::Ja, set_language),
        t!(Locale::Ja, set_ntp),
    ],
];

struct SettingRowPaint;

impl ListItemPaint<&'static str> for SettingRowPaint {
    fn paint_item<R: Renderer>(
        &self,
        item: &&'static str,
        _index: usize,
        _focused: bool,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let size = p.size();
        let bg = p.theme().color(ColorToken::Surface);
        let fg = p.theme().color(ColorToken::Text);
        let border = p.theme().color(ColorToken::Border);

        p.draw_rounded_rect(
            Rect::new(0, 0, size.width, size.height),
            8,
            Some(bg),
            Some((1, border)),
        )?;

        let ty = ((size.height as i32) - 14) / 2;
        p.draw_text(Point::new(14, ty), item, FontId(0), fg)?;
        p.draw_text(
            Point::new((size.width as i32) - 20, ty),
            ">",
            FontId(0),
            p.theme().color(ColorToken::TextMuted),
        )?;
        Ok(())
    }
}

/// Builds the full-width scrollable Settings List page with 6 localized entries.
pub fn build_settings_list_page() -> impl Widget<DeskHubState, Msg> {
    let list = CustomListView::new(
        |s: &DeskHubState| &SETTING_LABELS[s.locale() as usize][..],
        SettingRowPaint,
    )
    .item_height(38.px())
    .item_gap(6.px())
    .on_select(Msg::OpenSetting)
    .width(452.px())
    .height(224.px());

    Container::new(list)
        .padding(Edges::xy(14, 10))
        .width(480.px())
        .height(244.px())
}
