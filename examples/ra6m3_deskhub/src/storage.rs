//! Persistent configuration storage on RA6M3 internal 64 KB Data Flash (`0x4010_0000`).
//!
//! Uses a fixed 128-byte (2-block) binary layout protected by a 4-byte magic,
//! format version, and IEEE 802.3 CRC32 checksum.

/// Active network interface (Ethernet and WiFi are mutually exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum NetMode {
    Off = 0,
    Ethernet = 1,
    Wifi = 2,
}

impl NetMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Ethernet,
            2 => Self::Wifi,
            _ => Self::Off,
        }
    }
}

/// IPv4 address assignment mode for Ethernet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IpMode {
    Dhcp = 0,
    Static = 1,
}

impl IpMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Static,
            _ => Self::Dhcp,
        }
    }
}

/// Persistent DeskHub settings saved to RA6M3 internal Data Flash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskHubConfig {
    pub net_mode: NetMode,
    pub eth_ip_mode: IpMode,
    pub static_ip: [u8; 4],
    pub static_prefix: u8,
    pub static_gw: [u8; 4],
    pub backlight_pct: u8,
    pub dark_mode: bool,
    pub locale: u8,
    pub wifi_ssid: [u8; 32],
    pub wifi_ssid_len: u8,
    pub wifi_pass: [u8; 64],
    pub wifi_pass_len: u8,
}

const MAGIC: [u8; 4] = *b"DHUB";
const VERSION: u8 = 1;
/// Total serialized record size (exact 2 × 64-byte Data Flash blocks).
pub const RECORD_SIZE: usize = 128;

impl DeskHubConfig {
    pub const fn default_config() -> Self {
        Self {
            net_mode: NetMode::Ethernet,
            eth_ip_mode: IpMode::Dhcp,
            static_ip: [192, 168, 6, 200],
            static_prefix: 24,
            static_gw: [192, 168, 6, 1],
            backlight_pct: 90,
            dark_mode: true,
            locale: 0,
            wifi_ssid: [0u8; 32],
            wifi_ssid_len: 0,
            wifi_pass: [0u8; 64],
            wifi_pass_len: 0,
        }
    }

    pub fn wifi_ssid_str(&self) -> &str {
        let len = (self.wifi_ssid_len as usize).min(self.wifi_ssid.len());
        core::str::from_utf8(&self.wifi_ssid[..len]).unwrap_or("")
    }

    pub fn wifi_pass_str(&self) -> &str {
        let len = (self.wifi_pass_len as usize).min(self.wifi_pass.len());
        core::str::from_utf8(&self.wifi_pass[..len]).unwrap_or("")
    }

    pub fn set_wifi_credentials(&mut self, ssid: &str, pass: &str) {
        let sb = ssid.as_bytes();
        let slen = sb.len().min(self.wifi_ssid.len());
        self.wifi_ssid = [0u8; 32];
        self.wifi_ssid[..slen].copy_from_slice(&sb[..slen]);
        self.wifi_ssid_len = slen as u8;

        let pb = pass.as_bytes();
        let plen = pb.len().min(self.wifi_pass.len());
        self.wifi_pass = [0u8; 64];
        self.wifi_pass[..plen].copy_from_slice(&pb[..plen]);
        self.wifi_pass_len = plen as u8;
    }

    /// Serializes the configuration into a 128-byte CRC32-protected record.
    pub fn encode(&self) -> [u8; RECORD_SIZE] {
        let mut buf = [0u8; RECORD_SIZE];
        buf[0..4].copy_from_slice(&MAGIC);
        buf[4] = VERSION;
        buf[5] = self.net_mode as u8;
        buf[6] = self.eth_ip_mode as u8;
        buf[7..11].copy_from_slice(&self.static_ip);
        buf[11] = self.static_prefix;
        buf[12..16].copy_from_slice(&self.static_gw);
        buf[16] = self.backlight_pct.clamp(15, 100);
        buf[17] = u8::from(self.dark_mode);
        buf[18] = self.wifi_ssid_len.min(32);
        buf[19] = self.wifi_pass_len.min(64);
        buf[20..52].copy_from_slice(&self.wifi_ssid);
        buf[52..116].copy_from_slice(&self.wifi_pass);
        buf[116] = self.locale;
        let crc = crc32(&buf[..124]);
        buf[124..128].copy_from_slice(&crc.to_le_bytes());
        buf
    }

