//! `ra6m3-deskhub` — Mini-OS Smart Display on Renesas RA6M3 HMI-Board
//!
//! - Android-style Status Bar (dynamic Ethernet hollow/solid & WiFi RSSI icons + Toasts)
//! - Minimalist Home Clock -> Swipeable App Launcher -> Settings (x5) & About
//! - Mutually-exclusive Ethernet / WiFi with 250 ms hotplug state machine & DHCP/Static IP
//! - Automatic Data Flash persistence (`0x4010_0000`, CRC32-verified)

#![no_std]
#![no_main]

mod i18n;
mod net;
mod state;
mod storage;
mod ui;

use easy_ui::prelude::{Dave2dFramebuffer, Ra6m3Dave2d};
use easy_ui_core::prelude::*;
use embassy_executor::Spawner;
use embassy_time::Instant as EmbassyInstant;
use hmi_board_bsp::{HmiBoard, HmiFramebuffer, LCD_HEIGHT, LCD_PIXELS, LCD_WIDTH, TouchEvent};
use panic_rtt_target as _;
use rtt_target::{rprintln, rtt_init_print};
use state::{with_state, NotifyKind};
use storage::{flash_store, parse_ipv4, IpMode, NetMode};
use ui::{build_root, Msg};

// Explicit `embassy-stm32`-style interrupt binding
ra6m3_hal::bind_interrupts!(struct Irqs {
    IEL0 => ra6m3_hal::time_driver::InterruptHandler;
    IEL1 => ra6m3_hal::glcdc::InterruptHandler;
});

/// Primary 480×272 RGB565 framebuffer in `RAM` (64-byte aligned, ~255 KB).
static mut FB_A: HmiFramebuffer = HmiFramebuffer::new();
/// Secondary 480×272 RGB565 framebuffer in dedicated `VRAM` (`0x1FFE_0000`, 256 KB).
const FB_B_ADDR: usize = 0x1FFE_0000;

