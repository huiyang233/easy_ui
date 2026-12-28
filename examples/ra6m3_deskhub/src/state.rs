//! Shared thread-safe DeskHub OS state synchronized between the Embassy network task
//! and the 60 FPS Dave2D Easy UI task.

use crate::i18n::{Locale, t};
use crate::storage::{DeskHubConfig, IpMode, NetMode};
#[cfg(target_arch = "arm")]
use core::cell::RefCell;
use core::fmt::Write as _;
#[cfg(target_arch = "arm")]
use critical_section::Mutex;
use easy_ui_core::prelude::{TextBuf, ToastLevel, ToastManager, ToastPolicy};

/// Active screen in the Mini-OS navigation hierarchy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// Minimalist full-screen digital clock (tap to open Launcher).
    Home,
    /// Horizontally swipeable app launcher (`Settings`, `About`).
    Launcher,
    /// Settings menu list (Ethernet, WiFi, Brightness, Theme, NTP).
    SettingsList,
    /// Ethernet settings (On/Off switch, DHCP/Static dropdown, Static IP editor).
    SettingsEthernet,
    /// WiFi settings (On/Off switch, Scan/Refresh, AP list, Password modal).
    SettingsWifi,
    /// Screen brightness PWM slider (15%–100%).
    SettingsBrightness,
    /// Light / Dark theme selector.
    SettingsTheme,
    /// System display language selector (`Locale::ALL`).
    SettingsLanguage,
    /// NTP status + single Sync button.
    SettingsNtp,
    /// About board & hardware info page.
    About,
}

impl Page {
    /// Returns the navigation stack depth for `Router` push/pop slide direction.
    pub const fn depth(self) -> usize {
        match self {
            Self::Home => 1,
            Self::Launcher => 2,
            Self::SettingsList | Self::About => 3,
            Self::SettingsEthernet
            | Self::SettingsWifi
            | Self::SettingsBrightness
            | Self::SettingsTheme
            | Self::SettingsLanguage
            | Self::SettingsNtp => 4,
        }
    }

    /// Returns the parent page for the status bar `← Back` button.
    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::Home => None,
            Self::Launcher => Some(Self::Home),
            Self::SettingsList | Self::About => Some(Self::Launcher),
            Self::SettingsEthernet
            | Self::SettingsWifi
            | Self::SettingsBrightness
            | Self::SettingsTheme
            | Self::SettingsLanguage
            | Self::SettingsNtp => Some(Self::SettingsList),
        }
    }

    pub const fn title(self, locale: Locale) -> &'static str {
        match self {
            Self::Home => t!(locale, page_home),
            Self::Launcher => t!(locale, page_launcher),
            Self::SettingsList => t!(locale, page_settings),
            Self::SettingsEthernet => t!(locale, page_ethernet),
            Self::SettingsWifi => t!(locale, page_wifi),
            Self::SettingsBrightness => t!(locale, page_brightness),
            Self::SettingsTheme => t!(locale, page_theme),
            Self::SettingsLanguage => t!(locale, page_language),
            Self::SettingsNtp => t!(locale, page_ntp),
            Self::About => t!(locale, page_about),
        }
    }
}

/// Which text field is currently being edited by the on-screen VirtualKeyboard modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTarget {
    None,
    StaticIp,
    StaticGw,
    WifiPassword,
}

/// Severity level for dynamic status notifications (maps to `easy_ui_core::ToastLevel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Pending toast notification emitted by `net_task` or UI actions.
#[derive(Clone)]
pub struct PendingToast {
    pub kind: NotifyKind,
    pub msg: [u8; 40],
    pub len: usize,
}

impl PendingToast {
    pub const fn empty() -> Self {
        Self {
            kind: NotifyKind::Info,
            msg: [0u8; 40],
            len: 0,
        }
    }

    pub fn from_str(kind: NotifyKind, text: &str) -> Self {
        let mut t = Self::empty();
        t.kind = kind;
        let b = text.as_bytes();
        let n = b.len().min(t.msg.len());
        t.msg[..n].copy_from_slice(&b[..n]);
        t.len = n;
        t
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.msg[..self.len]).unwrap_or("")
    }
}

