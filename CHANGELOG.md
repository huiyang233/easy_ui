# Changelog

All notable changes to **Easy UI** are documented in this file.

## [0.4.0] - 2026-12-28

### Hardware 2D GPU Backends
- **`easy_ui_ra_dave2d`**: Added Renesas RA TES D/AVE 2D hardware 2D GPU backend crate (`Dave2dOps` + `Dave2dFramebuffer`) with optional `ra6m3` HAL adapter (`Ra6m3Dave2d`), accelerating rounded rectangles, circles, lines, trapezoids, ring arcs, and `blend_a8_mask` anti-aliased glyph blending (with automatic CPU fallback), re-exported in `easy_ui` via `ra-dave2d` and `ra-dave2d-ra6m3` features.
- **`easy_ui_wgpu`**: Added `WgpuVectorRenderer` and `WgpuVectorPresenter` for cross-platform hardware instanced WGSL analytic-SDF vector rendering (Metal / Vulkan / DX12 / WebGPU).

### Compile-Time Internationalization (`easy_ui_i18n`) & Font Tooling
- **`easy_ui_i18n`**: Added compile-time TOML internationalization proc-macro crate generating zero-RAM `#![no_std]` `Locale`, `TextKey`, and `t!` for arbitrary languages, with mutually exclusive `i18n` (explicit `t!(lang, key)`) and `i18n-global` (atomic `set_locale` + `t!(key)`) features in `easy_ui`.
- **`easy_ui_fontgen`**: Added `--toml <locales.toml>` and `--locale <code|all>` subset extraction for exact character baking directly from translation catalogs.

### Touch UX & Core Rendering Upgrades
- Fixed `ClippedRenderer::draw_rounded_rect` clipped-edge SDF rendering.
- Fixed `ListView` / `CustomListView` touchscreen scroll snap-back and added row press feedback.
- Added `VirtualKeyboard` press spring-back, `Carousel` card press feedback & centered overflow layout, `Theme::pressed_overlay`, and hardware-accelerable `Chart` / `RingGauge` primitives.

### New Flagship Example
- **`examples/ra6m3_deskhub`**: Added Renesas RA6M3 HMI-Board Mini-OS + 1:1 WGPU desktop simulator showcasing Dave2D / WGPU rendering, Embassy Async, `easy_ui_i18n` (Zh/En/Ja switching with `Radio` picker), 14px `EUF2` CJK fonts, `Router` horizontal slide transitions, and compile-time SVG `image!` icons.

## [0.3.0] - 2026-12-24

### Embedded Flash, RAM & Performance Optimizations
- **Zero-Cost Optional Widget Slots**: Eliminated permanent RAM taxes for unused capabilities via ZST default type parameters:
  - `Flex` optional scrolling (`NoScroll` = 0 B vs. `ScrollState`) and exact-capacity `CompactLayoutCache` (`EmptyLayoutCache` = 0 B for empty containers).
  - `Label` / `DynamicLabel` optional marquee (`NoMarquee` = 0 B vs. `MarqueeState`).
  - `Button` optional focus overrides (`NoFocusOverride` = 0 B) and `Modal` optional rich body (`NoModalBody` = 0 B).
- **Compact Flash & RAM Structures**:
  - `CompactRect` (8 B) across dirty-rect tracking, focus ring animation, and widget bounds; `Style` kept within `<= 64 B` with `.static_style(&'static Style)` across widgets.
  - **`EUF2` Compact Font Format**: Removed the 190 B RAM ASCII lookup table from `EufFont` (`<= 48 B` RAM) via direct O(1) Flash indexing for contiguous ASCII ranges (`easy_ui_fontgen` emits `EUF2` by default while `EufFont` remains backward-compatible with `EUF1`).
  - Non-generic outlined layout helpers in `Flex` / `ChildList` to curb monomorphization Flash bloat.
- **Rendering & Hardware Acceleration**:
  - Fixed translucent `Color::rgba(..., alpha < 255)` rendering across `ClippedRenderer` (`fill_rect`, `draw_pixel`, `draw_text`) and all shape primitives (`draw_rounded_rect`, `draw_circle`, `draw_gradient_rounded_rect`, `draw_border`), unlocking automatic hardware `M2M_BLEND` dispatch on STM32 DMA2D.
  - Added `blit_rgb565_row`, `draw_grayscale_glyph_clipped`, and `fill_rect_alpha` fast paths in `easy_ui_soft` and `easy_ui_stm32_dma2d`.
  - Added `MonoPageFramebuffer` (1-bit SSD1306/SH1106 vertical-byte page buffer with 8-page dirty bitmask) and `PingPongDirtyBandFlusher` for double-buffered DMA strip transfers.
