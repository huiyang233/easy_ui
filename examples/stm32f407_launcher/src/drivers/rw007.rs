//! Real asynchronous SPI driver for the onboard **RW007** Wi-Fi module on
//! STM32F407ZGT6 (RT-Thread Spark V1 / 星火一号).
//!
//! Hardware pinout (matches official `stm32f407-rt-spark` schematic):
//! - `SPI2`: `PB13` (SCK / BOOT0), `PC2` (MISO), `PC3` (MOSI) — Mode 0, MSB-first, 10 MHz
//! - `PF10`: `RW007_CS` (active-low chip select)
//! - `PG11`: `RW007_INT_BUSY` (EXTI11 falling-edge interrupt / busy indicator)
//! - `PG15`: `RW007_RST` (active-low hardware reset)

use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_stm32::exti::ExtiInput;
use embassy_stm32::gpio::Output;
use embassy_stm32::mode::Async;
use embassy_stm32::pac;
use embassy_stm32::spi::{Spi, mode::Master};
use embassy_time::{Duration, Instant, Timer};
use heapless::{String, Vec};

const MASTER_MAGIC1: u32 = 0x6745_2301;
const MASTER_MAGIC2: u32 = 0xEFCD_AB89;
const SLAVE_MAGIC1: u32 = 0x98BA_DCFE;
const SLAVE_MAGIC2: u32 = 0x1032_5476;

const PHASE_MASTER_CMD: u8 = 0x01;
const PHASE_MASTER_DATA: u8 = 0x02;
const PHASE_SLAVE_CMD: u8 = 0x03;
const PHASE_SLAVE_DATA: u8 = 0x04;

const MASTER_FLAG_MRDY: u8 = 0x01;
const SLAVE_FLAG_SRDY: u8 = 0x01;

const DATA_TYPE_CMD: u32 = 4;
const DATA_TYPE_RESP: u32 = 5;
const DATA_TYPE_CB: u32 = 6;

const CMD_INIT: u32 = 0;
const CMD_SET_MODE: u32 = 1;
const CMD_GET_SN: u32 = 4;
const CMD_GET_VSR: u32 = 5;
const CMD_SCAN: u32 = 6;
const CMD_JOIN: u32 = 7;
const CMD_DISCONNECT: u32 = 9;
const CMD_GET_RSSI: u32 = 13;

const WLAN_MODE_STATION: u32 = 1;
const BAND_2_4GHZ: u32 = 1;

const EVT_CONNECT: u32 = 1;
const EVT_CONNECT_FAIL: u32 = 2;
const EVT_DISCONNECT: u32 = 3;
const EVT_SCAN_REPORT: u32 = 9;
const EVT_SCAN_DONE: u32 = 10;

const SPI_MAX_DATA_LEN: usize = 1520;
const MAX_SPI_PACKET_SIZE: usize = 8 + SPI_MAX_DATA_LEN;

/// Maximum number of APs retained per scan.
pub const MAX_SCAN_APS: usize = 12;

/// Scanned Wi-Fi Access Point info reported by RW007.
#[derive(Clone, Debug)]
pub struct ApInfo {
    pub ssid: String<32>,
    pub bssid: [u8; 6],
    pub security: u32,
    pub channel: i16,
    pub rssi: i16,
}

impl ApInfo {
    /// Converts RSSI in dBm to a 0..=4 signal-bar level.
    #[allow(dead_code)]
    pub fn signal_bars(&self) -> u8 {
        rssi_to_bars(self.rssi)
    }

    pub fn is_open(&self) -> bool {
        self.security == 0
    }
}

/// Converts RSSI (dBm) to 0..=4 signal bars.
pub fn rssi_to_bars(rssi: i16) -> u8 {
    if rssi >= -55 {
        4
    } else if rssi >= -67 {
        3
    } else if rssi >= -78 {
        2
    } else if rssi >= -88 {
        1
    } else {
        0
    }
}

/// Asynchronous events emitted by RW007 callbacks.
#[derive(Clone, Debug)]
pub enum Rw007Event {
    ScanReport(ApInfo),
    ScanDone,
    Connected,
    ConnectFailed,
    Disconnected,
}

/// RW007 SPI driver error.
#[derive(Clone, Copy, Debug, defmt::Format)]
pub enum Rw007Error {
    Timeout,
    SpiError,
    ProtocolError,
    CommandFailed(i32),
    PoweredOff,
}

