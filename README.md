<div align="center">

# Easy UI

**A modern, zero-unsafe, `#![no_std]` embedded UI framework written in pure Rust.**

[![Version](https://img.shields.io/badge/version-0.3.0-teal.svg)](./CHANGELOG.md)
[![Rust 2024](https://img.shields.io/badge/rust-edition%202024-orange.svg)](https://www.rust-lang.org/)
[![no_std](https://img.shields.io/badge/no__std-zero%20deps%20core-brightgreen.svg)](#architecture--workspace)
[![unsafe](https://img.shields.io/badge/unsafe-0%25%20forbidden-blue.svg)](#why-easy-ui)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-lightgrey.svg)](#license)

**English** | [简体中文](./README_CN.md)

</div>

---

**Easy UI** is a strongly typed, zero-copy, panic-free UI framework built from the ground up for microcontrollers and resource-constrained embedded displays (ESP32, STM32, RP2040, nRF52, monochrome OLEDs, SPI TFTs), with a 1:1 physical-pixel desktop simulator for rapid iteration.

## Live Preview

All screenshots below are rendered directly by `easy_ui_core` + `easy_ui_soft` (1:1 physical pixels, pure-integer 256-level SDF anti-aliasing, zero GPU required):

| Dark Dashboard (`Overview`) | Light Theme (`Devices & Forms`) | 3D-Style `Carousel` (`Modes`) |
| :---: | :---: | :---: |
| ![Dark Dashboard](./docs/assets/dashboard_dark.png) | ![Light Devices](./docs/assets/dashboard_light.png) | ![Carousel Modes](./docs/assets/dashboard_carousel.png) |

> Run this exact UI live on your desktop: `cargo run -p easy_ui_smart_dashboard`

---

## Why Easy UI?

- **Strict Embedded Safety**: `#![no_std]`, `#![forbid(unsafe_code)]`, and workspace-wide `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]`. Saturating integer arithmetic throughout—no silent crashes on firmware.
- **Zero-Dependency Core & Swappable Backends**: `easy_ui_core` has **zero external crate dependencies**. Implement just 3 primitives (`viewport`, `draw_pixel`, `fill_rect`, plus optional `blend_pixel`) to target any display driver, software framebuffer, `embedded-graphics`, STM32 DMA2D, or `wgpu`.
- **256-Level Pure-Integer SDF Anti-Aliasing**: Rounded rectangles, circles, lines, and ring gauges use fixed-point Signed Distance Fields with 1/8 octant symmetry (zero floating-point math, zero color bleed). Need maximum speed on low-clock MCUs or 1-bit OLEDs? Enable `--features easy_ui_core/fast-shapes` for zero-`isqrt` rendering.
- **Deterministic Memory & Zero Heap Fragmentation**:
  - Static UI trees live cleanly on stack/static memory with compile-time type safety and zero-cost optional widget slots (`StyleRef` Flash `&'static Style`, `NoScroll`, `NoMarquee`, `NoModalBody`, exact-capacity layout caches).
  - **`FormatLabel` & `TextBuf`**: Zero-heap integer, fixed-point, and hex formatting for live sensor readouts without `alloc` or `core::fmt` Flash bloat.
  - **`LazyRouter` + `define_pages!`**: Multi-page apps only hold the active page in RAM (`size = max(page)` instead of `sum(pages)`), while `NavStack` preserves navigation history and focus restoration automatically.
- **Dirty-Rectangle Partial Refresh & Low-Power Sleep**: Built-in `DirtyRegion<8>`, `App::render_dirty`, `PingPongDirtyBandFlusher`, and `App::next_tick_in_ms() -> Option<u32>` minimize SPI/I2C transfers and let battery-powered MCUs enter WFI / Deep Sleep when idle.
- **Display-Agnostic Unified `Color` & Rotation**: Widgets, styles, and themes never carry color generics—deploy seamlessly across RGB888, RGB565, and 1-bit monochrome OLEDs (`MonoPageFramebuffer`), with zero-alloc `RotatedRenderer` (`0°`/`90°`/`180°`/`270°`) and `TouchCalibration`.
- **Unified Input, Focus & Gesture Engine**: First-class support for touchscreens, keyboards, and rotary encoders (`RawInput::Encoder` multi-step delta + `RawInput::EncoderButton` short/long-press with `LongConfirm` → `Back` fallback), 2-stage accelerated key-hold repeat, zero-cost `FocusId` (`.with_focus_id(...)` + `App::focus_by_id(...)`), and customizable focus rings (`FocusRingStyle`).
- **Complete Font & Image Ecosystem**:
  - Zero-copy `.euf` (`EUF2`) 4-bit anti-aliased bitmap fonts (`<= 48 B` RAM, O(1) ASCII Flash lookup) baked via `easy_ui_fontgen` (auto-scans Rust source code for used glyphs, supports CJK presets).
  - Optional `easy_ui_ttf` for runtime `.ttf` / `.ttc` rendering (`no_std + alloc`).
  - `easy_ui_image`: Compile-time `image!("assets/icon.svg", format = auto, size = (32, 32))` proc-macro baking SVG/PNG/JPG/BMP directly into Flash, plus optional `no_std` zero-alloc BMP and runtime PNG/JPG decoders.

---

## Quick Example

```rust
use easy_ui_core::prelude::*;

struct AppState {
    wifi_on: bool,
    brightness: i32,
}

fn build_ui() -> impl Widget<AppState, ()> {
    Column::new()
        .padding(Edges::all(14))
        .gap(10.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("Smart Controller")
                .font(FontId::MEDIUM)
                .text_token(ColorToken::Primary),
            Switch::new(|s: &AppState| s.wifi_on)
                .label("Wi-Fi Telemetry")
                .on_toggle_state(|s, v| s.wifi_on = v),
            Slider::new(|s: &AppState| s.brightness, 0, 100)
                .step(5)
                .on_change_state(|s, v| s.brightness = v),
            ProgressBar::new(|s: &AppState| s.brightness.max(0) as u32, 100)
                .show_percent(true),
        ))
}
```

### Memory-Optimized Multi-Page Routing (`LazyRouter`)

```rust
use easy_ui_core::define_pages;
use easy_ui_core::prelude::*;

define_pages!(ActivePage<DeviceState, Msg> {
    Home(HomePage),
    Network(NetworkPage),
    Settings(SettingsPage),
});

// RAM usage = max(HomePage, NetworkPage, SettingsPage), not their sum!
let router = LazyRouter::<DeviceState, Route, ActivePage, 8>::new(
    |s| s.nav.snapshot(),
    build_page,
);
```

---

## Built-in Widgets

| Category | Widgets |
| :--- | :--- |
| **Layout & Containers** | `Column`, `Row`, `Flex` (with `.flex(grow)`), `Stack`, `Grid`, `Container`, `Divider`, `Tabs`, `TabView`, `BottomNav`, `BottomNavView`, `Carousel`, `Modal` (text / `.body(widget)` / `Modal::custom`), `ToastOverlay` |
| **Display & Media** | `Label` (`Clip` / `Ellipsis` / `Wrap` / `Marquee`), `DynamicLabel`, `FormatLabel`, `Image`, `DynamicImage`, `ProgressBar`, `RingGauge`, `Chart`, `Sparkline`, `Spinner`, `Canvas` |
| **Inputs & Forms** | `Button`, `Switch`, `Slider`, `SpinBox`, `Roller`, `Checkbox`, `Radio`, `Select` (floating dropdown), `TextInput`, `VirtualKeyboard` (QWERTY + Numeric), `WithFocusId` |
| **Data & Navigation** | `ListView` & `CustomListView` (virtualized + `.confirm_to_scroll(bool)`), `Router`, `LazyRouter` (with `PageTransition`), `NavStack`, `PerfOverlay` (FPS / CPU / RAM) |

---

## Real Hardware Benchmarks (STM32F407ZGT6 @ 168 MHz)

Tested on **RT-Thread Spark V1 (STM32F407ZGT6, 240×240 ST7789V3 FSMC 8080)** running full-async `embassy-stm32 0.6` with 4 concurrent async tasks (`examples/stm32f407_spark`):

| Metric | Measured Result | Notes |
| :--- | :--- | :--- |
| **Flash Footprint** | **160.8 KB** / 1024 KB (`15.7%`) | Full Embassy async + 4-tab Dashboard + `defmt` + SVG + 4-bit `.euf` font |
| **UI + Async Tasks RAM** | **6.85 KB** | Zero heap allocation (`0 alloc`), zero fragmentation |
| **Framebuffer RAM** | `112.5 KB` (full) or **`14.4 KB`** (`Rgb565StripFramebuffer` 1/8 strip) | Works on both 128 KB+ and 32–64 KB MCUs |
| **Stress FPS (5 Balls + 12 Bars)** | **45 FPS** (256-level SDF AA) / **50 FPS** (`fast-shapes`) | Pure software CPU rendering + full FSMC flush |
| **Heavy FPS (12 Balls + 11 Lines + 12 Bars)** | **20 FPS** (256-level SDF AA) / **40 FPS** (`fast-shapes`) | Narrow-band SDF / integer Bresenham |

<p align="center">
  <img src="./docs/assets/stm32f407_spark_live.jpg" width="320" alt="Easy UI running at 50 FPS on STM32F407 Spark V1" />
</p>

---

## Architecture & Workspace

| Crate / Directory | Description | `no_std` |
| :--- | :--- | :---: |
| [`crates/easy_ui`](./crates/easy_ui) | Unified facade crate re-exporting core, backends, image macros, and fonts via Cargo features | Yes |
| [`crates/easy_ui_core`](./crates/easy_ui_core) | Zero-dependency core: widgets, Flex/Stack/Grid/Absolute layout, SDF renderer, `RotatedRenderer`, `TouchCalibration`, dirty regions, `FocusId`, gestures, animations, routing | Yes |
| [`crates/easy_ui_soft`](./crates/easy_ui_soft) | Software framebuffers (`Rgb32Framebuffer`, `Rgb565Framebuffer`, `Rgb565StripFramebuffer`, `MonoPageFramebuffer`, `PingPongDirtyBandFlusher`) with dirty-rect tracking | Yes |
| [`crates/easy_ui_eg`](./crates/easy_ui_eg) | `embedded-graphics-core` `DrawTarget` adapter (`mipidsi`, `st7789`, `ili9341`, `ssd1306`, etc.) | Yes |
| [`crates/easy_ui_stm32_dma2d`](./crates/easy_ui_stm32_dma2d) | Safe (`0 unsafe`) STM32 DMA2D (Chrom-ART) hardware 2D acceleration adapter (R2M fill + M2M_BLEND + RGB565 blit + A4 glyph hooks) | Yes |
| [`crates/easy_ui_wgpu`](./crates/easy_ui_wgpu) | Hardware-accelerated `wgpu` GPU backend with dirty-row incremental texture upload | `std` |
| [`crates/easy_ui_image`](./crates/easy_ui_image) | Compile-time `image!` proc-macro (SVG/PNG/JPG/BMP to Flash) + optional zero-alloc BMP & runtime decoders | Yes |
| [`crates/easy_ui_ttf`](./crates/easy_ui_ttf) | Runtime `.ttf` / `.ttc` anti-aliased font provider powered by `fontdue` | `alloc` |
| [`tools/easy_ui_fontgen`](./tools/easy_ui_fontgen) | Offline CLI to bake zero-copy 4-bit `.euf` (`EUF2`) font subsets from `.ttf` / `.ttc` | `std` |
| [`tools/easy_ui_bench`](./tools/easy_ui_bench) | Built-in RAM footprint and rendering/layout micro-benchmark harness | `std` |

---

## Getting Started

### Run Desktop Examples

```bash
# All-Widgets Interactive QA Testbed (28 widgets, 24-item live checklist, OLED sim, Modal::body, FocusId)
cargo run --release -p easy_ui_widget_testbed

# Polished English Smart IoT Dashboard (Overview + Devices + Carousel)
cargo run -p easy_ui_smart_dashboard

# 5-page LazyRouter memory optimization & DirtyRegion demo
cargo run -p easy_ui_lazy_multipage
cargo run -p easy_ui_lazy_multipage --features easy_ui_core/fast-shapes

# Static image! macro (SVG/PNG/JPG/BMP) + dynamic decoding + TextOverflow
cargo run -p easy_ui_image_demo

# Full widget gallery, input/virtual keyboard, multipage & carousel demos
cargo run -p easy_ui_showcase
cargo run -p easy_ui_input_demo
cargo run -p easy_ui_carousel_demo
cargo run -p easy_ui_multipage
cargo run -p easy_ui_simulator
```

### Run Tests & Strict Clippy Checks

```bash
cargo test --workspace
cargo test -p easy_ui_core --features fast-shapes
cargo clippy --workspace --all-targets -- -D warnings
```

### Bake a Zero-Copy `.euf` Subset Font

```bash
cargo run -p easy_ui_fontgen -- \
  --ttf "/path/to/font.ttf" \
  --size 16 \
  --preset common \
  --scan-dir src \
  --out assets/ui_16.euf
```

---

## Documentation

- [Changelog](./CHANGELOG.md) — Release notes for `v0.3.0` and earlier versions.
- [Architecture Guide](./ARCHITECTURE.md) — Internal design, layout pass, rendering pipeline, and memory model.
- [Contributing Guide](./CONTRIBUTING.md) — Coding standards, widget authoring checklist, and safety rules.
- [ESP32-C6 Wokwi Example](./examples/wokwi_esp32c6) — Running Easy UI on a simulated ESP32-C6 + ILI9341 SPI display with rotary encoder.
- [STM32F407 Spark V1 Async Example](./examples/stm32f407_spark) — Full-async `embassy-stm32` Smart Dashboard on RT-Thread Spark V1 (240×240 FSMC 8080 ST7789V3 + EXTI buttons).

## License

Dual-licensed under either:

- [MIT License](./LICENSE-MIT)
- [Apache License, Version 2.0](./LICENSE-APACHE)

at your option.