/// Single WiFi Access Point entry returned by RW007 scan.
#[derive(Clone)]
pub struct WifiApInfo {
    pub ssid: [u8; 32],
    pub ssid_len: u8,
    pub rssi: i8,
    pub secured: bool,
    pub security: u32,
    pub channel: i16,
    pub bssid: [u8; 6],
}

impl WifiApInfo {
    pub const fn empty() -> Self {
        Self {
            ssid: [0u8; 32],
            ssid_len: 0,
            rssi: -90,
            secured: true,
            security: 0x0040_0004,
            channel: -1,
            bssid: [0u8; 6],
        }
    }

    pub fn ssid_str(&self) -> &str {
        let n = (self.ssid_len as usize).min(self.ssid.len());
        core::str::from_utf8(&self.ssid[..n]).unwrap_or("")
    }

    /// Converts dBm RSSI into 1..=4 signal bars.
    pub fn bars(&self) -> u8 {
        if self.rssi >= -55 {
            4
        } else if self.rssi >= -67 {
            3
        } else if self.rssi >= -78 {
            2
        } else {
            1
        }
    }
}

pub const MAX_WIFI_APS: usize = 8;

/// Snapshot of DeskHub OS state rendered by Easy UI and updated by Embassy `net_task`.
#[derive(Clone)]
pub struct DeskHubState {
    // Navigation & interactive input buffers (`easy_ui_core::TextInput` + `ToastOverlay`)
    pub page: Page,
    pub launcher_page: usize,
    pub static_ip_buf: TextBuf<20>,
    pub static_gw_buf: TextBuf<20>,
    pub wifi_pass_buf: TextBuf<64>,
    pub wifi_modal_open: bool,
    pub pending_wifi_ssid: [u8; 32],
    pub pending_wifi_ssid_len: u8,
    pub toasts: ToastManager<4>,

    // Persisted configuration (saved to RA6M3 Data Flash whenever `config_dirty` is set)
    pub cfg: DeskHubConfig,
    pub config_dirty: bool,
    pub net_config_dirty: bool,
    pub hw_dirty: bool,
    pub theme_dirty: bool,

    // Clock (Beijing UTC+8 via NTP + local 1 Hz tick)
    pub ntp_synced: bool,
    pub ntp_sync_requested: bool,
    pub ntp_syncing: bool,
    pub unix_secs: u64,
    pub uptime_secs: u32,

    // Live Ethernet PHY / IP state
    pub eth_link_up: bool,
    pub eth_link_100m: bool,
    pub mac: [u8; 6],
    pub ip: [u8; 4],
    pub has_ip: bool,
    pub http_requests: u32,

    // Live WiFi (RW007) state
    pub wifi_hw_ready: bool,
    pub wifi_connected: bool,
    pub wifi_rssi: i8, // dBm when connected
    pub wifi_scanning: bool,
    pub wifi_scan_requested: bool,
    pub wifi_join_requested: bool,
    pub wifi_aps: [WifiApInfo; MAX_WIFI_APS],
    pub wifi_ap_count: usize,

    // Hardware telemetry for About page
    pub temp_deci_c: i32,
    pub led_on: bool,

    // Dynamic Toast queue (consumed by UI loop into `ToastManager`)
    pub pending_toast: Option<PendingToast>,
}

impl DeskHubState {
    #[inline]
    pub const fn locale(&self) -> Locale {
        Locale::from_u8(self.cfg.locale)
    }

    pub const fn new() -> Self {
        Self {
            page: Page::Home,
            launcher_page: 0,
            static_ip_buf: TextBuf::new(),
            static_gw_buf: TextBuf::new(),
            wifi_pass_buf: TextBuf::new(),
            wifi_modal_open: false,
            pending_wifi_ssid: [0u8; 32],
            pending_wifi_ssid_len: 0,
            toasts: ToastManager::new(ToastPolicy::Replace),

            cfg: DeskHubConfig::default_config(),
            config_dirty: false,
            net_config_dirty: true,
            hw_dirty: true,
            theme_dirty: true,

            ntp_synced: false,
            ntp_sync_requested: false,
            ntp_syncing: false,
            unix_secs: 1_766_836_800,
            uptime_secs: 0,

            eth_link_up: false,
            eth_link_100m: false,
            mac: [0x02, 0x00, 0x52, 0x41, 0xD3, 0x5C],
            ip: [0, 0, 0, 0],
            has_ip: false,
            http_requests: 0,

            wifi_hw_ready: false,
            wifi_connected: false,
            wifi_rssi: -90,
            wifi_scanning: false,
            wifi_scan_requested: false,
            wifi_join_requested: false,
            wifi_aps: [const { WifiApInfo::empty() }; MAX_WIFI_APS],
            wifi_ap_count: 0,

            temp_deci_c: 325,
            led_on: true,
            pending_toast: None,
        }
    }

