//! ST7789V3 240x240 8-bit 8080 parallel (FSMC Bank1 NE3, A18 = DCX) driver
//! with hardware DMA2 Stream 0 Ping-Pong band flushing and TIM14_CH1 (`PF9`) PWM backlight
//! for the RT-Thread Spark V1 (STM32F407ZGT6) board.

use core::ptr::{read_volatile, write_volatile};

use easy_ui_core::geometry::Rect;
use embassy_stm32::gpio::Output;
use embassy_stm32::pac;
use embassy_stm32::peripherals::TIM14;
use embassy_stm32::timer::Channel;
use embassy_stm32::timer::simple_pwm::SimplePwm;
use embassy_time::Timer;

/// Panel width in physical pixels.
pub const LCD_WIDTH: u16 = 240;
/// Panel height in physical pixels.
pub const LCD_HEIGHT: u16 = 240;

/// FSMC Bank1 NE3 command address (`A18 = 0`).
const FSMC_CMD_ADDR: *mut u8 = 0x6800_0000 as *mut u8;
/// FSMC Bank1 NE3 data address (`A18 = 1`).
const FSMC_DATA_ADDR: *mut u8 = 0x6804_0000 as *mut u8;

/// FSMC Bank1 control/timing register addresses for Subbank 3 (`NE3`).
const FSMC_BCR3_ADDR: *mut u32 = 0xA000_0010 as *mut u32;
const FSMC_BTR3_ADDR: *mut u32 = 0xA000_0014 as *mut u32;
const FSMC_BWTR3_ADDR: *mut u32 = 0xA000_0114 as *mut u32;

/// STM32F407 DMA2 Stream 0 registers (RM0090: only DMA2 supports Memory-to-Memory -> FSMC).
const DMA2_LISR_ADDR: *const u32 = 0x4002_6400 as *const u32;
const DMA2_LIFCR_ADDR: *mut u32 = 0x4002_6408 as *mut u32;
const DMA2_S0CR_ADDR: *mut u32 = 0x4002_6410 as *mut u32;
const DMA2_S0NDTR_ADDR: *mut u32 = 0x4002_6414 as *mut u32;
const DMA2_S0PAR_ADDR: *mut u32 = 0x4002_6418 as *mut u32;
const DMA2_S0M0AR_ADDR: *mut u32 = 0x4002_641C as *mut u32;
const DMA2_S0FCR_ADDR: *mut u32 = 0x4002_6424 as *mut u32;

/// ST7789V3 display driver over STM32F407 FSMC 8080 parallel bus + TIM14 PWM backlight.
pub struct St7789Fsmc<'d> {
    rst: Output<'d>,
    bl_pwm: SimplePwm<'d, TIM14>,
    dma_busy: bool,
}

impl<'d> St7789Fsmc<'d> {
    /// Initializes FSMC GPIO pins, FSMC Bank1 NE3 timings, ST7789V3 controller, and TIM14 PWM backlight.
    pub async fn init(mut rst: Output<'d>, mut bl_pwm: SimplePwm<'d, TIM14>) -> Self {
        bl_pwm.ch1().set_duty_cycle_fully_off();
        bl_pwm.ch1().enable();

        // Hardware reset sequence
        rst.set_low();
        Timer::after_millis(100).await;
        rst.set_high();
        Timer::after_millis(100).await;

        configure_fsmc_hardware();
        Timer::after_millis(50).await;

        let mut lcd = Self {
            rst,
            bl_pwm,
            dma_busy: false,
        };
        lcd.init_st7789v3().await;

        // Switch FSMC write timing to high-speed mode after ST7789 init (ADDSET=3, DATAST=2)
        set_fsmc_fast_write_timing();
        pac::RCC.ahb1enr().modify(|w| w.set_dma2en(true));

        // Default backlight to 80%
        lcd.set_brightness(80);
        lcd
    }

    /// Sets hardware PWM backlight brightness (`5..=100` percent).
    pub fn set_brightness(&mut self, percent: u8) {
        let clamped = percent.clamp(5, 100);
        self.bl_pwm.ch1().set_duty_cycle_percent(clamped);
    }

    /// Reads the 16-bit ST7789V3 panel ID (expected `0x81B3`).
    pub fn read_id(&self) -> u16 {
        self.write_cmd(0x04);
        let _dummy = self.read_data8();
        let _id1 = self.read_data8();
        let id2 = u16::from(self.read_data8());
        let id3 = u16::from(self.read_data8());
        (id2 << 8) | id3
    }

