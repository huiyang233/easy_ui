//! `smoltcp::phy::Device` adapter wrapping `hmi_board_bsp::Rw007`.

use hmi_board_bsp::{rw007::MAX_ETH_FRAME, Rw007, Rw007Buffers, Rw007Event};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::time::Instant;

/// Static SPI + RX ring buffers for the onboard RW007 WiFi module.
pub static mut WIFI_BUFS: Rw007Buffers = Rw007Buffers::new();
/// Static scratch buffers so `WifiPhy` adds ~0 bytes to the Embassy async task arena.
static mut WIFI_RX_SCRATCH: [u8; MAX_ETH_FRAME] = [0u8; MAX_ETH_FRAME];
static mut WIFI_TX_SCRATCH: [u8; MAX_ETH_FRAME] = [0u8; MAX_ETH_FRAME];

/// Thin wrapper around `Rw007` implementing `smoltcp::phy::Device`.
pub struct WifiPhy<'a> {
    pub inner: Rw007<'a>,
}

impl<'a> WifiPhy<'a> {
    pub fn new(inner: Rw007<'a>) -> Self {
        Self { inner }
    }

    pub fn poll_event(&mut self) -> Rw007Event {
        self.inner.poll()
    }
}

pub struct WifiRxToken<'a> {
    buf: &'a mut [u8],
}

impl<'a> RxToken for WifiRxToken<'a> {
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&[u8]) -> R,
    {
        f(self.buf)
    }
}

pub struct WifiTxToken<'a, 'b> {
    inner: &'a mut Rw007<'b>,
    buf: &'a mut [u8],
}

impl<'a, 'b> TxToken for WifiTxToken<'a, 'b> {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        let n = len.min(self.buf.len());
        let res = f(&mut self.buf[..n]);
        let _ = self.inner.send_eth_frame(&self.buf[..n]);
        res
    }
}

impl<'a> Device for WifiPhy<'a> {
    type RxToken<'b> = WifiRxToken<'b> where Self: 'b;
    type TxToken<'b> = WifiTxToken<'b, 'a> where Self: 'b;

    fn receive(&mut self, _timestamp: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        let rx_buf = unsafe { &mut *core::ptr::addr_of_mut!(WIFI_RX_SCRATCH) };
        let tx_buf = unsafe { &mut *core::ptr::addr_of_mut!(WIFI_TX_SCRATCH) };
        let n = self.inner.recv_eth_frame(rx_buf)?;
        Some((
            WifiRxToken {
                buf: &mut rx_buf[..n],
            },
            WifiTxToken {
                inner: &mut self.inner,
                buf: tx_buf,
            },
        ))
    }

    fn transmit(&mut self, _timestamp: Instant) -> Option<Self::TxToken<'_>> {
        if !self.inner.is_connected() {
            return None;
        }
        let tx_buf = unsafe { &mut *core::ptr::addr_of_mut!(WIFI_TX_SCRATCH) };
        Some(WifiTxToken {
            inner: &mut self.inner,
            buf: tx_buf,
        })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        caps.max_transmission_unit = 1500;
        caps.max_burst_size = Some(1);
        caps
    }
}
