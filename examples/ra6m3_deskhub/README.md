# `ra6m3_deskhub` — Smart Desktop Info Hub & Mini-OS

基于 **`easy_ui`**（`easy_ui_core` + `easy_ui_ra_dave2d` / `easy_ui_wgpu`）与 **[`renesa-hal`](https://github.com/huiyang233/renesa-hal)** 构建的双端桌面信息屏 Mini-OS 示例：

- **真机端（Renesas RA6M3 HMI-Board `R7FA6M3AH`）**：Embassy Async 多任务 + 60 FPS Dave2D 2D GPU 双缓冲加速 + 以太网/WiFi (RW007) + smoltcp DHCP/NTP/HTTP + DataFlash 设置持久化
- **桌面端（macOS / Linux / Windows）**：同一套 UI 代码，自动切换为 `easy_ui_wgpu` 真硬件 GPU（Metal / Vulkan / DX12）矢量渲染模拟器，无需硬件即可体验全部交互

## 运行方式

```bash
cd examples/ra6m3_deskhub

# 1. 桌面端 WGPU 硬件渲染模拟器（无需开发板）
# macOS Apple Silicon 示例（Linux/Windows 请替换为本机 target）
cargo run --target aarch64-apple-darwin --bin deskhub_desktop

# 2. 编译并烧录到 RT-Thread RA6M3 HMI-Board
cargo run --release --bin ra6m3-deskhub
```
