//! Settings menu list using full-width `CustomListView` (tap any row directly, no extra buttons).

pub mod display;
pub mod ethernet;
pub mod ntp;
pub mod wifi;

use crate::state::DeskHubState;
use crate::ui::Msg;
use easy_ui_core::prelude::*;

static SETTING_LABELS: [&str; 5] = [
    "Ethernet Settings",
    "WiFi Settings",
    "Screen Brightness",
    "Theme (Light / Dark)",
    "NTP Time Sync",
];

struct SettingRowPaint;

impl ListItemPaint<&'static str> for SettingRowPaint {
    fn paint_item<R: Renderer>(
        &self,
        item: &&'static str,
        _index: usize,
        focused: bool,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let size = p.size();
        let bg = p.theme().color(ColorToken::Surface);
        let fg = p.theme().color(ColorToken::Text);
        let accent = p.theme().color(ColorToken::Primary);
        let border = if focused {
            accent
        } else {
            p.theme().color(ColorToken::Border)
        };

        p.draw_rounded_rect(
            Rect::new(0, 0, size.width, size.height),
            8,
            Some(bg),
            Some((1, border)),
        )?;
        if focused {
            p.draw_rounded_rect(
                Rect::new(3, 7, 3, size.height.saturating_sub(14)),
                1,
                Some(accent),
                None,
            )?;
        }

        let ty = ((size.height as i32) - 8) / 2;
        p.draw_text(Point::new(14, ty), item, FontId(0), fg)?;
        p.draw_text(
            Point::new((size.width as i32) - 20, ty),
            ">",
            FontId(0),
            if focused { accent } else { p.theme().color(ColorToken::TextMuted) },
        )?;
        Ok(())
    }
}

/// Builds the full-width scrollable Settings List page with 5 entries.
pub fn build_settings_list_page() -> impl Widget<DeskHubState, Msg> {
    let list = CustomListView::new(|_s: &DeskHubState| &SETTING_LABELS[..], SettingRowPaint)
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