    /// Loads persisted configuration at boot and syncs text input buffers.
    pub fn apply_loaded_config(&mut self, cfg: DeskHubConfig) {
        self.cfg = cfg;
        self.sync_ip_input_buffers();
        self.wifi_pass_buf = TextBuf::from_str_truncated(self.cfg.wifi_pass_str());
        self.hw_dirty = true;
        self.theme_dirty = true;
        self.net_config_dirty = true;
    }

    pub fn sync_ip_input_buffers(&mut self) {
        self.static_ip_buf.clear();
        let ip = self.cfg.static_ip;
        let _ = write!(self.static_ip_buf, "{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
        self.static_gw_buf.clear();
        let gw = self.cfg.static_gw;
        let _ = write!(self.static_gw_buf, "{}.{}.{}.{}", gw[0], gw[1], gw[2], gw[3]);
    }

    pub fn push_toast(&mut self, kind: NotifyKind, text: &str) {
        self.pending_toast = Some(PendingToast::from_str(kind, text));
    }

    pub fn drain_pending_toast(&mut self) {
        if let Some(t) = self.pending_toast.take() {
            let lvl = match t.kind {
                NotifyKind::Info => ToastLevel::Info,
                NotifyKind::Success => ToastLevel::Success,
                NotifyKind::Warning => ToastLevel::Warning,
                NotifyKind::Error => ToastLevel::Error,
            };
            self.toasts.push(t.as_str(), lvl, 2600);
        }
    }

    pub fn set_pending_wifi_ssid(&mut self, ssid: &str) {
        let b = ssid.as_bytes();
        let n = b.len().min(self.pending_wifi_ssid.len());
        self.pending_wifi_ssid = [0u8; 32];
        self.pending_wifi_ssid[..n].copy_from_slice(&b[..n]);
        self.pending_wifi_ssid_len = n as u8;
    }

    pub fn pending_wifi_ssid_str(&self) -> &str {
        let n = (self.pending_wifi_ssid_len as usize).min(self.pending_wifi_ssid.len());
        core::str::from_utf8(&self.pending_wifi_ssid[..n]).unwrap_or("")
    }

    /// Convenience helper: WiFi signal bars (0 when disconnected, 1..=4 when connected).
    pub fn wifi_bars(&self) -> u8 {
        if !self.wifi_connected {
            0
        } else if self.wifi_rssi >= -55 {
            4
        } else if self.wifi_rssi >= -67 {
            3
        } else if self.wifi_rssi >= -78 {
            2
        } else {
            1
        }
    }

    pub fn is_eth_enabled(&self) -> bool {
        self.cfg.net_mode == NetMode::Ethernet
    }

    pub fn is_wifi_enabled(&self) -> bool {
        self.cfg.net_mode == NetMode::Wifi
    }

    pub fn is_static_ip(&self) -> bool {
        self.cfg.eth_ip_mode == IpMode::Static
    }
}

/// Global shared state guarded by a Cortex-M critical-section mutex.
#[cfg(target_arch = "arm")]
pub static SHARED: Mutex<RefCell<DeskHubState>> = Mutex::new(RefCell::new(DeskHubState::new()));

/// Mutates the global DeskHub state atomically.
#[cfg(target_arch = "arm")]
#[inline]
pub fn with_state<R>(f: impl FnOnce(&mut DeskHubState) -> R) -> R {
    critical_section::with(|cs| f(&mut SHARED.borrow_ref_mut(cs)))
}