    /// Waits for any in-flight DMA2 Stream 0 FSMC transfer to complete.
    pub fn wait_dma(&mut self) {
        if !self.dma_busy {
            return;
        }
        // SAFETY: Reading DMA2 LISR TCIF0 (bit 5) and clearing flags via LIFCR.
        unsafe {
            while (read_volatile(DMA2_LISR_ADDR) & (1 << 5)) == 0 {}
            write_volatile(DMA2_LIFCR_ADDR, 0x3D);
            while (read_volatile(DMA2_S0CR_ADDR) & 1) != 0 {}
        }
        self.dma_busy = false;
    }

    /// Starts a raw DMA2 Stream 0 M2M transfer from `src_ptr` to FSMC.
    fn start_dma_raw(&mut self, src_ptr: *const u8, byte_len: u32) {
        let use_word_burst = (src_ptr as usize).is_multiple_of(4) && byte_len.is_multiple_of(4);
        let (ndtr, cr, fcr) = if use_word_burst {
            let words = byte_len / 4;
            let cr: u32 = (0b10 << 6) | (1 << 9) | (0b10 << 11) | (0b10 << 16) | (0b01 << 21) | 1;
            let fcr: u32 = (1 << 2) | 0b11;
            (words, cr, fcr)
        } else {
            let cr: u32 = (0b10 << 6) | (1 << 9) | (0b10 << 16) | 1;
            (byte_len, cr, 0u32)
        };
        // SAFETY: Caller guarantees `src_ptr..src_ptr+byte_len` stays valid & immutable until `wait_dma()`.
        unsafe {
            write_volatile(DMA2_S0CR_ADDR, 0);
            while (read_volatile(DMA2_S0CR_ADDR) & 1) != 0 {}
            write_volatile(DMA2_LIFCR_ADDR, 0x3D);
            write_volatile(DMA2_S0FCR_ADDR, fcr);
            write_volatile(DMA2_S0PAR_ADDR, src_ptr as u32);
            write_volatile(DMA2_S0M0AR_ADDR, FSMC_DATA_ADDR as u32);
            write_volatile(DMA2_S0NDTR_ADDR, ndtr);
            write_volatile(DMA2_S0CR_ADDR, cr);
        }
        self.dma_busy = true;
    }

    /// Starts an asynchronous hardware DMA2 Stream 0 M2M transfer of a big-endian byte-swapped
    /// RGB565 strip directly to the ST7789 FSMC data register (`0x6804_0000`).
    pub fn start_dma_band(&mut self, band_rect: Rect, pixels_be: &[u16]) {
        self.wait_dma();
        if band_rect.is_empty() || pixels_be.is_empty() {
            return;
        }
        let x0 = band_rect.left().clamp(0, i32::from(LCD_WIDTH) - 1) as u16;
        let y0 = band_rect.top().clamp(0, i32::from(LCD_HEIGHT) - 1) as u16;
        let x1 = band_rect
            .right()
            .saturating_sub(1)
            .clamp(0, i32::from(LCD_WIDTH) - 1) as u16;
        let y1 = band_rect
            .bottom()
            .saturating_sub(1)
            .clamp(0, i32::from(LCD_HEIGHT) - 1) as u16;
        if x0 > x1 || y0 > y1 {
            return;
        }
        self.set_window(x0, y0, x1, y1);
        let byte_len = (pixels_be.len() * 2).min(65535) as u32;
        self.start_dma_raw(pixels_be.as_ptr().cast::<u8>(), byte_len);
    }

