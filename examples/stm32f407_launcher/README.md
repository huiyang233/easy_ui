# Easy UI Launcher for STM32F407ZGT6 (RT-Thread Spark V1 / 星火一号)

A **100% async** (`embassy-stm32 0.6` + `embassy-executor 0.9`) embedded Launcher OS demo running on the **RT-Thread Spark V1 (STM32F407ZGT6)** with **Dual-Strip Ping-Pong DMA2** (`240×30 × 2` strips, only 28.8 KiB main SRAM).

## Features

- **Persistent Top Taskbar (24px)**: Always visible across all pages, showing live time (`HH:MM`), active page badge, SD card status, and **live RW007 Wi-Fi icon + 4-bar RSSI signal strength**.
- **Home Screen**: Large 7-segment digital clock + date; press **Confirm (`KEY_UP` / `PC5`)** to enter the Launcher.
- **Horizontal Sliding Launcher (`Carousel`)**: Smooth magnetic snap carousel switching between **Wi-Fi**, **Settings**, and **Album**.
- **Real Onboard RW007 SPI2 Wi-Fi**:
  - Power ON / OFF (hardware reset via `PG15`)
  - Async 2.4 GHz AP Scan with SSID, security flag, and RSSI (dBm)
  - Connect to open or WPA/WPA2 networks (via built-in `TextInput` + on-screen `Keyboard`)
  - Live RSSI polling every 3s updating the persistent taskbar signal bars
- **Settings**:
  - **Screen Brightness**: Real hardware `TIM14_CH1` (`PF9`) PWM dimming (`10%..=100%`)
  - **Debug Overlay**: Enable/Disable, Corner Position (`TopLeft` / `TopRight` / `BottomLeft` / `BottomRight`), and independent `FPS` / `CPU` / `MEM` metric toggles
  - **Dark / Light Theme** toggle
- **Album (Real Onboard 4-bit SDIO FAT16/FAT32)**:
  - Lists root directory files with type badges and sizes
  - **Image Viewer**: Decodes `.bmp`, `.jpg`, and `.png` at runtime using a dedicated **60 KiB CCMRAM heap** (`0x1000_0000`)
  - **Text Viewer**: Scrollable `.txt` / `.md` / `.log` / `.ini` / `.csv` / `.json` reader
  - **Unsupported Formats**: Shows an immediate toast alert (`Format not supported!`)

## Hardware Pinout (`RT-Spark V1`)

| Peripheral | Pins | Notes |
| :--- | :--- | :--- |
| **LCD ST7789V3 (240×240)** | `PD14/15/0/1`, `PE7..10`, `PD13`, `PD4`, `PD5`, `PG10`, `PD3` | FSMC Bank1 NE3 + DMA2 Stream 0 Ping-Pong |
| **Backlight PWM** | `PF9` (`TIM14_CH1`) | 20 kHz hardware PWM brightness |
| **Keys** | `PC0` (Left), `PC4` (Right), `PC5` (Up/OK), `PC1` (Down/Back) | EXTI falling-edge interrupts |
| **Onboard RW007 Wi-Fi** | `PB13` (SCK), `PC2` (MISO), `PC3` (MOSI), `PF10` (CS), `PG11` (INT), `PG15` (RST) | `SPI2` Mode 0, 10 MHz + `EXTI11` |
| **Onboard MicroSD (TF)** | `PC8..PC11` (D0..D3), `PC12` (CK), `PD2` (CMD) | 4-bit `SDIO` + `DMA2_CH3` |
| **Status LEDs** | `PF11` (Blue heartbeat), `PF12` (Red Wi-Fi activity) | Active-low |

## Build & Flash

```bash
cd examples/stm32f407_launcher
cargo run --release
```
