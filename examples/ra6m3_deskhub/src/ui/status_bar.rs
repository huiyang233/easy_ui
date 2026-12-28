//! Clean 3-zone Android/iOS-style top status bar (28 px) using `DynamicImage` (`Alpha4` icons).
//!
//! Balanced layout across 480 px (`10 + 110 + 240 + 110 + 10`):
//! - Left (110 px): `< Back` button (hidden on Home)
//! - Center (240 px): Page title (hidden on Home)
//! - Right (110 px): Mini clock `HH:MM` (hidden on Home) + Ethernet / WiFi icon (always far right)

use crate::net::protocol::{unix_to_datetime, UTC_PLUS_8_SECS};
use crate::state::{DeskHubState, Page};
use crate::ui::{icons, Msg, ShowIfExt};
use core::fmt::Write as _;
use easy_ui_core::prelude::*;

/// Builds the balanced 3-zone 28 px status bar shown at the top of every screen.
pub fn build_status_bar() -> impl Widget<DeskHubState, Msg> {
    // Left zone (110 px): `< Back` button
    let back_btn = Button::new("< Back")
        .on_click(Msg::Back)
        .width(62.px())
        .height(22.px())
        .visible_if(|s: &DeskHubState| s.page != Page::Home);

    let left_zone = Row::new()
        .main_align(MainAlign::Start)
        .cross_align(CrossAlign::Center)
        .width(110.px())
        .height(22.px())
        .children((back_btn,));

    // Center zone (240 px): Page title centered dead-middle
    let page_title = FormatLabel::<DeskHubState, 16>::new(|s, buf| {
        let _ = write!(buf, "{}", s.page.title());
    })
    .text_token(ColorToken::Text)
    .visible_if(|s: &DeskHubState| s.page != Page::Home);

    let center_zone = Row::new()
        .main_align(MainAlign::Center)
        .cross_align(CrossAlign::Center)
        .width(240.px())
        .height(22.px())
        .children((page_title,));

    // Right zone (110 px): Mini clock `HH:MM` + Network icon at far right
    let mini_clock = FormatLabel::<DeskHubState, 8>::new(|s, buf| {
        let dt = unix_to_datetime(s.unix_secs, UTC_PLUS_8_SECS as i64);
        let _ = write!(buf, "{:02}:{:02}", dt.hour, dt.minute);
    })
    .text_token(ColorToken::TextMuted)
    .visible_if(|s: &DeskHubState| s.page != Page::Home);

    let eth_hollow_icon = DynamicImage::new(|s: &DeskHubState| {
        if s.is_eth_enabled() && !s.eth_link_up {
            Some(icons::ICON_ETH_HOLLOW)
        } else {
            None
        }
    })
    .tint(ColorToken::TextMuted)
    .width(20.px())
    .height(20.px())
    .visible_if(|s: &DeskHubState| s.is_eth_enabled() && !s.eth_link_up);

    let eth_solid_icon = DynamicImage::new(|s: &DeskHubState| {
        if s.is_eth_enabled() && s.eth_link_up {
            Some(icons::ICON_ETH_SOLID)
        } else {
            None
        }
    })
    .tint(Color::rgb(52, 211, 153))
    .width(20.px())
    .height(20.px())
    .visible_if(|s: &DeskHubState| s.is_eth_enabled() && s.eth_link_up);

    let wifi_off_sig_icon = DynamicImage::new(|s: &DeskHubState| {
        if s.is_wifi_enabled() && !s.wifi_connected {
            Some(icons::ICON_WIFI_0)
        } else {
            None
        }
    })
    .tint(ColorToken::TextMuted)
    .width(20.px())
    .height(20.px())
    .visible_if(|s: &DeskHubState| s.is_wifi_enabled() && !s.wifi_connected);

    let wifi_sig_icon = DynamicImage::new(|s: &DeskHubState| {
        if s.is_wifi_enabled() && s.wifi_connected {
            Some(match s.wifi_bars() {
                4 => icons::ICON_WIFI_4,
                3 => icons::ICON_WIFI_3,
                2 => icons::ICON_WIFI_2,
                _ => icons::ICON_WIFI_1,
            })
        } else {
            None
        }
    })
    .tint(Color::rgb(52, 211, 153))
    .width(20.px())
    .height(20.px())
    .visible_if(|s: &DeskHubState| s.is_wifi_enabled() && s.wifi_connected);

    let net_icon_slot = Stack::new()
        .children((eth_hollow_icon, eth_solid_icon, wifi_off_sig_icon, wifi_sig_icon))
        .width(22.px())
        .height(20.px())
        .visible_if(|s: &DeskHubState| s.is_eth_enabled() || s.is_wifi_enabled());

    let right_zone = Row::new()
        .main_align(MainAlign::End)
        .cross_align(CrossAlign::Center)
        .gap(8.px())
        .width(110.px())
        .height(22.px())
        .children((mini_clock, net_icon_slot));

    Container::new(
        Row::new()
            .main_align(MainAlign::SpaceBetween)
            .cross_align(CrossAlign::Center)
            .children((left_zone, center_zone, right_zone)),
    )
    .bg(ColorToken::Surface)
    .padding(Edges::xy(10, 3))
    .width(480.px())
    .height(28.px())
}
