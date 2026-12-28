//! Embassy async network task for `ra6m3-deskhub`:
//! - Mutually-exclusive `NetMode` (`Off` / `Ethernet` / `Wifi`)
//! - 250 ms Ethernet PHY hotplug state machine (instant unplug/replug detection + Toast)
//! - Board-level RW007 SPI WiFi (`scan`, `join`, `rssi`, L2 Ethernet over SPI)
//! - Unified `smoltcp` TCP/IP stack (DHCP / Static IP / NTP / HTTP :80) on BOTH Ethernet & WiFi

pub mod protocol;
pub mod wifi_phy;

use crate::net::protocol::{
    build_ntp_request, parse_http_request, parse_ntp_response, unix_to_datetime, HttpAction,
    StackBuf, UTC_PLUS_8_SECS,
};
use crate::net::wifi_phy::WifiPhy;
use crate::state::{with_state, NotifyKind, WifiApInfo, MAX_WIFI_APS};
use crate::storage::{IpMode, NetMode};
use core::fmt::Write as _;
use embassy_time::{Duration, Instant as EmbassyInstant, Timer as EmbassyTimer};
use hmi_board_bsp::{Rw007, Rw007Event};
use ra6m3_hal::adc::Adc;
use ra6m3_hal::ethernet::{Ethernet, EthernetBuffers};
use rtt_target::rprintln;
use smoltcp::iface::{Config as IfaceConfig, Interface, SocketSet, SocketStorage};
use smoltcp::socket::{dhcpv4, tcp, udp};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, IpAddress, IpCidr, IpEndpoint, Ipv4Address};

/// Static DMA descriptor rings + frame buffers for RA6M3 Ethernet.
pub static mut ETH_BUFS: EthernetBuffers<4, 4> = EthernetBuffers::new();

/// Public NTP servers (Aliyun NTP + NIST NTP — direct IPv4 so no DNS needed).
const NTP_SERVERS: [Ipv4Address; 2] = [
    Ipv4Address::new(182, 92, 12, 11), // ntp.aliyun.com
    Ipv4Address::new(129, 6, 15, 28),  // time-a-g.nist.gov
];

fn clear_interface_ip(iface: &mut Interface) {
    iface.update_ip_addrs(|addrs| addrs.clear());
    iface.routes_mut().remove_default_ipv4_route();
}

fn apply_static_ip(iface: &mut Interface, ip: [u8; 4], prefix: u8, gw: [u8; 4]) {
    iface.update_ip_addrs(|addrs| {
        addrs.clear();
        let _ = addrs.push(IpCidr::new(
            IpAddress::v4(ip[0], ip[1], ip[2], ip[3]),
            prefix.clamp(8, 30),
        ));
    });
    let _ = iface
        .routes_mut()
        .add_default_ipv4_route(Ipv4Address::new(gw[0], gw[1], gw[2], gw[3]));
}