    async fn init_st7789v3(&mut self) {
        let _ = &self.rst;
        let _ = Channel::Ch1;

        self.write_cmd(0x36);
        self.write_data8(0x00);

        self.write_cmd(0x3A);
        self.write_data8(0x65);

        self.write_cmd(0xB2);
        for b in [0x0C, 0x0C, 0x00, 0x33, 0x33] {
            self.write_data8(b);
        }

        self.write_cmd(0xB7);
        self.write_data8(0x35);

        self.write_cmd(0xBB);
        self.write_data8(0x37);

        self.write_cmd(0xC0);
        self.write_data8(0x2C);

        self.write_cmd(0xC2);
        self.write_data8(0x01);

        self.write_cmd(0xC3);
        self.write_data8(0x12);

        self.write_cmd(0xC4);
        self.write_data8(0x20);

        self.write_cmd(0xC6);
        self.write_data8(0x0F);

        self.write_cmd(0xD0);
        self.write_data8(0xA4);
        self.write_data8(0xA1);

        self.write_cmd(0xE0);
        for b in [
            0xD0, 0x04, 0x0D, 0x11, 0x13, 0x2B, 0x3F, 0x54, 0x4C, 0x18, 0x0D, 0x0B, 0x1F, 0x23,
        ] {
            self.write_data8(b);
        }

        self.write_cmd(0xE1);
        for b in [
            0xD0, 0x04, 0x0C, 0x11, 0x13, 0x2C, 0x3F, 0x44, 0x51, 0x2F, 0x1F, 0x1F, 0x20, 0x23,
        ] {
            self.write_data8(b);
        }

        self.write_cmd(0x21);
        self.write_cmd(0x11);
        Timer::after_millis(120).await;
        self.write_cmd(0x29);
    }

    #[inline]
    fn set_window(&mut self, x0: u16, y0: u16, x1: u16, y1: u16) {
        self.write_cmd(0x2A);
        self.write_data8((x0 >> 8) as u8);
        self.write_data8((x0 & 0xFF) as u8);
        self.write_data8((x1 >> 8) as u8);
        self.write_data8((x1 & 0xFF) as u8);

        self.write_cmd(0x2B);
        self.write_data8((y0 >> 8) as u8);
        self.write_data8((y0 & 0xFF) as u8);
        self.write_data8((y1 >> 8) as u8);
        self.write_data8((y1 & 0xFF) as u8);

        self.write_cmd(0x2C);
    }

    #[inline]
    fn write_cmd(&self, cmd: u8) {
        unsafe { write_volatile(FSMC_CMD_ADDR, cmd) };
    }

    #[inline]
    fn write_data8(&self, data: u8) {
        unsafe { write_volatile(FSMC_DATA_ADDR, data) };
    }

    #[inline]
    fn read_data8(&self) -> u8 {
        unsafe { read_volatile(FSMC_DATA_ADDR) }
    }
}

fn configure_fsmc_hardware() {
    pac::RCC.ahb1enr().modify(|w| {
        w.set_gpioden(true);
        w.set_gpioeen(true);
        w.set_gpiogen(true);
    });
    pac::RCC.ahb3enr().modify(|w| {
        w.set_fsmcen(true);
    });

    fn set_af12(port: pac::gpio::Gpio, pin: usize) {
        port.moder().modify(|w| w.set_moder(pin, pac::gpio::vals::Moder::ALTERNATE));
        port.otyper().modify(|w| w.set_ot(pin, pac::gpio::vals::Ot::PUSH_PULL));
        port.ospeedr().modify(|w| w.set_ospeedr(pin, pac::gpio::vals::Ospeedr::VERY_HIGH_SPEED));
        port.pupdr().modify(|w| w.set_pupdr(pin, pac::gpio::vals::Pupdr::FLOATING));
        if pin < 8 {
            port.afr(0).modify(|w| w.set_afr(pin, 12));
        } else {
            port.afr(1).modify(|w| w.set_afr(pin - 8, 12));
        }
    }

    for pin in [0, 1, 4, 5, 13, 14, 15] {
        set_af12(pac::GPIOD, pin);
    }
    for pin in [7, 8, 9, 10] {
        set_af12(pac::GPIOE, pin);
    }
    set_af12(pac::GPIOG, 10);

    let bcr3: u32 = (1 << 0) | (0 << 2) | (0 << 4) | (1 << 12) | (1 << 14);
    let btr3: u32 = 15 | (60 << 8);
    let bwtr3: u32 = 9 | (8 << 8);

    unsafe {
        write_volatile(FSMC_BTR3_ADDR, btr3);
        write_volatile(FSMC_BWTR3_ADDR, bwtr3);
        write_volatile(FSMC_BCR3_ADDR, bcr3);
    }
}

fn set_fsmc_fast_write_timing() {
    let bwtr3_fast: u32 = 3 | (2 << 8);
    unsafe {
        write_volatile(FSMC_BWTR3_ADDR, bwtr3_fast);
    }
}
