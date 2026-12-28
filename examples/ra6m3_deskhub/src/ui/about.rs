//! About page displaying RA6M3 HMI-Board hardware, network, and runtime info.

use crate::i18n::t;
use crate::state::DeskHubState;
use crate::storage::NetMode;
use crate::ui::Msg;
use core::fmt::Write as _;
use easy_ui_core::prelude::*;

const INFO_CARD: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(10)
    .padding(Edges::all(10));

fn info_row(
    label: fn(&DeskHubState) -> &str,
    val_widget: impl Widget<DeskHubState, Msg>,
) -> impl Widget<DeskHubState, Msg> {
    Row::new()
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            DynamicLabel::new(label).text_token(ColorToken::TextMuted),
            val_widget,
        ))
}

/// Builds the About board information page.
pub fn build_about_page() -> impl Widget<DeskHubState, Msg> {
    let left = Container::new(
        Column::new()
            .gap(8.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), about_hardware))
                    .text_token(ColorToken::Primary),
                info_row(
                    |s| t!(s.locale(), about_board),
                    Label::new("HMI-Board").text_token(ColorToken::Text),
                ),
                info_row(
                    |s| t!(s.locale(), about_mcu),
                    Label::new("R7FA6M3AH").text_token(ColorToken::Text),
                ),
                info_row(
                    |s| t!(s.locale(), about_clock),
                    Label::new("120 MHz PLL").text_token(ColorToken::Text),
                ),
                info_row(
                    |s| t!(s.locale(), about_gpu),
                    Label::new("TES D/AVE 2D").text_token(ColorToken::Text),
                ),
                info_row(
                    |s| t!(s.locale(), about_lcd),
                    Label::new("480x272 60Hz").text_token(ColorToken::Text),
                ),
                info_row(
                    |s| t!(s.locale(), about_temp),
                    FormatLabel::<DeskHubState, 12>::new(|s, buf| {
                        let _ = write!(
                            buf,
                            "{}.{} C",
                            s.temp_deci_c / 10,
                            (s.temp_deci_c % 10).abs()
                        );
                    })
                    .text_token(ColorToken::Text),
                ),
            )),
    )
    .style(INFO_CARD)
    .width(224.px())
    .height(216.px());

    let right = Container::new(
        Column::new()
            .gap(8.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                DynamicLabel::new(|s: &DeskHubState| t!(s.locale(), about_system))
                    .text_token(ColorToken::Primary),
                info_row(
                    |s| t!(s.locale(), about_mode),
                    DynamicLabel::new(|s: &DeskHubState| match s.cfg.net_mode {
                        NetMode::Off => t!(s.locale(), about_offline),
                        NetMode::Ethernet => t!(s.locale(), page_ethernet),
                        NetMode::Wifi => t!(s.locale(), page_wifi),
                    })
                    .text_token(ColorToken::Text),
                ),
                info_row(
                    |s| t!(s.locale(), eth_static_ip),
                    FormatLabel::<DeskHubState, 18>::new(|s, buf| {
                        if s.has_ip {
                            let _ =
                                write!(buf, "{}.{}.{}.{}", s.ip[0], s.ip[1], s.ip[2], s.ip[3]);
                        } else {
                            let _ = write!(buf, "---");
                        }
                    })
                    .text_token(ColorToken::Text),
                ),
                Row::new()
                    .main_align(MainAlign::SpaceBetween)
                    .cross_align(CrossAlign::Center)
                    .children((
                        Label::new("MAC").text_token(ColorToken::TextMuted),
                        FormatLabel::<DeskHubState, 18>::new(|s, buf| {
                            let m = s.mac;
                            let _ = write!(
                                buf,
                                "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                                m[0], m[1], m[2], m[3], m[4], m[5]
                            );
                        })
                        .text_token(ColorToken::Text),
                    )),
                info_row(
                    |s| t!(s.locale(), about_flash),
                    Label::new("64KB DataFlash").text_token(ColorToken::Text),
                ),
                info_row(
                    |s| t!(s.locale(), about_uptime),
                    FormatLabel::<DeskHubState, 12>::new(|s, buf| {
                        let _ = write!(buf, "{} s", s.uptime_secs);
                    })
                    .text_token(ColorToken::Text),
                ),
            )),
    )
    .style(INFO_CARD)
    .width(224.px())
    .height(216.px());

    Container::new(
        Row::new()
            .gap(12.px())
            .main_align(MainAlign::Center)
            .cross_align(CrossAlign::Center)
            .children((left, right)),
    )
    .padding(Edges::xy(10, 12))
    .width(480.px())
    .height(244.px())
}
