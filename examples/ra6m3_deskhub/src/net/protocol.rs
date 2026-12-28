//! Pure `no_std` protocol helpers for DeskHub:
//! - SNTP (NTPv4) request builder & response parser -> Beijing Time (UTC+8)
//! - HTTP request route & URL query decoder
//! - UDP Mac Companion stats parser (`cpu=24,ram=61`)

use core::fmt::Write;

/// Difference between NTP epoch (1900-01-01) and Unix epoch (1970-01-01) in seconds.
pub const NTP_UNIX_OFFSET: u64 = 2_208_988_800;
/// Beijing timezone offset (UTC+8) in seconds.
pub const UTC_PLUS_8_SECS: u64 = 8 * 3600;

/// Calendar date/time returned by [`unix_to_datetime`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CivilDateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Builds a 48-byte SNTP v4 client request packet.
pub fn build_ntp_request() -> [u8; 48] {
    let mut pkt = [0u8; 48];
    pkt[0] = 0x23; // LI=0, VN=4, Mode=3 (Client)
    pkt
}

/// Parses a 48-byte NTP server response and returns Unix timestamp (UTC seconds).
pub fn parse_ntp_response(pkt: &[u8]) -> Option<u64> {
    if pkt.len() < 48 {
        return None;
    }
    let mode = pkt[0] & 0x07;
    if mode != 4 && mode != 5 {
        return None;
    }
    let secs = u32::from_be_bytes([pkt[40], pkt[41], pkt[42], pkt[43]]) as u64;
    secs.checked_sub(NTP_UNIX_OFFSET)
}

/// Converts a Unix timestamp (seconds since 1970-01-01) + timezone offset into [`CivilDateTime`].
pub fn unix_to_datetime(unix_secs: u64, tz_offset_secs: i64) -> CivilDateTime {
    let local = (unix_secs as i64).saturating_add(tz_offset_secs).max(0) as u64;
    let secs_of_day = (local % 86_400) as u32;
    let hour = (secs_of_day / 3600) as u8;
    let minute = ((secs_of_day % 3600) / 60) as u8;
    let second = (secs_of_day % 60) as u8;

    // Howard Hinnant's civil_from_days algorithm (exact proleptic Gregorian calendar)
    let z = (local / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as u16;

    CivilDateTime {
        year,
        month: m as u8,
        day: d as u8,
        hour,
        minute,
        second,
    }
}

/// Parsed HTTP action from the DeskHub Web Console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpAction {
    Index,
    ToggleLed,
    ToggleTheme,
    SetBacklight(u8),
    SetMemo([u8; 32], usize),
}

/// Parses the first line of an HTTP GET request into an [`HttpAction`].
pub fn parse_http_request(req: &str) -> HttpAction {
    let first_line = req.lines().next().unwrap_or("");
    let path = first_line.split_whitespace().nth(1).unwrap_or("/");

    if path.starts_with("/toggle") {
        HttpAction::ToggleLed
    } else if path.starts_with("/theme") {
        HttpAction::ToggleTheme
    } else if let Some(rest) = path.strip_prefix("/bl?val=") {
        let mut val: u32 = 0;
        for b in rest.bytes() {
            if b.is_ascii_digit() {
                val = val * 10 + (b - b'0') as u32;
            } else {
                break;
            }
        }
        HttpAction::SetBacklight(val.clamp(15, 100) as u8)
    } else if let Some(rest) = path.strip_prefix("/memo?msg=") {
        let mut out = [0u8; 32];
        let len = url_decode_ascii(rest, &mut out);
        HttpAction::SetMemo(out, len)
    } else {
        HttpAction::Index
    }
}

/// Decodes URL-encoded ASCII (`+` -> space, `%XX` -> byte) into `dst`, returning bytes written.
pub fn url_decode_ascii(src: &str, dst: &mut [u8]) -> usize {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut w = 0usize;
    while i < bytes.len() && w < dst.len() {
        let b = bytes[i];
        if b == b'&' || b == b' ' {
            break;
        } else if b == b'+' {
            dst[w] = b' ';
            w += 1;
            i += 1;
        } else if b == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                let ch = (h << 4) | l;
                if ch.is_ascii_graphic() || ch == b' ' {
                    dst[w] = ch;
                    w += 1;
                }
                i += 3;
                continue;
            }
            i += 1;
        } else {
            if b.is_ascii_graphic() || b == b' ' {
                dst[w] = b;
                w += 1;
            }
            i += 1;
        }
    }
    w
}