/// Runs the DeskHub networking stack (Ethernet OR WiFi, mutually exclusive) as an Embassy task.
#[embassy_executor::task]
pub async fn net_task(
    mut eth: Ethernet<'static, 4, 4>,
    mac: [u8; 6],
    wifi_opt: Option<Rw007<'static>>,
) {
    rprintln!(
        "[NET] Task started: ETH MAC={:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X} PHY={} | WiFi={}",
        mac[0],
        mac[1],
        mac[2],
        mac[3],
        mac[4],
        mac[5],
        eth.phy_addr(),
        if wifi_opt.is_some() { "RW007 READY" } else { "NOT DETECTED" }
    );

    let mut adc1 = Adc::<1>::new();
    let mut wifi_phy = wifi_opt.map(WifiPhy::new);
    with_state(|s| {
        s.wifi_hw_ready = wifi_phy.is_some();
    });

    let mut eth_cfg = IfaceConfig::new(EthernetAddress(mac).into());
    eth_cfg.random_seed = 0xD35C_0603;
    let mut eth_iface = Interface::new(eth_cfg, &mut eth, Instant::from_millis(0));

    let mut wifi_iface = wifi_phy.as_mut().map(|w| {
        let wmac = w.inner.mac();
        let mut cfg = IfaceConfig::new(EthernetAddress(wmac).into());
        cfg.random_seed = 0x5257_0007;
        Interface::new(cfg, w, Instant::from_millis(0))
    });

    // Shared sockets (reused by whichever interface is active — Ethernet OR WiFi!)
    let mut dhcp_sock = dhcpv4::Socket::new();
    dhcp_sock.set_outgoing_options(&[]);

    let mut http_rx = [0u8; 1024];
    let mut http_tx = [0u8; 2048];
    let http_sock = tcp::Socket::new(
        tcp::SocketBuffer::new(&mut http_rx[..]),
        tcp::SocketBuffer::new(&mut http_tx[..]),
    );

    let mut ntp_rx_meta = [udp::PacketMetadata::EMPTY; 2];
    let mut ntp_rx_buf = [0u8; 128];
    let mut ntp_tx_meta = [udp::PacketMetadata::EMPTY; 2];
    let mut ntp_tx_buf = [0u8; 128];
    let mut ntp_sock = udp::Socket::new(
        udp::PacketBuffer::new(&mut ntp_rx_meta[..], &mut ntp_rx_buf[..]),
        udp::PacketBuffer::new(&mut ntp_tx_meta[..], &mut ntp_tx_buf[..]),
    );
    let _ = ntp_sock.bind(12300);

    let mut storage = [SocketStorage::EMPTY; 3];
    let mut sockets = SocketSet::new(&mut storage[..]);
    let dhcp_handle = sockets.add(dhcp_sock);
    let http_handle = sockets.add(http_sock);
    let ntp_handle = sockets.add(ntp_sock);

    let mut last_link_poll_ms = 0u64;
    let mut last_sec_tick = 0u64;
    let mut last_ntp_try = 0u64;
    let mut ntp_server_idx = 0usize;
    let mut prev_link_up = false;
    let mut prev_net_mode = NetMode::Off;
    let mut wifi_auto_tried = false;
    let mut req_buf = [0u8; 384];

    loop {
        let now_ms = EmbassyInstant::now().as_millis();
        let now_secs = now_ms / 1000;

        // 1. Snapshot configuration & pending user requests
        let (
            net_mode,
            eth_ip_mode,
            static_ip,
            static_prefix,
            static_gw,
            cfg_dirty,
            manual_ntp,
            wifi_scan_req,
            wifi_join_req,
            saved_ssid,
            saved_ssid_len,
            saved_pass,
            saved_pass_len,
        ) = with_state(|s| {
            let d = s.net_config_dirty;
            s.net_config_dirty = false;
            let n = s.ntp_sync_requested;
            s.ntp_sync_requested = false;
            let ws = s.wifi_scan_requested;
            s.wifi_scan_requested = false;
            let wj = s.wifi_join_requested;
            s.wifi_join_requested = false;
            (
                s.cfg.net_mode,
                s.cfg.eth_ip_mode,
                s.cfg.static_ip,
                s.cfg.static_prefix,
                s.cfg.static_gw,
                d,
                n,
                ws,
                wj,
                s.cfg.wifi_ssid,
                s.cfg.wifi_ssid_len,
                s.cfg.wifi_pass,
                s.cfg.wifi_pass_len,
            )
        });

        // 2. Apply mode transitions (Off / Ethernet / Wifi)
        if cfg_dirty || net_mode != prev_net_mode {
            prev_net_mode = net_mode;
            clear_interface_ip(&mut eth_iface);
            if let Some(wi) = wifi_iface.as_mut() {
                clear_interface_ip(wi);
            }
            sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).reset();

            match net_mode {
                NetMode::Off => {
                    if let Some(w) = wifi_phy.as_mut() {
                        let _ = w.inner.disconnect();
                    }
                    with_state(|s| {
                        s.has_ip = false;
                        s.ip = [0; 4];
                        s.wifi_connected = false;
                    });
                }
                NetMode::Ethernet => {
                    if let Some(w) = wifi_phy.as_mut() {
                        let _ = w.inner.disconnect();
                    }
                    if eth_ip_mode == IpMode::Static && prev_link_up {
                        apply_static_ip(&mut eth_iface, static_ip, static_prefix, static_gw);
                        with_state(|s| {
                            s.ip = static_ip;
                            s.has_ip = true;
                            s.wifi_connected = false;
                        });
                    } else {
                        with_state(|s| {
                            s.has_ip = false;
                            s.ip = [0; 4];
                            s.wifi_connected = false;
                        });
                    }
                }
                NetMode::Wifi => {
                    with_state(|s| {
                        s.has_ip = false;
                        s.ip = [0; 4];
                    });
                    // Trigger initial scan so WiFi list is populated immediately
                    if let Some(w) = wifi_phy.as_mut() {
                        with_state(|s| {
                            s.wifi_scanning = true;
                            s.wifi_ap_count = 0;
                        });
                        let res = w.inner.start_scan();
                        rprintln!("[WIFI] Initial start_scan -> {:?}", res);
                    }
                }
            }
        }

        // 3. Handle WiFi scan / join requests & poll RW007 events
        if net_mode == NetMode::Wifi {
            if let Some(w) = wifi_phy.as_mut() {
                if wifi_scan_req {
                    with_state(|s| {
                        s.wifi_scanning = true;
                        s.wifi_ap_count = 0;
                    });
                    let res = w.inner.start_scan();
                    rprintln!("[WIFI] Manual start_scan -> {:?}", res);
                    if res.is_err() {
                        with_state(|s| {
                            s.wifi_scanning = false;
                            s.push_toast(NotifyKind::Error, "WiFi Scan Failed");
                        });
                    }
                }
                if wifi_join_req && saved_ssid_len > 0 {
                    wifi_auto_tried = true;
                    let ssid =
                        core::str::from_utf8(&saved_ssid[..saved_ssid_len as usize]).unwrap_or("");
                    let pass =
                        core::str::from_utf8(&saved_pass[..saved_pass_len as usize]).unwrap_or("");
                    // Look up scanned AP's exact security, channel, and BSSID
                    let matched = with_state(|s| {
                        (0..s.wifi_ap_count)
                            .find(|&i| s.wifi_aps[i].ssid_str() == ssid)
                            .map(|i| {
                                (
                                    s.wifi_aps[i].security,
                                    s.wifi_aps[i].channel,
                                    s.wifi_aps[i].bssid,
                                )
                            })
                    });
                    let (sec, ch, bssid) = matched.unwrap_or((0x0040_0004, -1, [0u8; 6]));
                    let res = w.inner.join_with_info(ssid, pass, sec, ch, bssid);
                    rprintln!(
                        "[WIFI] Join '{}' sec=0x{:08X} ch={} bssid={:02X?} pass_len={} -> {:?}",
                        ssid,
                        sec,
                        ch,
                        bssid,
                        pass.len(),
                        res
                    );
                }

                // Drain up to 4 pending RW007 SPI packets per tick
                for _ in 0..4 {
                    let ev = w.poll_event();
                    let meta = w.inner.take_last_rx_meta();
                    if meta.0 == 5 && meta.1 == 7 {
                        rprintln!("[WIFI] CMD_JOIN RESP: len={} result={}", meta.2, meta.3);
                    }
                    match ev {
                        Rw007Event::None => {
                            if meta.0 == 0 {
                                break;
                            }
                        }
                        Rw007Event::ScanReport(ap) => {
                            if ap.ssid_len > 0 {
                                rprintln!(
                                    "[WIFI] AP: {} ({} dBm) sec=0x{:08X} ch={}",
                                    ap.ssid_str(),
                                    ap.rssi,
                                    ap.security,
                                    ap.channel
                                );
                                with_state(|s| {
                                    // Deduplicate by SSID
                                    let exists = (0..s.wifi_ap_count)
                                        .any(|i| s.wifi_aps[i].ssid_str() == ap.ssid_str());
                                    if !exists && s.wifi_ap_count < MAX_WIFI_APS {
                                        let idx = s.wifi_ap_count;
                                        s.wifi_aps[idx] = WifiApInfo {
                                            ssid: ap.ssid,
                                            ssid_len: ap.ssid_len,
                                            rssi: ap.rssi,
                                            secured: ap.secured,
                                            security: ap.security,
                                            channel: ap.channel,
                                            bssid: ap.bssid,
                                        };
                                        s.wifi_ap_count += 1;
                                    }
                                });
                            }
                        }
                        Rw007Event::ScanDone => {
                            rprintln!("[WIFI] ScanDone");
                            let should_auto_join = with_state(|s| {
                                s.wifi_scanning = false;
                                s.push_toast(NotifyKind::Success, "WiFi Scan Done");
                                !s.wifi_connected && s.cfg.wifi_ssid_len > 0
                            });
                            if should_auto_join && !wifi_auto_tried {
                                wifi_auto_tried = true;
                                with_state(|s| s.wifi_join_requested = true);
                            }
                        }
                        Rw007Event::Connected => {
                            rprintln!("[WIFI] Connected! Starting DHCP...");
                            sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).reset();
                            let _ = w.inner.request_rssi();
                            with_state(|s| {
                                s.wifi_connected = true;
                                s.has_ip = false;
                                s.config_dirty = true; // Save verified WiFi credentials to DataFlash
                                s.push_toast(NotifyKind::Info, "WiFi Connected - DHCP...");
                            });
                        }
                        Rw007Event::ConnectFailed => {
                            rprintln!("[WIFI] ConnectFailed (wrong password or auth error)");
                            let _ = w.inner.disconnect(); // Stop RW007 background retries
                            with_state(|s| {
                                s.wifi_connected = false;
                                s.has_ip = false;
                                s.push_toast(NotifyKind::Error, "Wrong Password / Auth Failed");
                            });
                        }
                        Rw007Event::Disconnected => {
                            if let Some(wi) = wifi_iface.as_mut() {
                                clear_interface_ip(wi);
                            }
                            sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).reset();
                            with_state(|s| {
                                s.wifi_connected = false;
                                s.has_ip = false;
                                s.ip = [0; 4];
                                s.push_toast(NotifyKind::Error, "WiFi Disconnected");
                            });
                        }
                        Rw007Event::Rssi(dbm) => {
                            with_state(|s| {
                                s.wifi_rssi = dbm;
                            });
                        }
                    }
                }
            } else if wifi_scan_req {
                with_state(|s| {
                    s.wifi_scanning = false;
                    s.push_toast(NotifyKind::Warning, "RW007 Not Detected");
                });
            }
        }

        // 4. Fast 250 ms Ethernet PHY link state machine
        if now_ms.saturating_sub(last_link_poll_ms) >= 250 {
            last_link_poll_ms = now_ms;
            let link = eth.poll_link();
            let link_up = link.is_up();
            let link_100m = matches!(
                link,
                ra6m3_hal::ethernet::phy::LinkStatus::Up100Full
                    | ra6m3_hal::ethernet::phy::LinkStatus::Up100Half
            );

            if net_mode == NetMode::Ethernet && link_up != prev_link_up {
                if !link_up {
                    rprintln!("[NET] Ethernet cable UNPLUGGED");
                    clear_interface_ip(&mut eth_iface);
                    sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).reset();
                    with_state(|s| {
                        s.eth_link_up = false;
                        s.eth_link_100m = false;
                        s.has_ip = false;
                        s.ip = [0; 4];
                        s.push_toast(NotifyKind::Error, "Ethernet Unplugged");
                    });
                } else {
                    rprintln!("[NET] Ethernet cable PLUGGED ({:?})", link);
                    if eth_ip_mode == IpMode::Static {
                        apply_static_ip(&mut eth_iface, static_ip, static_prefix, static_gw);
                        with_state(|s| {
                            s.eth_link_up = true;
                            s.eth_link_100m = link_100m;
                            s.ip = static_ip;
                            s.has_ip = true;
                            s.push_toast(NotifyKind::Success, "Ethernet Static IP Ready");
                        });
                    } else {
                        clear_interface_ip(&mut eth_iface);
                        sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).reset();
                        with_state(|s| {
                            s.eth_link_up = true;
                            s.eth_link_100m = link_100m;
                            s.has_ip = false;
                            s.push_toast(NotifyKind::Info, "Cable Plugged - DHCP...");
                        });
                    }
                }
            } else {
                with_state(|s| {
                    s.eth_link_up = link_up;
                    s.eth_link_100m = link_100m;
                });
            }
            prev_link_up = link_up;
        }

        // 5. 1-second housekeeping: local clock tick + die temp + periodic WiFi RSSI
        if now_secs > last_sec_tick {
            let elapsed = now_secs - last_sec_tick;
            last_sec_tick = now_secs;
            let temp_dc = adc1.read_temperature_deci_c();
            with_state(|s| {
                s.temp_deci_c = temp_dc;
                s.uptime_secs = now_secs as u32;
                s.unix_secs = s.unix_secs.saturating_add(elapsed);
            });
            if net_mode == NetMode::Wifi && now_secs % 5 == 0 {
                if let Some(w) = wifi_phy.as_mut() {
                    if w.inner.is_connected() {
                        let _ = w.inner.request_rssi();
                    }
                }
            }
        }

        // 6. Poll active smoltcp interface (Ethernet OR WiFi)
        let timestamp = Instant::from_millis(now_ms as i64);
        let active_iface: Option<(&mut Interface, bool)> = match net_mode {
            NetMode::Ethernet if prev_link_up => {
                let _ = eth_iface.poll(timestamp, &mut eth, &mut sockets);
                Some((&mut eth_iface, eth_ip_mode == IpMode::Dhcp))
            }
            NetMode::Wifi => {
                if let (Some(wi), Some(wp)) = (wifi_iface.as_mut(), wifi_phy.as_mut()) {
                    if wp.inner.is_connected() {
                        let _ = wi.poll(timestamp, wp, &mut sockets);
                        Some((wi, true))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        };

        if let Some((iface, use_dhcp)) = active_iface {
            // 6a. DHCPv4
            if use_dhcp {
                if let Some(ev) = sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).poll() {
                    match ev {
                        dhcpv4::Event::Configured(cfg) => {
                            let ip_octets = cfg.address.address().octets();
                            iface.update_ip_addrs(|addrs| {
                                addrs.clear();
                                let _ = addrs.push(IpCidr::Ipv4(cfg.address));
                            });
                            if let Some(router) = cfg.router {
                                let _ = iface.routes_mut().add_default_ipv4_route(router);
                            }
                            rprintln!("[NET] DHCP IP={}", cfg.address);
                            let mut toast_buf = StackBuf::<40>::new();
                            let _ = write!(
                                toast_buf,
                                "Online: {}.{}.{}.{}",
                                ip_octets[0], ip_octets[1], ip_octets[2], ip_octets[3]
                            );
                            with_state(|s| {
                                s.ip = ip_octets;
                                s.has_ip = true;
                                s.push_toast(NotifyKind::Success, toast_buf.as_str());
                            });
                        }
                        dhcpv4::Event::Deconfigured => {
                            clear_interface_ip(iface);
                            with_state(|s| {
                                s.has_ip = false;
                                s.ip = [0; 4];
                            });
                        }
                    }
                }
            }

            // 6b. SNTP client
            let (has_ip, ntp_synced) = with_state(|s| (s.has_ip, s.ntp_synced));
            if manual_ntp && !has_ip {
                with_state(|s| {
                    s.ntp_syncing = false;
                    s.push_toast(NotifyKind::Warning, "No Network for NTP");
                });
            }
            if has_ip
                && (manual_ntp
                    || (!ntp_synced && now_secs >= last_ntp_try + 5)
                    || (ntp_synced && now_secs >= last_ntp_try + 3600))
            {
                let ntp_sock = sockets.get_mut::<udp::Socket>(ntp_handle);
                if ntp_sock.can_send() {
                    let server = NTP_SERVERS[ntp_server_idx % NTP_SERVERS.len()];
                    ntp_server_idx = ntp_server_idx.wrapping_add(1);
                    let pkt = build_ntp_request();
                    if ntp_sock
                        .send_slice(&pkt, IpEndpoint::new(IpAddress::Ipv4(server), 123))
                        .is_ok()
                    {
                        last_ntp_try = now_secs;
                        if manual_ntp {
                            with_state(|s| {
                                s.ntp_syncing = true;
                            });
                        }
                    }
                }
            }

            {
                let ntp_sock = sockets.get_mut::<udp::Socket>(ntp_handle);
                if ntp_sock.can_recv() {
                    let mut rx = [0u8; 64];
                    if let Ok((n, _)) = ntp_sock.recv_slice(&mut rx) {
                        if let Some(unix) = parse_ntp_response(&rx[..n]) {
                            let dt = unix_to_datetime(unix, UTC_PLUS_8_SECS as i64);
                            rprintln!(
                                "[NTP] Synced: {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                                dt.year,
                                dt.month,
                                dt.day,
                                dt.hour,
                                dt.minute,
                                dt.second
                            );
                            with_state(|s| {
                                s.unix_secs = unix;
                                s.ntp_synced = true;
                                if s.ntp_syncing {
                                    s.ntp_syncing = false;
                                    s.push_toast(NotifyKind::Success, "NTP Time Synced!");
                                }
                            });
                        }
                    }
                }
            }

            // 6c. HTTP Web Console server (:80)
            {
                let http_sock = sockets.get_mut::<tcp::Socket>(http_handle);
                if !http_sock.is_open() {
                    let _ = http_sock.listen(80);
                }
                if http_sock.can_recv() {
                    if let Ok(n) = http_sock.recv_slice(&mut req_buf) {
                        let req_str = core::str::from_utf8(&req_buf[..n]).unwrap_or("");
                        let action = parse_http_request(req_str);
                        with_state(|s| {
                            s.http_requests = s.http_requests.wrapping_add(1);
                            match action {
                                HttpAction::ToggleLed => {
                                    s.led_on = !s.led_on;
                                    s.hw_dirty = true;
                                }
                                HttpAction::ToggleTheme => {
                                    s.cfg.dark_mode = !s.cfg.dark_mode;
                                    s.theme_dirty = true;
                                    s.config_dirty = true;
                                }
                                HttpAction::SetBacklight(v) => {
                                    s.cfg.backlight_pct = v.clamp(15, 100);
                                    s.hw_dirty = true;
                                    s.config_dirty = true;
                                }
                                HttpAction::SetMemo(_, _) | HttpAction::Index => {}
                            }
                        });

                        let snap = with_state(|s| s.clone());
                        let dt = unix_to_datetime(snap.unix_secs, UTC_PLUS_8_SECS as i64);
                        let mut body = StackBuf::<1024>::new();
                        let _ = write!(
                            body,
                            "<!doctype html><html><head><meta charset=utf-8><title>RA6M3 DeskHub</title></head>\
                            <body style='font-family:sans-serif;background:#0f172a;color:#e2e8f0;padding:20px'>\
                            <h2>RA6M3 DeskHub OS</h2>\
                            <p>Time: {:04}-{:02}-{:02} {:02}:{:02}:{:02} | IP: {}.{}.{}.{}</p>\
                            <p>Temp: {}.{} C | Backlight: {}% | Theme: {}</p>\
                            <p><a href='/theme' style='color:#38bdf8'>Toggle Theme</a> | \
                            <a href='/bl?val=100' style='color:#38bdf8'>BL 100%</a> | \
                            <a href='/bl?val=50' style='color:#38bdf8'>BL 50%</a></p>\
                            </body></html>",
                            dt.year,
                            dt.month,
                            dt.day,
                            dt.hour,
                            dt.minute,
                            dt.second,
                            snap.ip[0],
                            snap.ip[1],
                            snap.ip[2],
                            snap.ip[3],
                            snap.temp_deci_c / 10,
                            (snap.temp_deci_c % 10).abs(),
                            snap.cfg.backlight_pct,
                            if snap.cfg.dark_mode { "Dark" } else { "Light" }
                        );
                        let mut resp = StackBuf::<1400>::new();
                        let _ = write!(
                            resp,
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body.as_str()
                        );
                        let _ = http_sock.send_slice(resp.as_str().as_bytes());
                        http_sock.close();
                    }
                } else if http_sock.state() == tcp::State::CloseWait {
                    http_sock.close();
                }
            }
        } else if manual_ntp {
            with_state(|s| {
                s.ntp_syncing = false;
                s.push_toast(NotifyKind::Warning, "Network Offline");
            });
        }

        EmbassyTimer::after(Duration::from_millis(5)).await;
    }
}
