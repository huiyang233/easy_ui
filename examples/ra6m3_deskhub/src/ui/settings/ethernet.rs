//! Ethernet settings sub-page: Enable switch, DHCP/Static IP dropdown, and Static IP editor.

use crate::i18n::{TextKey, t};
use crate::state::DeskHubState;
use crate::storage::IpMode;
use crate::ui::{LocaleButton, Msg, ShowIfExt};
use core::fmt::Write as _;
use easy_ui_core::prelude::*;

const PANEL: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(10)
    .padding(Edges::all(10));

static IP_MODE_OPTIONS: &[&str] = &["DHCP", "Static IP"];

/// Builds the Ethernet Settings page.
pub fn build_ethernet_page() -> impl Widget<DeskHubState, Msg> {
    let enable_row = Row::new()
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            Row::new()
                .gap(8.px())
                .cross_align(CrossAlign::Center)
                .children((
                    Switch::new(|s: &DeskHubState| s.is_eth_enabled())
                        .on_toggle(Msg::SetEthEnabled),
                    DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), eth_enable))
                        .text_token(ColorToken::Text),
                )),
            FormatLabel::<DeskHubState, 32>::new(|s, buf| {
                let loc = s.locale();
                if !s.is_eth_enabled() {
                    let _ = write!(buf, "{}", t!(loc, eth_disabled));
                } else if !s.eth_link_up {
                    let _ = write!(buf, "{}", t!(loc, eth_no_cable));
                } else if s.has_ip {
                    let _ = write!(buf, "{}.{}.{}.{}", s.ip[0], s.ip[1], s.ip[2], s.ip[3]);
                } else {
                    let _ = write!(buf, "{}", t!(loc, eth_acquiring));
                }
            })
            .text_token(ColorToken::Primary),
        ));

    let mode_row = Row::new()
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), eth_ip_mode))
                .text_token(ColorToken::Text),
            Select::new(IP_MODE_OPTIONS, |s: &DeskHubState| {
                match s.cfg.eth_ip_mode {
                    IpMode::Dhcp => 0,
                    IpMode::Static => 1,
                }
            })
            .on_change(Msg::SetEthIpMode)
            .width(160.px()),
        ));

    let static_panel = Container::new(
        Column::new()
            .gap(8.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                Row::new()
                    .main_align(MainAlign::SpaceBetween)
                    .cross_align(CrossAlign::Center)
                    .children((
                        DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), eth_static_ip))
                            .text_token(ColorToken::TextMuted),
                        TextInput::new(
                            |s: &DeskHubState| &s.static_ip_buf,
                            |s: &mut DeskHubState| &mut s.static_ip_buf,
                        )
                        .placeholder("192.168.6.200")
                        .keyboard_height(136.px())
                        .on_submit(Msg::ApplyStaticIp)
                        .width(200.px())
                        .height(28.px()),
                    )),
                Row::new()
                    .main_align(MainAlign::SpaceBetween)
                    .cross_align(CrossAlign::Center)
                    .children((
                        DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), eth_gateway))
                            .text_token(ColorToken::TextMuted),
                        TextInput::new(
                            |s: &DeskHubState| &s.static_gw_buf,
                            |s: &mut DeskHubState| &mut s.static_gw_buf,
                        )
                        .placeholder("192.168.6.1")
                        .keyboard_height(136.px())
                        .on_submit(Msg::ApplyStaticIp)
                        .width(200.px())
                        .height(28.px()),
                    )),
                Row::new().main_align(MainAlign::End).children((
                    LocaleButton::new(TextKey::EthSaveApply, Msg::ApplyStaticIp)
                        .width(126.px())
                        .height(28.px()),
                )),
            )),
    )
    .style(PANEL)
    .width(452.px())
    .visible_if(|s: &DeskHubState| s.is_static_ip());

    let dhcp_hint = Container::new(
        Column::new()
            .gap(6.px())
            .cross_align(CrossAlign::Start)
            .children((
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), eth_dhcp_title))
                    .text_token(ColorToken::Text),
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), eth_dhcp_desc))
                    .text_token(ColorToken::TextMuted),
            )),
    )
    .style(PANEL)
    .width(452.px())
    .visible_if(|s: &DeskHubState| !s.is_static_ip());

    let mode_body = Stack::new()
        .children((static_panel, dhcp_hint))
        .width(452.px())
        .height(132.px());

    Container::new(
        Column::new()
            .gap(10.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                Container::new(
                    Column::new()
                        .gap(10.px())
                        .cross_align(CrossAlign::Stretch)
                        .children((enable_row, mode_row)),
                )
                .style(PANEL)
                .width(452.px()),
                mode_body,
            )),
    )
    .padding(Edges::xy(14, 10))
    .width(480.px())
    .height(244.px())
}