#[inline]
fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Parsed UDP companion stats from Mac (`cpu=24,ram=61`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MacStats {
    pub cpu_pct: u8,
    pub ram_pct: u8,
}

/// Parses `"cpu=24,ram=61"` ASCII payload into [`MacStats`].
pub fn parse_mac_stats(payload: &[u8]) -> Option<MacStats> {
    let s = core::str::from_utf8(payload).ok()?;
    let mut cpu: Option<u8> = None;
    let mut ram: Option<u8> = None;
    for part in s.trim().split(',') {
        if let Some(v) = part.trim().strip_prefix("cpu=") {
            cpu = parse_u8_clamped(v);
        } else if let Some(v) = part.trim().strip_prefix("ram=") {
            ram = parse_u8_clamped(v);
        }
    }
    Some(MacStats {
        cpu_pct: cpu?,
        ram_pct: ram?,
    })
}

fn parse_u8_clamped(s: &str) -> Option<u8> {
    let mut val: u32 = 0;
    let mut any = false;
    for b in s.bytes() {
        if b.is_ascii_digit() {
            val = val * 10 + (b - b'0') as u32;
            any = true;
        } else {
            break;
        }
    }
    if any {
        Some(val.min(100) as u8)
    } else {
        None
    }
}

/// Fixed-capacity `core::fmt::Write` buffer for zero-heap HTTP responses.
pub struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }
}

impl<const N: usize> Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        let n = bytes.len().min(avail);
        self.buf[self.len..self.len + n].copy_from_slice(&bytes[..n]);
        self.len += n;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ntp_request_and_response() {
        let req = build_ntp_request();
        assert_eq!(req.len(), 48);
        assert_eq!(req[0], 0x23);

        // Simulate NTP server response for 2026-12-27 12:00:00 UTC (20:00:00 Beijing UTC+8)
        let unix_ts: u64 = 1_798_372_800; // 2026-12-27 12:00:00 UTC
        let ntp_secs = (unix_ts + NTP_UNIX_OFFSET) as u32;
        let mut resp = [0u8; 48];
        resp[0] = 0x24; // VN=4, Mode=4 (Server)
        resp[40..44].copy_from_slice(&ntp_secs.to_be_bytes());

        let parsed = parse_ntp_response(&resp).unwrap();
        assert_eq!(parsed, unix_ts);

        let bj = unix_to_datetime(parsed, UTC_PLUS_8_SECS as i64);
        assert_eq!(bj.year, 2026);
        assert_eq!(bj.month, 12);
        assert_eq!(bj.day, 27);
        assert_eq!(bj.hour, 20);
        assert_eq!(bj.minute, 0);
        assert_eq!(bj.second, 0);
    }

    #[test]
    fn test_http_routing_and_url_decode() {
        assert_eq!(parse_http_request("GET / HTTP/1.1\r\n"), HttpAction::Index);
        assert_eq!(parse_http_request("GET /toggle HTTP/1.1\r\n"), HttpAction::ToggleLed);
        assert_eq!(parse_http_request("GET /theme HTTP/1.1\r\n"), HttpAction::ToggleTheme);
        assert_eq!(parse_http_request("GET /bl?val=60 HTTP/1.1\r\n"), HttpAction::SetBacklight(60));
        assert_eq!(parse_http_request("GET /bl?val=5 HTTP/1.1\r\n"), HttpAction::SetBacklight(15));

        if let HttpAction::SetMemo(buf, len) =
            parse_http_request("GET /memo?msg=Hello+RA6M3%21 HTTP/1.1\r\n")
        {
            assert_eq!(&buf[..len], b"Hello RA6M3!");
        } else {
            panic!("Expected SetMemo");
        }
    }

    #[test]
    fn test_mac_stats_udp_parser() {
        assert_eq!(
            parse_mac_stats(b"cpu=24,ram=61"),
            Some(MacStats { cpu_pct: 24, ram_pct: 61 })
        );
        assert_eq!(
            parse_mac_stats(b"cpu=150,ram=80\n"),
            Some(MacStats { cpu_pct: 100, ram_pct: 80 })
        );
        assert_eq!(parse_mac_stats(b"invalid"), None);
    }
}
