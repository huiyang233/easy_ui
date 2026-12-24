<div align="center">

# Easy UI

**一款面向嵌入式设备的纯 Rust、`#![no_std]`、零 `unsafe` 现代 UI 框架。**

[![Version](https://img.shields.io/badge/version-0.3.0-teal.svg)](./CHANGELOG.md)
[![Rust 2024](https://img.shields.io/badge/rust-edition%202024-orange.svg)](https://www.rust-lang.org/)
[![no_std](https://img.shields.io/badge/no__std-零依赖核心-brightgreen.svg)](#架构与-workspace-结构)
[![unsafe](https://img.shields.io/badge/unsafe-0%25%20禁止-blue.svg)](#为什么选择-easy-ui)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-lightgrey.svg)](#开源协议)

[English](./README.md) | **简体中文**

</div>

---

**Easy UI** 是一款专为微控制器与资源受限嵌入式屏幕（ESP32、STM32、RP2040、nRF52、单色 OLED、SPI 彩屏）打造的强类型、零拷贝、零 `panic` UI 框架，同时提供 1:1 物理像素桌面模拟器，方便在 PC 上快速开发与调试。

## 实测界面预览

以下截图均由 `easy_ui_core` + `easy_ui_soft` 真实 1:1 物理像素软件渲染生成（256 级纯整数 SDF 抗锯齿，无需 GPU）：

| 暗色仪表盘（`Overview`） | 亮色设备与表单（`Devices`） | 磁吸渐变轮播（`Modes`） |
| :---: | :---: | :---: |
| ![Dark Dashboard](./docs/assets/dashboard_dark.png) | ![Light Devices](./docs/assets/dashboard_light.png) | ![Carousel Modes](./docs/assets/dashboard_carousel.png) |

> 在桌面端直接运行上方同款界面：`cargo run -p easy_ui_smart_dashboard`

---

## 为什么选择 Easy UI？

- **极致嵌入式安全**：`#![no_std]`、`#![forbid(unsafe_code)]`，工作区全局开启 `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]`，全整数饱和运算，杜绝固件运行时意外崩溃。
- **零依赖核心与可插拔渲染后端**：`easy_ui_core` **零外部依赖**，仅需实现 3 个最小原语（`viewport` / `draw_pixel` / `fill_rect`，可选 `blend_pixel`）即可接入任意屏幕驱动、软件帧缓冲、`embedded-graphics`、STM32 DMA2D 或 `wgpu`。
- **256 级纯整数 SDF 抗锯齿**：圆角矩形、圆形、线段与环形仪表盘采用纯整数有符号距离场 + 1/8 八分对称加速（零浮点、零溢色）；若运行在低主频 MCU 或单色屏上，可一键开启 `--features easy_ui_core/fast-shapes` 切换零开方极速渲染模式。
- **确定性内存占用与零堆碎片**：
  - 强类型静态 UI 树直接驻留栈/静态内存，并采用零成本可选槽位设计（Flash 驻留 `&'static Style`、`NoScroll`、`NoMarquee`、`NoModalBody` 与精确容量布局缓存）。
  - **`FormatLabel` 与 `TextBuf`**：零堆整数/定点数/十六进制格式化，无需 `alloc` 或 `core::fmt` 即可高频刷新温湿度、电压等实时数据。
  - **`LazyRouter` + `define_pages!`**：多页应用在 RAM 中仅保留当前活跃页（RAM = `max(单页)` 而非所有页面求和），配合 `NavStack` 自动记忆导航历史与焦点恢复。
- **脏矩形局部刷新与低功耗休眠调度**：内置 `DirtyRegion<8>`、`App::render_dirty`、`PingPongDirtyBandFlusher` 与 `App::next_tick_in_ms() -> Option<u32>`，大幅降低 SPI/I2C 刷屏开销，空闲时 MCU 可直接进入 WFI / Deep Sleep。
- **跨屏无关的统一 `Color` 与屏幕旋转**：组件、样式与主题不携带颜色泛型，无缝运行于 RGB888、RGB565 彩屏与 1-bit 单色 OLED（`MonoPageFramebuffer`）；内置零堆 `RotatedRenderer`（0°/90°/180°/270°）与 `TouchCalibration` 电阻屏校准。
- **统一输入、焦点与手势状态机**：原生支持触屏、键盘与旋转编码器（支持多步 `delta` 快拧、`RawInput::EncoderButton` 无误触长按及长按=`Back` 回退、按住方向键二段加速连发）；提供零常驻开销 `FocusId`（`.with_focus_id(...)` + `App::focus_by_id(...)`）与可定制焦点框（`FocusRingStyle`）。
- **完整字体与图片生态**：
  - 零拷贝 `.euf`（`EUF2`）4-bit 抗锯齿二进制字库（RAM `<= 48 B`，ASCII O(1) 直查 Flash），通过 `easy_ui_fontgen` 离线按需扫描源码抽字烘焙（支持中文常用字预设）。
  - 可选 `easy_ui_ttf` 直接在运行时渲染 `.ttf` / `.ttc`（`no_std + alloc`）。
  - `easy_ui_image`：编译期 `image!("assets/icon.svg", format = auto, size = (32, 32))` 过程宏将 SVG/PNG/JPG/BMP 直接烘焙进 Flash，同时支持可选 `no_std` 零堆 BMP 与运行时动态解码。

---

## 快速上手示例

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

### 省内存多页路由（`LazyRouter`）

```rust
use easy_ui_core::define_pages;
use easy_ui_core::prelude::*;

define_pages!(ActivePage<DeviceState, Msg> {
    Home(HomePage),
    Network(NetworkPage),
    Settings(SettingsPage),
});

// RAM 占用 = max(HomePage, NetworkPage, SettingsPage)，而非多页相加！
let router = LazyRouter::<DeviceState, Route, ActivePage, 8>::new(
    |s| s.nav.snapshot(),
    build_page,
);
```

---

## 内置组件库

| 分类 | 组件 |
| :--- | :--- |
| **布局与容器** | `Column`、`Row`、`Flex`（支持 `.flex(grow)`）、`Stack`、`Grid`、`Container`、`Divider`、`Tabs`、`TabView`、`BottomNav`、`BottomNavView`、`Carousel`、`Modal`（文本 / `.body(widget)` 富布局 / `Modal::custom`）、`ToastOverlay` |
| **展示与媒体** | `Label`（`Clip` / `Ellipsis` / `Wrap` / `Marquee`）、`DynamicLabel`、`FormatLabel`、`Image`、`DynamicImage`、`ProgressBar`、`RingGauge`、`Chart`、`Sparkline`、`Spinner`、`Canvas` |
| **输入与表单** | `Button`、`Switch`、`Slider`、`SpinBox`、`Roller`、`Checkbox`、`Radio`、`Select`（悬浮下拉框）、`TextInput`、`VirtualKeyboard`（全键盘/纯数字软键盘）、`WithFocusId` |
| **数据与导航** | `ListView` 与 `CustomListView`（虚拟列表 + `.confirm_to_scroll(bool)`）、`Router`、`LazyRouter`（支持 `PageTransition` 切页过渡动画）、`NavStack`、`PerfOverlay`（FPS / CPU / 内存浮层） |

---

## 真机性能实测（STM32F407ZGT6 @ 168 MHz）

实测平台：**RT-Thread 星火一号（STM32F407ZGT6，240×240 ST7789V3 FSMC 8080 并口屏）**，运行全异步 `embassy-stm32 0.6` + 4 个并发异步任务（[examples/stm32f407_spark](./examples/stm32f407_spark)）：

| 实测指标 | 实测数据 | 说明 |
| :--- | :--- | :--- |
| **Flash 占用** | **160.8 KB** / 1024 KB（`15.7%`） | 含全套 Embassy 异步框架 + 4 页仪表盘 + `defmt` + SVG + 4-bit `.euf` 抗锯齿字库 |
| **UI + 异步任务 RAM** | **6.85 KB** | 零堆分配（`0 alloc`）、零内存碎片 |
| **帧缓冲 RAM** | `112.5 KB`（全屏）或 **`14.4 KB`**（`Rgb565StripFramebuffer` 1/8 条带缓冲） | 兼顾大屏高帧率与 32–64 KB 小内存芯片 |
| **常规压测帧率（5 球 + 12 动态柱）** | **45 FPS**（256 级 SDF 抗锯齿）/ **50 FPS**（`fast-shapes`） | 纯 CPU 软渲 + FSMC 刷屏 |
| **重度压测帧率（12 球 + 11 线 + 12 柱）** | **20 FPS**（256 级 SDF 抗锯齿）/ **40 FPS**（`fast-shapes`） | 窄带 SDF / 纯整数 Bresenham |

<p align="center">
  <img src="./docs/assets/stm32f407_spark_live.jpg" width="320" alt="Easy UI 在星火一号 STM32F407 真机 50 FPS 实拍" />
</p>

---

## 架构与 Workspace 结构

| Crate / 目录 | 说明 | `no_std` |
| :--- | :--- | :---: |
| [`crates/easy_ui`](./crates/easy_ui) | 统一门面 crate，通过 Cargo features 按需重导出核心库、渲染后端、图片宏与字体 | 支持 |
| [`crates/easy_ui_core`](./crates/easy_ui_core) | 零依赖核心库：全套组件、Flex/Stack/Grid/绝对布局、SDF 渲染器、`RotatedRenderer`、`TouchCalibration`、脏矩形、`FocusId`、手势、动画与多页路由 | 支持 |
| [`crates/easy_ui_soft`](./crates/easy_ui_soft) | 软件帧缓冲后端（`Rgb32Framebuffer` / `Rgb565Framebuffer` / `Rgb565StripFramebuffer` / `MonoPageFramebuffer` / `PingPongDirtyBandFlusher`），自带脏矩形追踪 | 支持 |
| [`crates/easy_ui_eg`](./crates/easy_ui_eg) | `embedded-graphics-core` `DrawTarget` 适配器（兼容 `mipidsi` / `st7789` / `ili9341` / `ssd1306`） | 支持 |
| [`crates/easy_ui_stm32_dma2d`](./crates/easy_ui_stm32_dma2d) | 安全（`0 unsafe`）STM32 DMA2D（Chrom-ART）硬件 2D 加速适配器（R2M 填充 + M2M_BLEND 混色 + RGB565 行拷 + A4 字形钩子） | 支持 |
| [`crates/easy_ui_wgpu`](./crates/easy_ui_wgpu) | `wgpu` GPU 硬件渲染后端，支持脏行增量纹理上传 | `std` |
| [`crates/easy_ui_image`](./crates/easy_ui_image) | 编译期 `image!` 静态烘焙宏（SVG/PNG/JPG/BMP）+ 可选零堆 BMP 与运行时动态解码 | 支持 |
| [`crates/easy_ui_ttf`](./crates/easy_ui_ttf) | 基于 `fontdue` 的实时 `.ttf` / `.ttc` 抗锯齿字体提供器 | `alloc` |
| [`tools/easy_ui_fontgen`](./tools/easy_ui_fontgen) | 离线 4-bit 抗锯齿 `.euf`（`EUF2`）子集字库烘焙 CLI 工具 | `std` |
| [`tools/easy_ui_bench`](./tools/easy_ui_bench) | 内置 RAM 体积与渲染/布局微基准回归测试工具 | `std` |

---

## 快速开始

### 运行桌面示例

```bash
# 全组件交互 QA 测试台（28 组件 / 24 项实时测试清单 / OLED 模拟 / 富布局 Modal / FocusId / 编码器长按）
cargo run --release -p easy_ui_widget_testbed

# 英文嵌入式智能仪表盘（总览 + 设备表单 + 轮播模式）
cargo run -p easy_ui_smart_dashboard

# 省内存 5 页 LazyRouter + DirtyRegion 实战
cargo run -p easy_ui_lazy_multipage
cargo run -p easy_ui_lazy_multipage --features easy_ui_core/fast-shapes

# 图片全模式（静态 image! 宏 + 动态解码 + 文本排版）
cargo run -p easy_ui_image_demo

# 更多示例：全组件画廊 / 软键盘输入 / 轮播 / 多页导航 / 模拟器
cargo run -p easy_ui_showcase
cargo run -p easy_ui_input_demo
cargo run -p easy_ui_carousel_demo
cargo run -p easy_ui_multipage
cargo run -p easy_ui_simulator
```

### 运行测试与严格 Clippy 检查

```bash
cargo test --workspace
cargo test -p easy_ui_core --features fast-shapes
cargo clippy --workspace --all-targets -- -D warnings
```

### 离线烘焙按需中文字库（`.euf`）

```bash
cargo run -p easy_ui_fontgen -- \
  --ttf "/System/Library/Fonts/STHeiti Medium.ttc" \
  --size 16 \
  --preset common \
  --scan-dir examples/simulator/src \
  --out target/ui_16.euf
```

---

## 更多文档

- [更新日志（CHANGELOG）](./CHANGELOG.md) — `v0.3.0` 及历史版本变更说明。
- [架构设计文档](./ARCHITECTURE.md) — 渲染管线、布局模型、输入系统与内存布局详解。
- [开发与贡献规范](./CONTRIBUTING.md) — 代码风格、组件开发清单与安全约束。
- [ESP32-C6 Wokwi 示例](./examples/wokwi_esp32c6) — 在 ESP32-C6 + ILI9341 SPI 彩屏与编码器模拟器上运行 Easy UI。
- [STM32F407 星火一号全异步示例](./examples/stm32f407_spark) — 基于最新 `embassy-stm32` 的全异步智能仪表盘（240×240 FSMC 8080 ST7789V3 + 硬件 EXTI 按键）。

## 开源协议

本项目采用双协议开源，您可任选其一使用：

- [MIT License](./LICENSE-MIT)
- [Apache License, Version 2.0](./LICENSE-APACHE)