- **Zero-Heap Dynamic Formatting**:
  - Added `FormatLabel<State, N>` and zero-heap `TextBuf` formatting helpers (`push_i32`, `push_u32`, `push_fixed`, `push_hex_u32`) for live sensor/telemetry readouts without `alloc` or `core::fmt` Flash overhead.
- **Low-Power Sleep Scheduling**:
  - Added `App::next_tick_in_ms() -> Option<u32>` and `Widget::next_tick_in_ms()` across animations, scrolling, gestures, toasts, and active-only tab/nav pages so battery-powered MCUs can enter WFI / Deep Sleep when idle.

### New HMI Widgets & Display Utilities
- **`Stack`**: Z-layered container with anchored absolute positioning and top-down pointer hit-testing.
- **`Grid`**: Fixed-column grid layout with independent `col_gap` / `row_gap` and automatic row sizing.
- **`SpinBox`**: Industrial numeric stepper supporting fixed-point decimals, unit suffixes, +/- repeat hold, and rotary encoder editing.
- **`Roller`**: Wheel/drum picker with optional infinite wrap-around, touch drag, and encoder scrolling.
- **`RotatedRenderer` & `Rotation`**: Zero-allocation `0°` / `90°` / `180°` / `270°` display & touch coordinate rotation wrapper.
- **`TouchCalibration`**: Pure-integer 2-point bounds (+ XY swap) and 3-point affine resistive touch calibration.

### Focus, Modal, Layout & Input Upgrades
- **Zero-Cost `FocusId` & Programmatic Focus Control**:
  - Added 2-byte `FocusId(NonZeroU16)`, `WithFocusId<W>`, and `.with_focus_id(id)` (`FocusExt`) with 0 B overhead on untagged widgets and automatic focus re-anchoring across dynamic layout shifts.
  - Added `App::focus()`, `focus_index()`, `set_focus(index)`, `focus_by_id(id)`, `focus_next()`, `focus_prev()`, and `exit_edit()`.
- **Upgraded 3-Mode `Modal`**:
  - Mode 1 (`Modal::new`): auto-wrapped `title` & `message`, auto-sized card height, and clip protection.
  - Mode 2 (`.body(widget)`): embed arbitrary layouts, images, labels, and interactive widgets inside the standard dialog chrome (with full animation & overlay forwarding).
  - Mode 3 (`Modal::custom(content, visible_fn, card)`): fully custom centered dialog widget over translucent backdrop.
  - Automatic pre-modal focus slot / `FocusId` save and restoration upon Confirm, Cancel, backdrop tap, or Back.
- **Physical Encoder Long-Press, Fast Repeat & Long-List Ergonomics**:
  - Added `RawInput::EncoderButton(KeyState)` for zero-misfire release-on-short `Confirm` vs. hold `LongConfirm` / `RepeatConfirm` discrimination (also applied to `RawInput::Key` mapped to `Confirm`; legacy `RawInput::Encoder { pressed: true }` remains backward-compatible).
  - Unhandled `NavEvent::LongConfirm` automatically exits edit mode or falls back to `NavEvent::Back` (ideal for single-knob EC11 boards without a dedicated Back button).
  - 2-stage accelerated key-hold auto-repeat (3× faster after ~1 s) and preserved multi-step `RawInput::Encoder { delta, .. }` acceleration.
  - Added `.confirm_to_scroll(bool)` on `ListView` and `CustomListView` so long lists occupy a single focus slot until confirmed.
  - Fixed `BottomNavView` focus re-anchoring across variable-slot pages, added global `App` edit-mode anti-deadlock failsafe, and fixed `Router` / `LazyRouter` focus upper-bound checks.
- **Flex Ergonomics**:
  - Added `.flex(grow)` shorthand on `Style` and `Styled` (CSS `flex: <grow>` with zero main-axis basis).
- **PC All-Widgets QA Testbed**:
  - Added `examples/widget_testbed` (`cargo run --release -p easy_ui_widget_testbed`) interactively exercising all widgets, 24-item QA checklist, live 1-bit OLED preview, `Modal::body`, `FocusId`, and encoder long-press / fast-scroll.

---

## [0.2.0]

- Introduced `EventResult<Msg>` (`Ignored` / `Consumed` / `Emit(Msg)`), unified `UiError`, and the `easy_ui` facade crate.
- Added two-layer `Style` / `LayoutStyle` separation, `StyleRef` (`&'static Style`), gradient backgrounds, single-side `BorderSides`, `BottomNav` / `BottomNavView`, `TabView`, `CustomListView`, `ToastOverlay`, `PerfOverlay`, and `easy_ui_bench`.
- Added STM32F407 Spark V1 and Launcher full-async `embassy-stm32` hardware examples and ESP32-C6 Wokwi demo.