#[inline]
unsafe fn fb_b_slice_mut() -> &'static mut [u16; LCD_PIXELS] {
    unsafe { &mut *(FB_B_ADDR as *mut [u16; LCD_PIXELS]) }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    rtt_init_print!();
    rprintln!("=========================================================");
    rprintln!("  RA6M3 DeskHub OS — 60FPS Dave2D + Embassy + DataFlash");
    rprintln!("=========================================================");

    // 1. One-line HMI-Board initialization + Embassy 1 MHz time driver
    let mut board = HmiBoard::init();
    ra6m3_hal::time_driver::init(Irqs, &board.clocks);

    // 2. Load persisted settings from RA6M3 internal 64 KB Data Flash
    let loaded_cfg = flash_store::load(&board.clocks);
    rprintln!(
        "[FLASH] Loaded: net={:?} ip={:?} bl={}% dark={} ssid='{}' pass_len={}",
        loaded_cfg.net_mode,
        loaded_cfg.eth_ip_mode,
        loaded_cfg.backlight_pct,
        loaded_cfg.dark_mode,
        loaded_cfg.wifi_ssid_str(),
        loaded_cfg.wifi_pass_len
    );
    with_state(|s| s.apply_loaded_config(loaded_cfg));

    // 3. Initialize Ethernet + onboard RW007 WiFi (non-fatal if module absent) and spawn net_task
    let mac = [0x02, 0x00, 0x52, 0x41, 0xD3, 0x5C];
    let eth_bufs = unsafe { &mut *core::ptr::addr_of_mut!(net::ETH_BUFS) };
    let eth = board.ethernet(eth_bufs, mac);
    let wifi_bufs = unsafe { &mut *core::ptr::addr_of_mut!(net::wifi_phy::WIFI_BUFS) };
    let wifi_opt = match board.wifi(wifi_bufs) {
        Ok(w) => {
            rprintln!(
                "[WIFI] RW007 ready! MAC={:02X?} int=0x{:02X} s1={:02X?} s2={:02X?}",
                w.mac(),
                w.last_int_flags(),
                w.last_stage1(),
                w.last_stage2()
            );
            Some(w)
        }
        Err(()) => {
            rprintln!("[WIFI] RW007 not detected (continuing with Ethernet)");
            None
        }
    };
    spawner.spawn(net::net_task(eth, mac, wifi_opt)).unwrap();

    // 4. Initialize LED, PWM Backlight, GT911 Touch, and Dave2D GPU
    board.led.set_high();
    let mut bl_pwm = board.backlight_pwm();
    let init_bl = with_state(|s| s.cfg.backlight_pct);
    bl_pwm.set_duty_percent(init_bl);

    let mut touch = board.touch().expect("GT911 touch init failed");
    let mut d2_backend = Ra6m3Dave2d::new();
    rprintln!("[UI] GT911 & Dave2D ready (HWREV=0x{:08X})", d2_backend.hw_revision());

    let fb_a: &'static mut [u16; LCD_PIXELS] =
        unsafe { &mut (*core::ptr::addr_of_mut!(FB_A)).data };
    let fb_b: &'static mut [u16; LCD_PIXELS] = unsafe { fb_b_slice_mut() };
    fb_a.fill(0);
    fb_b.fill(0);

    let fb_a_addr = fb_a.as_ptr() as u32;
    let fb_b_addr = fb_b.as_ptr() as u32;

    // 5. Build Easy UI DeskHub OS app with persisted theme
    let init_dark = with_state(|s| s.cfg.dark_mode);
    let mut app = App::with_fonts(
        build_root(),
        if init_dark { Theme::dark() } else { Theme::light() },
        ui::font::DeskHubFont::load(),
    );
    app.set_focus_ring(FocusRingStyle::None);
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));
    let mapper = DefaultInputMapper;

    // Initial render into FB_A before enabling GLCDC
    let snap = with_state(|s| s.clone());
    {
        let mut renderer = Dave2dFramebuffer::new(
            fb_a,
            LCD_WIDTH as u32,
            LCD_HEIGHT as u32,
            &mut d2_backend,
        );
        let Ok(()) = app.render(&snap, &mut renderer);
    }

    let mut glcdc = board.display(fb_a_addr);
    glcdc.enable_vsync_interrupt(Irqs);
    glcdc.wait_vsync_async().await;
    rprintln!("[UI] Double-buffered GLCDC active (60 FPS async VSYNC)!");

    let mut back_is_b = true;
    let mut was_pressed = false;
    let mut last_pos = Point::new(0, 0);
    let mut last_frame_ms = EmbassyInstant::now().as_millis();

    loop {
        // 1. Poll GT911 capacitive touch
        if let Ok(ev) = touch.poll_touch() {
            let raw_input = match (was_pressed, ev) {
                (false, TouchEvent::Pressed(pt)) => {
                    was_pressed = true;
                    last_pos = Point::new(pt.x as i32, pt.y as i32);
                    Some(RawInput::Touch {
                        pos: last_pos,
                        state: TouchState::Down,
                    })
                }
                (true, TouchEvent::Pressed(pt)) => {
                    last_pos = Point::new(pt.x as i32, pt.y as i32);
                    Some(RawInput::Touch {
                        pos: last_pos,
                        state: TouchState::Move,
                    })
                }
                (true, TouchEvent::Released) => {
                    was_pressed = false;
                    Some(RawInput::Touch {
                        pos: last_pos,
                        state: TouchState::Up,
                    })
                }
                _ => None,
            };

            if let Some(input) = raw_input {
                let mut snap = with_state(|s| s.clone());
                let msg = app.handle_raw_input(&mut snap, input, &mapper);
                // Sync any `TextInput` edits back into shared state
                with_state(|s| {
                    s.static_ip_buf = snap.static_ip_buf;
                    s.static_gw_buf = snap.static_gw_buf;
                    s.wifi_pass_buf = snap.wifi_pass_buf;
                });

                if let Some(msg) = msg {
                    handle_ui_msg(msg);
                }
            }
        }

        // 2. Step timing + toast animations + drain pending toasts + apply HW/theme/Flash saves
        let now_ms = EmbassyInstant::now().as_millis();
        let dt_ms = now_ms.saturating_sub(last_frame_ms).min(200) as u32;
        last_frame_ms = now_ms;
        if dt_ms > 0 {
            app.tick(dt_ms);
        }

        let (state_snap, theme_change, cfg_to_save) = with_state(|s| {
            s.drain_pending_toast();
            if dt_ms > 0 {
                s.toasts.tick(dt_ms);
            }
            if s.hw_dirty {
                if s.led_on {
                    board.led.set_high();
                } else {
                    board.led.set_low();
                }
                bl_pwm.set_duty_percent(s.cfg.backlight_pct);
                s.hw_dirty = false;
            }
            let theme_change = if s.theme_dirty {
                s.theme_dirty = false;
                Some(s.cfg.dark_mode)
            } else {
                None
            };
            let cfg_to_save = if s.config_dirty {
                s.config_dirty = false;
                Some(s.cfg.clone())
            } else {
                None
            };
            (s.clone(), theme_change, cfg_to_save)
        });

        if let Some(dark) = theme_change {
            app.set_theme(if dark { Theme::dark() } else { Theme::light() });
        }

        if let Some(cfg) = cfg_to_save {
            match flash_store::save(&board.clocks, &cfg) {
                Ok(()) => {
                    rprintln!("[FLASH] Settings persisted to Data Flash");
                }
                Err(()) => {
                    rprintln!("[FLASH] Save failed!");
                    with_state(|s| s.push_toast(NotifyKind::Error, "Flash Save Failed"));
                }
            }
        }

        // 3. Render into off-screen back buffer with Dave2D GPU
        let (back_fb, back_addr) = if back_is_b {
            (&mut *fb_b, fb_b_addr)
        } else {
            (&mut *fb_a, fb_a_addr)
        };
        {
            let mut renderer = Dave2dFramebuffer::new(
                back_fb,
                LCD_WIDTH as u32,
                LCD_HEIGHT as u32,
                &mut d2_backend,
            );
            let Ok(()) = app.render(&state_snap, &mut renderer);
        }

        // 4. Async VSYNC swap — yields CPU to `net_task` while waiting for VSYNC
        glcdc.swap_framebuffer_async(back_addr).await;
        back_is_b = !back_is_b;
    }
}