    /// Decodes and validates a 128-byte record. Returns `None` if blank or corrupted.
    pub fn decode(buf: &[u8; RECORD_SIZE]) -> Option<Self> {
        if buf[0..4] != MAGIC || buf[4] != VERSION {
            return None;
        }
        let expected_crc = u32::from_le_bytes([buf[124], buf[125], buf[126], buf[127]]);
        if crc32(&buf[..124]) != expected_crc {
            return None;
        }
        let mut cfg = Self::default_config();
        cfg.net_mode = NetMode::from_u8(buf[5]);
        cfg.eth_ip_mode = IpMode::from_u8(buf[6]);
        cfg.static_ip.copy_from_slice(&buf[7..11]);
        cfg.static_prefix = buf[11].clamp(8, 30);
        cfg.static_gw.copy_from_slice(&buf[12..16]);
        cfg.backlight_pct = buf[16].clamp(15, 100);
        cfg.dark_mode = buf[17] != 0;
        cfg.wifi_ssid_len = buf[18].min(32);
        cfg.wifi_pass_len = buf[19].min(64);
        cfg.wifi_ssid.copy_from_slice(&buf[20..52]);
        cfg.wifi_pass.copy_from_slice(&buf[52..116]);
        cfg.locale = buf[116];
        Some(cfg)
    }
}

/// Standard IEEE 802.3 CRC32 (no lookup table to keep Flash footprint tiny).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Formats an IPv4 address into `"a.b.c.d"` or parses `"a.b.c.d"`.
pub fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut parts = s.trim().split('.');
    for slot in &mut out {
        let part = parts.next()?;
        if part.is_empty() || part.len() > 3 {
            return None;
        }
        let mut val: u16 = 0;
        for b in part.bytes() {
            if !b.is_ascii_digit() {
                return None;
            }
            val = val * 10 + u16::from(b - b'0');
        }
        if val > 255 {
            return None;
        }
        *slot = val as u8;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(out)
}

#[cfg(target_arch = "arm")]
pub mod flash_store {
    use super::{DeskHubConfig, RECORD_SIZE};
    use ra6m3_hal::flash::DataFlash;
    use ra6m3_hal::rcc::Clocks;

    /// Block index in RA6M3 64 KB Data Flash (blocks 0..2 = first 128 bytes).
    const CONFIG_BLOCK_INDEX: usize = 0;

    pub fn load(clocks: &Clocks) -> DeskHubConfig {
        let df = DataFlash::from_clocks(clocks);
        let mut buf = [0u8; RECORD_SIZE];
        if df.read(CONFIG_BLOCK_INDEX * 64, &mut buf).is_ok() {
            if let Some(cfg) = DeskHubConfig::decode(&buf) {
                return cfg;
            }
        }
        DeskHubConfig::default_config()
    }

    pub fn save(clocks: &Clocks, cfg: &DeskHubConfig) -> Result<(), ()> {
        let mut df = DataFlash::from_clocks(clocks);
        let buf = cfg.encode();
        df.erase_and_write(CONFIG_BLOCK_INDEX, &buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_roundtrip_and_crc() {
        let mut cfg = DeskHubConfig::default_config();
        cfg.net_mode = NetMode::Wifi;
        cfg.eth_ip_mode = IpMode::Static;
        cfg.static_ip = [10, 0, 1, 42];
        cfg.static_gw = [10, 0, 1, 1];
        cfg.backlight_pct = 75;
        cfg.dark_mode = false;
        cfg.set_wifi_credentials("MyOffice_5G", "secret1234");

        let mut encoded = cfg.encode();
        let decoded = DeskHubConfig::decode(&encoded).expect("valid decode");
        assert_eq!(decoded, cfg);
        assert_eq!(decoded.wifi_ssid_str(), "MyOffice_5G");
        assert_eq!(decoded.wifi_pass_str(), "secret1234");

        // Flip one bit -> CRC must reject
        encoded[16] ^= 0x01;
        assert!(DeskHubConfig::decode(&encoded).is_none());
    }

    #[test]
    fn test_parse_ipv4() {
        assert_eq!(parse_ipv4("192.168.6.200"), Some([192, 168, 6, 200]));
        assert_eq!(parse_ipv4("0.0.0.0"), Some([0, 0, 0, 0]));
        assert_eq!(parse_ipv4("256.1.1.1"), None);
        assert_eq!(parse_ipv4("192.168.1"), None);
    }
}
