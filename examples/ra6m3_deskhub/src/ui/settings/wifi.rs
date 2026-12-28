//! WiFi settings sub-page: Enable switch + full-width scrollable `CustomListView` of scanned APs
//! (tap any WiFi row directly to open the password connect modal — no extra buttons!).

use crate::state::{DeskHubState, WifiApInfo};
use crate::ui::{Msg, ShowIfExt};
use core::fmt::Write as _;
use easy_ui_core::prelude::*;

const PANEL: Style = Style::new()
    .bg_token(ColorToken::Surface)
    .border(1, ColorValue::Token(ColorToken::Border))
    .radius(10)
    .padding(Edges::all(10));

struct WifiApRowPaint;

impl ListItemPaint<WifiApInfo> for WifiApRowPaint {
    fn paint_item<R: Renderer>(
        &self,
        ap: &WifiApInfo,
        _index: usize,
        focused: bool,
        p: &mut CanvasPainter<'_, R>,
    ) -> Result<(), R::Error> {
        let size = p.size();
        let bg = p.theme().color(ColorToken::Surface);
        let fg = p.theme().color(ColorToken::Text);
        let muted = p.theme().color(ColorToken::TextMuted);
        let accent = p.theme().color(ColorToken::Primary);
        let border = if focused {
            accent
        } else {
            p.theme().color(ColorToken::Border)
        };

        p.draw_rounded_rect(
            Rect::new(0, 0, size.width, size.height),
            6,
            Some(bg),
            Some((1, border)),
        )?;
        if focused {
            p.draw_rounded_rect(
                Rect::new(3, 6, 3, size.height.saturating_sub(12)),
                1,
                Some(accent),
                None,
            )?;
        }

        let ty = ((size.height as i32) - 8) / 2;
        // SSID on the left
        p.draw_text(Point::new(12, ty), ap.ssid_str(), FontId(0), fg)?;

        // Signal bars (4 vertical bars) + RSSI on the right
        let bars = ap.bars();
        let bx = (size.width as i32) - 86;
        let by_base = (size.height as i32) - 8;
        let bar_on = Color::rgb(52, 211, 153);
        let bar_off = Color::rgb(90, 100, 115);
        for b in 0..4u8 {
            let bh = 4 + (b as i32) * 3;
            let col = if b < bars { bar_on } else { bar_off };
            p.fill_rect(
                Rect::new(bx + (b as i32) * 5, by_base - bh, 3, bh as u32),
                col,
            )?;
        }

        let mut rssi_buf = TextBuf::<12>::new();
        let _ = write!(rssi_buf, "{}dBm", ap.rssi);
        p.draw_text(Point::new((size.width as i32) - 58, ty), rssi_buf.as_str(), FontId(0), muted)?;

        Ok(())
    }
}

/// Builds the full-width WiFi Settings page.
pub fn build_wifi_page() -> impl Widget<DeskHubState, Msg> {
    let header_bar = Container::new(
        Row::new()
            .main_align(MainAlign::SpaceBetween)
            .cross_align(CrossAlign::Center)
            .children((
                Switch::new(|s: &DeskHubState| s.is_wifi_enabled())
                    .label("Enable WiFi")
                    .on_toggle(Msg::SetWifiEnabled),
                Button::new("Refresh")
                    .on_click(Msg::RefreshWifi)
                    .width(84.px())
                    .height(28.px()),
            )),
    )
    .style(PANEL)
    .width(452.px());

    let off_or_empty_prompt = Container::new(
        Column::new()
            .gap(10.px())
            .cross_align(CrossAlign::Center)
            .main_align(MainAlign::Center)
            .children((
                FormatLabel::<DeskHubState, 40>::new(|s, buf| {
                    if !s.is_wifi_enabled() {
                        let _ = write!(buf, "WiFi is OFF — enable or tap Refresh");
                    } else if s.wifi_scanning {
                        let _ = write!(buf, "Scanning nearby WiFi networks...");
                    } else if !s.wifi_hw_ready {
                        let _ = write!(buf, "RW007 module not detected");
                    } else {
                        let _ = write!(buf, "No networks found — tap Refresh");
                    }
                })
                .text_token(ColorToken::TextMuted),
                Button::new("Refresh")
                    .on_click(Msg::RefreshWifi)
                    .width(120.px())
                    .height(30.px()),
            )),
    )
    .style(PANEL)
    .width(452.px())
    .height(162.px())
    .visible_if(|s: &DeskHubState| {
        !s.wifi_modal_open && (!s.is_wifi_enabled() || s.wifi_ap_count == 0)
    });

    let ap_list = CustomListView::new(
        |s: &DeskHubState| &s.wifi_aps[..s.wifi_ap_count],
        WifiApRowPaint,
    )
    .item_height(34.px())
    .item_gap(4.px())
    .empty_text("No WiFi networks found")
    .on_select(Msg::SelectWifiAp)
    .width(452.px())
    .height(162.px())
    .visible_if(|s: &DeskHubState| {
        s.is_wifi_enabled() && !s.wifi_modal_open && s.wifi_ap_count > 0
    });

    let password_panel = Container::new(
        Column::new()
            .gap(10.px())
            .cross_align(CrossAlign::Stretch)
            .children((
                FormatLabel::<DeskHubState, 36>::new(|s, buf| {
                    let _ = write!(buf, "Connect to: {}", s.pending_wifi_ssid_str());
                })
                .text_token(ColorToken::Primary),
                TextInput::new(
                    |s: &DeskHubState| &s.wifi_pass_buf,
                    |s: &mut DeskHubState| &mut s.wifi_pass_buf,
                )
                .placeholder("Enter WiFi password...")
                .keyboard_height(136.px())
                .on_submit(Msg::ConfirmWifiJoin)
                .height(30.px()),
                Row::new()
                    .main_align(MainAlign::End)
                    .gap(10.px())
                    .children((
                        Button::new("Cancel")
                            .on_click(Msg::CancelWifiModal)
                            .width(84.px())
                            .height(28.px()),
                        Button::new("Connect")
                            .on_click(Msg::ConfirmWifiJoin)
                            .width(96.px())
                            .height(28.px()),
                    )),
            )),
    )
    .style(PANEL)
    .width(452.px())
    .visible_if(|s: &DeskHubState| s.wifi_modal_open);

    let body_stack = Stack::new()
        .children((off_or_empty_prompt, ap_list, password_panel))
        .width(452.px())
        .height(162.px());

    Container::new(
        Column::new()
            .gap(8.px())
            .cross_align(CrossAlign::Stretch)
            .children((header_bar, body_stack)),
    )
    .padding(Edges::xy(14, 10))
    .width(480.px())
    .height(244.px())
}