/// Async RW007 SPI Wi-Fi driver.
pub struct Rw007<'d> {
    spi: Spi<'d, Async, Master>,
    cs: Output<'d>,
    rst: Output<'d>,
    int_busy: ExtiInput<'d, Async>,
    seq: u16,
    powered: bool,
    tx_buf: [u8; MAX_SPI_PACKET_SIZE],
    rx_buf: [u8; MAX_SPI_PACKET_SIZE],
}

impl<'d> Rw007<'d> {
    pub fn new(
        spi: Spi<'d, Async, Master>,
        mut cs: Output<'d>,
        mut rst: Output<'d>,
        int_busy: ExtiInput<'d, Async>,
    ) -> Self {
        cs.set_high();
        rst.set_low();
        Self {
            spi,
            cs,
            rst,
            int_busy,
            seq: 1,
            powered: false,
            tx_buf: [0u8; MAX_SPI_PACKET_SIZE],
            rx_buf: [0u8; MAX_SPI_PACKET_SIZE],
        }
    }

    pub const fn is_powered(&self) -> bool {
        self.powered
    }

    /// Hardware resets RW007 and initializes Station mode.
    ///
    /// Matches official RT-Thread `rw007_stm32_port.c`:
    /// 1. Configure `INT/BUSY` (`PG11`) as `PULL_DOWN` before reset so `is_high()` genuinely
    ///    waits for RW007 to exit bootloader/busy state (with `PULL_UP`, it would read HIGH immediately!).
    /// 2. Hold `RST` (`PG15`) low 100ms, release high, wait for `PG11` high, settle 250ms.
    /// 3. Switch `PG11` back to `PULL_UP` for active-low EXTI interrupts.
    pub async fn power_on(&mut self) -> Result<(), Rw007Error> {
        info!("RW007: power_on & hardware reset...");
        self.cs.set_high();

        // Step 1: Pull PG11 (INT/BUSY) DOWN during reset (critical for RW007 boot sync)
        pac::GPIOG
            .pupdr()
            .modify(|w| w.set_pupdr(11, pac::gpio::vals::Pupdr::PULL_DOWN));

        self.rst.set_low();
        Timer::after_millis(120).await;
        self.rst.set_high();

        // Step 2: Wait for RW007 to drive INT/BUSY HIGH (exits busy state after boot)
        let deadline = Instant::now() + Duration::from_millis(2500);
        while self.int_busy.is_low() {
            if Instant::now() >= deadline {
                warn!("RW007: reset ready timeout (PG11 stayed low)");
                self.rst.set_low();
                return Err(Rw007Error::Timeout);
            }
            Timer::after_millis(5).await;
        }
        Timer::after_millis(250).await;

        // Step 3: Switch PG11 to PULL_UP for normal active-low falling-edge IRQ operation
        pac::GPIOG
            .pupdr()
            .modify(|w| w.set_pupdr(11, pac::gpio::vals::Pupdr::PULL_UP));
        Timer::after_millis(20).await;

        self.seq = 1;
        // Flush any unsolicited boot frame
        let _ = self.spi_transfer_frame(0).await;
        Timer::after_millis(40).await;

        // Step 4: Initialize RW007 WLAN stack with retries
        let mut init_ok = false;
        for attempt in 0..4 {
            match self
                .send_cmd_wait_resp(CMD_INIT, &[], Duration::from_secs(3))
                .await
            {
                Ok(_) => {
                    init_ok = true;
                    break;
                }
                Err(e) => {
                    warn!("RW007 CMD_INIT attempt {} failed: {:?}", attempt + 1, e);
                    Timer::after_millis(150).await;
                }
            }
        }
        if !init_ok {
            self.rst.set_low();
            return Err(Rw007Error::Timeout);
        }

        let mode_bytes = WLAN_MODE_STATION.to_le_bytes();
        let mut mode_ok = false;
        for attempt in 0..3 {
            match self
                .send_cmd_wait_resp(CMD_SET_MODE, &mode_bytes, Duration::from_secs(3))
                .await
            {
                Ok(_) => {
                    mode_ok = true;
                    break;
                }
                Err(e) => {
                    warn!("RW007 CMD_SET_MODE attempt {} failed: {:?}", attempt + 1, e);
                    Timer::after_millis(100).await;
                }
            }
        }
        if !mode_ok {
            self.rst.set_low();
            return Err(Rw007Error::Timeout);
        }

        self.powered = true;

        if let Ok(ver) = self.get_string_cmd(CMD_GET_VSR).await {
            info!("RW007 firmware version: {}", ver.as_str());
        }
        if let Ok(sn) = self.get_string_cmd(CMD_GET_SN).await {
            info!("RW007 SN: {}", sn.as_str());
        }
        Ok(())
    }

