# Easy UI on STM32F407ZGT6 (RT-Thread Spark V1 / 星火一号)

A **100% async** (`embassy-stm32 0.6` + `embassy-executor 0.9` + `embassy-time 0.5`) embedded Smart Dashboard running directly on the **RT-Thread Spark V1 (STM32F407ZGT6)** board.

## Async Architecture

- **`input_task` (Zero Polling)**: Listens to 4 hardware EXTI falling-edge interrupts (`PC0`, `PC1`, `PC4`, `PC5`) with `select4` + 25ms async debounce and sends `RawInput` via a lock-free `Channel`.
- **`telemetry_task` (Async Background Worker)**: Waits on `select(SYNC_SIGNAL.wait(), Timer::after_secs(2))`, blinks the Red LED (`PF12`), simulates async sensor/network telemetry, and pushes live readings back to the UI without ever stalling rendering.
- **`heartbeat_task`**: Toggles the Blue LED (`PF11`) every 500ms to prove the async executor stays responsive.
- **UI Loop**: Sleeps in `WFI` via `select3(INPUT_CH, TELEMETRY_CH, Ticker::every(16ms))` and flushes **only dirty rectangles** (`App::render_dirty` + `St7789Fsmc::flush_rect`) over 8-bit 8080 FSMC parallel bus (~18ns/byte write cycle).

## Onboard Hardware Pinout (`RT-Spark V1`)

| Peripheral | Pins | Notes |
| :--- | :--- | :--- |
| **LCD ST7789V3 (240×240)** | `PD14/15/0/1` (`D0..D3`), `PE7..10` (`D4..D7`), `PD13` (`A18/DCX`), `PD4` (`NOE`), `PD5` (`NWE`), `PG10` (`NE3/CS`), `PD3` (`RST`), `PF9` (`BL`) | FSMC Bank1 NE3, 8-bit 8080 parallel |
| **KEY_LEFT** | `PC0` (`EXTI0`, active-low) | Previous focus / Adjust `-1` |
| **KEY_RIGHT** | `PC4` (`EXTI4`, active-low) | Next focus / Adjust `+1` |
| **KEY_UP (WK_UP)** | `PC5` (`EXTI5`, active-low) | Confirm / Enter & Exit edit mode |
| **KEY_DOWN** | `PC1` (`EXTI1`, active-low) | Back / Exit edit mode |
| **Blue LED / Red LED** | `PF11` / `PF12` | Async heartbeat / Async telemetry sync |

## Build & Flash

1. Install ARM Cortex-M4F target and `probe-rs`:
   ```bash
   rustup target add thumbv7em-none-eabihf
   cargo install probe-rs-tools
   ```
2. Connect the onboard ST-Link / DAP-Link USB debugger and run:
   ```bash
   cd examples/stm32f407_spark
   cargo run --release
   ```
   (Or compile only: `cargo build --release`)
