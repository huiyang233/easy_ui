//! Real-time STM32F407 CPU load and SRAM/Heap memory utilization monitor.

use embassy_time::Instant;

const TOTAL_RAM_BYTES: usize = 128 * 1024 + 60 * 1024;
const SRAM_TOTAL_BYTES: usize = 128 * 1024;
const SRAM_ORIGIN: usize = 0x2000_0000;
const SRAM_END: usize = SRAM_ORIGIN + SRAM_TOTAL_BYTES;

unsafe extern "C" {
    static __ebss: u8;
}

/// Sliding-window CPU utilization tracker (active microseconds / total elapsed microseconds).
pub struct CpuMonitor {
    window_start: Instant,
    busy_us: u64,
    last_pct: u8,
}

impl CpuMonitor {
    pub fn new() -> Self {
        Self {
            window_start: Instant::now(),
            busy_us: 0,
            last_pct: 0,
        }
    }

    /// Adds a measured active processing duration (e.g., UI tick + Ping-Pong render).
    pub fn record_busy_us(&mut self, us: u64) {
        self.busy_us = self.busy_us.saturating_add(us);
    }

    /// Updates the percentage every 500 ms and returns `Some(cpu_pct)` when refreshed.
    pub fn sample(&mut self) -> Option<u8> {
        let now = Instant::now();
        let elapsed_us = now.duration_since(self.window_start).as_micros();
        if elapsed_us < 500_000 {
            return None;
        }
        let pct = ((self.busy_us.saturating_mul(100)) / elapsed_us.max(1)).min(100) as u8;
        self.window_start = now;
        self.busy_us = 0;
        self.last_pct = pct;
        Some(pct)
    }

    #[allow(dead_code)]
    pub const fn last_percent(&self) -> u8 {
        self.last_pct
    }
}

/// Estimates live RAM utilization percentage on STM32F407ZGT6:
/// static `.data` + `.bss` (up to `__ebss`) + current stack depth (`SRAM_END - MSP`) + CCMRAM heap used.
pub fn sample_mem_percent(heap_used_bytes: usize, _heap_total_bytes: usize) -> u8 {
    let ebss_addr = (&raw const __ebss) as usize;
    let static_used = ebss_addr.saturating_sub(SRAM_ORIGIN).min(SRAM_TOTAL_BYTES);
    let msp = cortex_m::register::msp::read() as usize;
    let stack_used = SRAM_END.saturating_sub(msp).min(SRAM_TOTAL_BYTES);

    let total_used = static_used
        .saturating_add(stack_used)
        .saturating_add(heap_used_bytes);

    ((total_used.saturating_mul(100)) / TOTAL_RAM_BYTES).min(100) as u8
}