/// Processes strongly-typed UI messages and enforces mutual exclusion & persistence.
fn handle_ui_msg(msg: Msg) {
    rprintln!("[UI] Msg -> {:?}", msg);
    with_state(|s| match msg {
        Msg::Go(page) => {
            s.wifi_modal_open = false;
            s.page = page;
        }
        Msg::Back => {
            if s.wifi_modal_open {
                s.wifi_modal_open = false;
            } else if let Some(parent) = s.page.parent() {
                s.page = parent;
            }
        }
        Msg::ActivateLauncher(idx) => {
            s.wifi_modal_open = false;
            s.page = match idx {
                0 => state::Page::SettingsList,
                1 => state::Page::About,
                _ => state::Page::Home,
            };
        }
        Msg::OpenSetting(idx) => {
            s.wifi_modal_open = false;
            s.page = match idx {
                0 => state::Page::SettingsEthernet,
                1 => state::Page::SettingsWifi,
                2 => state::Page::SettingsBrightness,
                3 => state::Page::SettingsTheme,
                4 => state::Page::SettingsLanguage,
                _ => state::Page::SettingsNtp,
            };
        }
        Msg::SetEthEnabled(on) => {
            s.cfg.net_mode = if on { NetMode::Ethernet } else { NetMode::Off };
            s.wifi_connected = false;
            s.net_config_dirty = true;
            s.config_dirty = true;
            s.push_toast(
                NotifyKind::Info,
                if on { "Ethernet Enabled" } else { "Ethernet Disabled" },
            );
        }
        Msg::SetEthIpMode(idx) => {
            s.cfg.eth_ip_mode = if idx == 1 { IpMode::Static } else { IpMode::Dhcp };
            s.net_config_dirty = true;
            s.config_dirty = true;
            s.push_toast(
                NotifyKind::Info,
                if idx == 1 { "Mode: Static IP" } else { "Mode: DHCP" },
            );
        }
        Msg::ApplyStaticIp => {
            let ip_ok = parse_ipv4(s.static_ip_buf.as_str());
            let gw_ok = parse_ipv4(s.static_gw_buf.as_str());
            match (ip_ok, gw_ok) {
                (Some(ip), Some(gw)) => {
                    s.cfg.static_ip = ip;
                    s.cfg.static_gw = gw;
                    s.cfg.eth_ip_mode = IpMode::Static;
                    s.net_config_dirty = true;
                    s.config_dirty = true;
                    s.push_toast(NotifyKind::Success, "Static IP Saved");
                }
                _ => {
                    s.push_toast(NotifyKind::Error, "Invalid IPv4 Format");
                }
            }
        }
        Msg::SetWifiEnabled(on) => {
            s.cfg.net_mode = if on { NetMode::Wifi } else { NetMode::Off };
            s.wifi_modal_open = false;
            if on {
                s.wifi_scan_requested = true;
            } else {
                s.wifi_connected = false;
                s.wifi_ap_count = 0;
            }
            s.net_config_dirty = true;
            s.config_dirty = true;
            s.push_toast(
                NotifyKind::Info,
                if on { "WiFi Enabled (Eth Off)" } else { "WiFi Disabled" },
            );
        }
        Msg::RefreshWifi => {
            if !s.is_wifi_enabled() {
                s.push_toast(NotifyKind::Warning, "Enable WiFi First");
            } else {
                s.wifi_scan_requested = true;
                s.push_toast(NotifyKind::Info, "Scanning WiFi...");
            }
        }
        Msg::SelectWifiAp(idx) => {
            if idx < s.wifi_ap_count {
                let ap = s.wifi_aps[idx].clone();
                let tapped_ssid = ap.ssid_str();
                if tapped_ssid == s.cfg.wifi_ssid_str() && s.cfg.wifi_pass_len > 0 {
                    // Already saved in DataFlash — reconnect directly without re-entering password!
                    s.wifi_modal_open = false;
                    s.wifi_join_requested = true;
                    s.push_toast(NotifyKind::Info, "Reconnecting Saved WiFi...");
                } else {
                    s.set_pending_wifi_ssid(tapped_ssid);
                    s.wifi_pass_buf.clear();
                    s.wifi_modal_open = true;
                    s.push_toast(NotifyKind::Info, "Enter WiFi Password");
                }
            }
        }
        Msg::CancelWifiModal => {
            s.wifi_modal_open = false;
        }
        Msg::ConfirmWifiJoin => {
            let ssid_len = s.pending_wifi_ssid_len;
            let ssid_arr = s.pending_wifi_ssid;
            let ssid = core::str::from_utf8(&ssid_arr[..(ssid_len as usize).min(32)]).unwrap_or("");
            let pass_buf = s.wifi_pass_buf;
            s.cfg.set_wifi_credentials(ssid, pass_buf.as_str());
            s.wifi_modal_open = false;
            s.wifi_join_requested = true;
            // Persist credentials only after RW007 confirms `Connected`!
            s.push_toast(NotifyKind::Info, "Connecting to WiFi...");
        }
        Msg::SetBacklight(val) => {
            s.cfg.backlight_pct = val.clamp(15, 100) as u8;
            s.hw_dirty = true;
            s.config_dirty = true;
        }
        Msg::SetTheme(dark) => {
            s.cfg.dark_mode = dark;
            s.theme_dirty = true;
            s.config_dirty = true;
            s.push_toast(
                NotifyKind::Success,
                if dark { "Theme: Dark (Saved)" } else { "Theme: Light (Saved)" },
            );
        }
        Msg::SetLocale(idx) => {
            let loc = i18n::Locale::from_u8(idx as u8);
            s.cfg.locale = loc as u8;
            s.config_dirty = true;
            s.push_toast(NotifyKind::Success, i18n::t!(loc, lang_saved_toast));
        }
        Msg::TriggerNtpSync => {
            s.ntp_sync_requested = true;
            s.push_toast(NotifyKind::Info, "Syncing NTP...");
        }
    });
}
