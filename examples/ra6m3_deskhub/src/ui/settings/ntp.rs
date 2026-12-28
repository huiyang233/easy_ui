//! NTP Time Synchronization sub-page (status + single Sync button).

use crate::i18n::{TextKey, t};
use crate::net::protocol::{unix_to_datetime, UTC_PLUS_8_SECS};
use crate::state::DeskHubState;
use crate::ui::{LocaleButton, Msg};
use core::fmt::Write as _;
use easy_ui_core::prelude::*;

const PANEL: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(10)
    .padding(Edges::all(18));

/// Builds the NTP Sync sub-page.
pub fn build_ntp_page() -> impl Widget<DeskHubState, Msg> {
    Container::new(
        Container::new(
            Column::new()
                .gap(14.px())
                .cross_align(CrossAlign::Center)
                .main_align(MainAlign::Center)
                .children((
                    FormatLabel::<DeskHubState, 28>::new(|s, buf| {
                        let dt = unix_to_datetime(s.unix_secs, UTC_PLUS_8_SECS as i64);
                        let _ = write!(
                            buf,
                            "{:04}-{:02}-{:02}  {:02}:{:02}:{:02}",
                            dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
                        );
                    })
                    .text_token(ColorToken::Text),
                    DynamicLabel::new(|s: &DeskHubState| {
                        let loc = s.locale();
                        if s.ntp_syncing {
                            t!(loc, ntp_syncing)
                        } else if s.ntp_synced {
                            t!(loc, ntp_synced)
                        } else {
                            t!(loc, ntp_unsynced)
                        }
                    })
                    .text_token(ColorToken::TextMuted),
                    LocaleButton::new(TextKey::NtpSyncNow, Msg::TriggerNtpSync)
                        .width(150.px())
                        .height(38.px()),
                )),
        )
        .style(PANEL)
        .width(440.px())
        .height(204.px())
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center),
    )
    .padding(Edges::all(20))
    .width(480.px())
    .height(244.px())
}
