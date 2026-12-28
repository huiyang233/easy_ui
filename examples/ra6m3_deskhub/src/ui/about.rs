//! About page displaying RA6M3 HMI-Board hardware, network, and runtime info.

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
    label: &'static str,
    val_widget: impl Widget<DeskHubState, Msg>,
) -> impl Widget<DeskHubState, Msg> {
    Row::new()
        .main_align(MainAlign::SpaceBetween)
        .cross_align(CrossAlign::Center)
        .children((
            Label::new(label).text_token(ColorToken::TextMuted),
            val_widget,
        ))
}

/// Builds the About board information page.
pub fn build_about_page() -> impl Widget<DeskHubState, Msg> {
    let left = Container::new(
        Column::new()
            .gap(10.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                Label::new("Hardware").text_token(ColorToken::Primary),
                info_row("Board", Label::new("HMI-Board").text_token(ColorToken::Text)),
                info_row("MCU", Label::new("R7FA6M3AH").text_token(ColorToken::Text)),
                info_row("Clock", Label::new("120 MHz PLL").text_token(ColorToken::Text)),
                info_row("GPU", Label::new("TES D/AVE 2D").text_token(ColorToken::Text)),
                info_row("LCD", Label::new("480x272 60Hz").text_token(ColorToken::Text)),
                info_row(
                    "Temp",
                    FormatLabel::<DeskHubState, 12>::new(|s, buf| {
                        let _ = write!(buf, "{}.{} C", s.temp_deci_c / 10, (s.temp_deci_c % 10).abs());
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
            .gap(10.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                Label::new("System & Network").text_token(ColorToken::Primary),
                info_row(
                    "Mode",
                    FormatLabel::<DeskHubState, 12>::new(|s, buf| {
                        let _ = write!(
                            buf,
                            "{}",
                            match s.cfg.net_mode {
                                NetMode::Off => "Offline",
                                NetMode::Ethernet => "Ethernet",
                                NetMode::Wifi => "WiFi",
                            }
                        );
                    })
                    .text_token(ColorToken::Text),
                ),
                info_row(
                    "IP",
                    FormatLabel::<DeskHubState, 18>::new(|s, buf| {
                        if s.has_ip {
                            let _ = write!(buf, "{}.{}.{}.{}", s.ip[0], s.ip[1], s.ip[2], s.ip[3]);
                        } else {
                            let _ = write!(buf, "---");
                        }
                    })
                    .text_token(ColorToken::Text),
                ),
                info_row(
                    "MAC",
                    FormatLabel::<DeskHubState, 18>::new(|s, buf| {
                        let m = s.mac;
                        let _ = write!(
                            buf,
                            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                            m[0], m[1], m[2], m[3], m[4], m[5]
                        );
                    })
                    .text_token(ColorToken::Text),
                ),
                info_row(
                    "Flash",
                    Label::new("64KB DataFlash").text_token(ColorToken::Text),
                ),
                info_row(
                    "Uptime",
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
    .padding(Edges::all(10))
    .width(480.px())
    .height(244.px())
}