    /// Holds RW007 in hardware reset to power down radio cleanly.
    pub fn power_off(&mut self) {
        self.powered = false;
        self.cs.set_high();
        self.rst.set_low();
        info!("RW007: powered off");
    }

    /// Waits for an unsolicited falling-edge interrupt from RW007.
    pub async fn wait_irq(&mut self) {
        if !self.powered {
            core::future::pending::<()>().await;
        }
        if self.int_busy.is_low() {
            Timer::after_millis(2).await;
            return;
        }
        self.int_busy.wait_for_falling_edge().await;
    }

    /// Polls one unsolicited packet from RW007 when `INT/BUSY` asserted.
    pub async fn poll_event(&mut self) -> Result<Option<Rw007Event>, Rw007Error> {
        if !self.powered {
            return Err(Rw007Error::PoweredOff);
        }
        let (rx_len, _) = self.spi_transfer_frame(0).await?;
        if rx_len == 0 {
            return Ok(None);
        }
        Ok(self.parse_rx_event(rx_len))
    }

    /// Scans nearby 2.4 GHz Wi-Fi APs and collects up to `MAX_SCAN_APS` sorted by RSSI.
    pub async fn scan(&mut self) -> Result<Vec<ApInfo, MAX_SCAN_APS>, Rw007Error> {
        if !self.powered {
            return Err(Rw007Error::PoweredOff);
        }
        info!("RW007: starting Wi-Fi scan...");
        let mut aps: Vec<ApInfo, MAX_SCAN_APS> = Vec::new();

        // Dispatch RW00x_CMD_SCAN
        self.send_cmd_only(CMD_SCAN, &[]).await?;

        let deadline = Instant::now() + Duration::from_secs(8);
        let mut got_resp = false;
        let mut got_done = false;

        while Instant::now() < deadline && !(got_resp && got_done) {
            let wait_fut = async {
                if self.int_busy.is_low() {
                    Timer::after_millis(2).await;
                } else {
                    self.int_busy.wait_for_falling_edge().await;
                }
            };
            match select(wait_fut, Timer::after_millis(120)).await {
                Either::First(()) | Either::Second(()) => {
                    if let Ok((rx_len, _)) = self.spi_transfer_frame(0).await {
                        if rx_len >= 8 {
                            let data_type = u32::from_le_bytes([
                                self.rx_buf[4],
                                self.rx_buf[5],
                                self.rx_buf[6],
                                self.rx_buf[7],
                            ]);
                            if data_type == DATA_TYPE_RESP {
                                if rx_len >= 20 {
                                    let resp_cmd = u32::from_le_bytes([
                                        self.rx_buf[8],
                                        self.rx_buf[9],
                                        self.rx_buf[10],
                                        self.rx_buf[11],
                                    ]);
                                    if resp_cmd == CMD_SCAN {
                                        got_resp = true;
                                    }
                                }
                            } else if data_type == DATA_TYPE_CB {
                                if let Some(ev) = self.parse_rx_event(rx_len) {
                                    match ev {
                                        Rw007Event::ScanReport(ap) => {
                                            insert_or_update_ap(&mut aps, ap);
                                        }
                                        Rw007Event::ScanDone => {
                                            got_done = true;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Sort strongest RSSI first
        aps.sort_unstable_by(|a, b| b.rssi.cmp(&a.rssi));
        info!("RW007: scan complete, found {} APs", aps.len());
        Ok(aps)
    }

    /// Joins a Wi-Fi AP with optional password.
    pub async fn join(&mut self, ap: &ApInfo, password: &str) -> Result<bool, Rw007Error> {
        if !self.powered {
            return Err(Rw007Error::PoweredOff);
        }
        info!("RW007: joining SSID '{}'", ap.ssid.as_str());

        // Build `struct rw007_ap_info_value` (92 bytes):
        // [0..4]   security (u32)
        // [4..8]   band (u32 = 1 for 2.4GHz)
        // [8..12]  datarate (u32 = 0)
        // [12..14] channel (i16)
        // [14..16] rssi (i16 = 0)
        // [16]     ssid.len (u8)
        // [17..50] ssid.val ([u8; 33])
        // [50..56] bssid ([u8; 6])
        // [56]     hidden (u8 = 0)
        // [57..60] struct padding
        // [60..92] passwd ([u8; 32], NUL-terminated)
        let mut payload = [0u8; 92];
        payload[0..4].copy_from_slice(&ap.security.to_le_bytes());
        payload[4..8].copy_from_slice(&BAND_2_4GHZ.to_le_bytes());
        payload[12..14].copy_from_slice(&ap.channel.to_le_bytes());

        let ssid_bytes = ap.ssid.as_bytes();
        let ssid_len = ssid_bytes.len().min(32);
        payload[16] = ssid_len as u8;
        payload[17..17 + ssid_len].copy_from_slice(&ssid_bytes[..ssid_len]);
        payload[50..56].copy_from_slice(&ap.bssid);

        let pw_bytes = password.as_bytes();
        let pw_len = pw_bytes.len().min(31);
        payload[60..60 + pw_len].copy_from_slice(&pw_bytes[..pw_len]);

        self.send_cmd_only(CMD_JOIN, &payload).await?;

        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            let wait_fut = async {
                if self.int_busy.is_low() {
                    Timer::after_millis(2).await;
                } else {
                    self.int_busy.wait_for_falling_edge().await;
                }
            };
            let _ = select(wait_fut, Timer::after_millis(150)).await;
            if let Ok((rx_len, _)) = self.spi_transfer_frame(0).await {
                if let Some(ev) = self.parse_rx_event(rx_len) {
                    match ev {
                        Rw007Event::Connected => {
                            info!("RW007: connected!");
                            return Ok(true);
                        }
                        Rw007Event::ConnectFailed | Rw007Event::Disconnected => {
                            warn!("RW007: connect failed");
                            return Ok(false);
                        }
                        _ => {}
                    }
                }
            }
        }
        Err(Rw007Error::Timeout)
    }

    /// Disconnects from current AP.
    pub async fn disconnect(&mut self) -> Result<(), Rw007Error> {
        if !self.powered {
            return Ok(());
        }
        let _ = self
            .send_cmd_wait_resp(CMD_DISCONNECT, &[], Duration::from_secs(3))
            .await;
        Ok(())
    }

    /// Queries live RSSI (dBm) from RW007.
    pub async fn get_rssi(&mut self) -> Result<i16, Rw007Error> {
        if !self.powered {
            return Err(Rw007Error::PoweredOff);
        }
        let val_len = self
            .send_cmd_wait_resp(CMD_GET_RSSI, &[], Duration::from_secs(2))
            .await?;
        if val_len >= 4 {
            let rssi = i32::from_le_bytes([
                self.rx_buf[20],
                self.rx_buf[21],
                self.rx_buf[22],
                self.rx_buf[23],
            ]);
            Ok(rssi.clamp(-120, 0) as i16)
        } else {
            Ok(-70)
        }
    }

    async fn get_string_cmd(&mut self, cmd: u32) -> Result<String<32>, Rw007Error> {
        let val_len = self
            .send_cmd_wait_resp(cmd, &[], Duration::from_secs(2))
            .await?;
        let mut s: String<32> = String::new();
        for &b in self.rx_buf[20..20 + val_len.min(31)].iter() {
            if b == 0 {
                break;
            }
            if b.is_ascii_graphic() || b == b' ' {
                let _ = s.push(b as char);
            }
        }
        Ok(s)
    }

    async fn send_cmd_only(&mut self, cmd: u32, payload: &[u8]) -> Result<(), Rw007Error> {
        let cmd_total = 8 + payload.len();
        self.tx_buf[0..4].copy_from_slice(&(cmd_total as u32).to_le_bytes());
        self.tx_buf[4..8].copy_from_slice(&DATA_TYPE_CMD.to_le_bytes());
        self.tx_buf[8..12].copy_from_slice(&cmd.to_le_bytes());
        self.tx_buf[12..16].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        self.tx_buf[16..16 + payload.len()].copy_from_slice(payload);

        let pkt_len = 8 + cmd_total;
        for attempt in 0..8 {
            match self.spi_transfer_frame(pkt_len).await {
                Ok((_, true)) => return Ok(()),
                Ok((_, false)) => {
                    // Slave RX FIFO was busy (SRDY=0), retry sending command
                    Timer::after_millis(20).await;
                }
                Err(_) if attempt < 7 => {
                    Timer::after_millis(20).await;
                }
                Err(e) => return Err(e),
            }
        }
        Err(Rw007Error::ProtocolError)
    }

    async fn send_cmd_wait_resp(
        &mut self,
        cmd: u32,
        payload: &[u8],
        timeout: Duration,
    ) -> Result<usize, Rw007Error> {
        self.send_cmd_only(cmd, payload).await?;
        let deadline = Instant::now() + timeout;

        while Instant::now() < deadline {
            let wait_fut = async {
                if self.int_busy.is_low() {
                    Timer::after_millis(2).await;
                } else {
                    self.int_busy.wait_for_falling_edge().await;
                }
            };
            let _ = select(wait_fut, Timer::after_millis(50)).await;
            if let Ok((rx_len, _)) = self.spi_transfer_frame(0).await {
                if rx_len >= 20 {
                    let data_type = u32::from_le_bytes([
                        self.rx_buf[4],
                        self.rx_buf[5],
                        self.rx_buf[6],
                        self.rx_buf[7],
                    ]);
                    if data_type == DATA_TYPE_RESP {
                        let resp_cmd = u32::from_le_bytes([
                            self.rx_buf[8],
                            self.rx_buf[9],
                            self.rx_buf[10],
                            self.rx_buf[11],
                        ]);
                        let resp_len = u32::from_le_bytes([
                            self.rx_buf[12],
                            self.rx_buf[13],
                            self.rx_buf[14],
                            self.rx_buf[15],
                        ]) as usize;
                        let resp_res = i32::from_le_bytes([
                            self.rx_buf[16],
                            self.rx_buf[17],
                            self.rx_buf[18],
                            self.rx_buf[19],
                        ]);
                        if resp_cmd == cmd {
                            if resp_res < 0 {
                                return Err(Rw007Error::CommandFailed(resp_res));
                            }
                            return Ok(resp_len.min(MAX_SPI_PACKET_SIZE - 20));
                        }
                    }
                }
            }
        }
        Err(Rw007Error::Timeout)
    }

    /// Executes the 2-stage RW007 SPI master-slave framing protocol.
    /// Returns `(rx_len, tx_accepted)` where `tx_accepted` indicates `SLAVE_FLAG_SRDY` was set.
    async fn spi_transfer_frame(&mut self, tx_pkt_len: usize) -> Result<(usize, bool), Rw007Error> {
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);
        if self.seq == 0 {
            self.seq = 1;
        }

        // Stage 1: master_cmd_phase
        let mut req = [0u8; 16];
        req[1] = (PHASE_MASTER_CMD << 4) | MASTER_FLAG_MRDY;
        req[4..6].copy_from_slice(&seq.to_le_bytes());
        req[6..8].copy_from_slice(&(tx_pkt_len as u16).to_le_bytes());
        req[8..12].copy_from_slice(&MASTER_MAGIC1.to_le_bytes());
        req[12..16].copy_from_slice(&MASTER_MAGIC2.to_le_bytes());

        let mut resp = [0u8; 16];
        self.cs.set_low();
        let res1 = self.spi.transfer(&mut resp, &req).await;
        self.cs.set_high();
        if res1.is_err() {
            return Err(Rw007Error::SpiError);
        }

        let s_type = (resp[1] >> 4) & 0x0F;
        let s_magic1 = u32::from_le_bytes([resp[8], resp[9], resp[10], resp[11]]);
        let s_magic2 = u32::from_le_bytes([resp[12], resp[13], resp[14], resp[15]]);
        if s_magic1 != SLAVE_MAGIC1 || s_magic2 != SLAVE_MAGIC2 || s_type != PHASE_SLAVE_CMD {
            return Err(Rw007Error::ProtocolError);
        }

        // Wait for slave ready IRQ (falling edge on INT/BUSY, timeout 100ms).
        // Check current level first so we never miss an edge asserted right after CS release.
        if self.int_busy.is_high() {
            let _ = select(
                self.int_busy.wait_for_falling_edge(),
                Timer::after_millis(100),
            )
            .await;
        }

        // Stage 2: master_data_phase
        req[1] = (PHASE_MASTER_DATA << 4) | MASTER_FLAG_MRDY;
        resp.fill(0);

        self.cs.set_low();
        let res2 = self.spi.transfer(&mut resp, &req).await;
        if res2.is_err() {
            self.cs.set_high();
            return Err(Rw007Error::SpiError);
        }

        let s_flag = resp[1] & 0x0F;
        let s_type2 = (resp[1] >> 4) & 0x0F;
        let s_seq = u16::from_le_bytes([resp[4], resp[5]]);
        let mut s2m_len = u16::from_le_bytes([resp[6], resp[7]]) as usize;
        let s_magic1_2 = u32::from_le_bytes([resp[8], resp[9], resp[10], resp[11]]);
        let s_magic2_2 = u32::from_le_bytes([resp[12], resp[13], resp[14], resp[15]]);

        if s_magic1_2 != SLAVE_MAGIC1
            || s_magic2_2 != SLAVE_MAGIC2
            || s_seq != seq
            || s_type2 != PHASE_SLAVE_DATA
        {
            self.cs.set_high();
            return Err(Rw007Error::ProtocolError);
        }

        let tx_accepted = (s_flag & SLAVE_FLAG_SRDY) != 0;
        let mut max_len = if tx_accepted { tx_pkt_len } else { 0 };
        if s2m_len > MAX_SPI_PACKET_SIZE {
            s2m_len = 0;
        }
        if s2m_len > max_len {
            max_len = s2m_len;
        }

        let aligned_len = (max_len + 3) & !3;
        if aligned_len > 0 && aligned_len <= MAX_SPI_PACKET_SIZE {
            if tx_pkt_len < aligned_len {
                self.tx_buf[tx_pkt_len..aligned_len].fill(0);
            }
            let res3 = self
                .spi
                .transfer(&mut self.rx_buf[..aligned_len], &self.tx_buf[..aligned_len])
                .await;
            self.cs.set_high();
            if res3.is_err() {
                return Err(Rw007Error::SpiError);
            }
            Ok((s2m_len, tx_accepted))
        } else {
            self.cs.set_high();
            Ok((0, tx_accepted))
        }
    }

    fn parse_rx_event(&self, rx_len: usize) -> Option<Rw007Event> {
        if rx_len < 20 {
            return None;
        }
        let data_type = u32::from_le_bytes([
            self.rx_buf[4],
            self.rx_buf[5],
            self.rx_buf[6],
            self.rx_buf[7],
        ]);
        if data_type != DATA_TYPE_CB {
            return None;
        }
        let evt = u32::from_le_bytes([
            self.rx_buf[8],
            self.rx_buf[9],
            self.rx_buf[10],
            self.rx_buf[11],
        ]);
        match evt {
            EVT_SCAN_REPORT if rx_len >= 20 + 57 => {
                let info = &self.rx_buf[20..20 + 60];
                let security = u32::from_le_bytes([info[0], info[1], info[2], info[3]]);
                let channel = i16::from_le_bytes([info[12], info[13]]);
                let rssi = i16::from_le_bytes([info[14], info[15]]);
                let ssid_len = (info[16] as usize).min(32);
                let mut ssid: String<32> = String::new();
                for &b in &info[17..17 + ssid_len] {
                    if b == 0 {
                        break;
                    }
                    let ch = if b.is_ascii_graphic() || b == b' ' {
                        b as char
                    } else {
                        '?'
                    };
                    let _ = ssid.push(ch);
                }
                if ssid.is_empty() {
                    return None;
                }
                let mut bssid = [0u8; 6];
                bssid.copy_from_slice(&info[50..56]);
                Some(Rw007Event::ScanReport(ApInfo {
                    ssid,
                    bssid,
                    security,
                    channel,
                    rssi,
                }))
            }
            EVT_SCAN_DONE => Some(Rw007Event::ScanDone),
            EVT_CONNECT => Some(Rw007Event::Connected),
            EVT_CONNECT_FAIL => Some(Rw007Event::ConnectFailed),
            EVT_DISCONNECT => Some(Rw007Event::Disconnected),
            _ => None,
        }
    }
}

fn insert_or_update_ap(list: &mut Vec<ApInfo, MAX_SCAN_APS>, ap: ApInfo) {
    if let Some(existing) = list.iter_mut().find(|item| item.ssid == ap.ssid) {
        if ap.rssi > existing.rssi {
            *existing = ap;
        }
        return;
    }
    if list.len() < MAX_SCAN_APS {
        let _ = list.push(ap);
    } else if let Some((min_idx, min_ap)) = list.iter().enumerate().min_by_key(|(_, a)| a.rssi) {
        if ap.rssi > min_ap.rssi {
            list[min_idx] = ap;
        }
    }
}
