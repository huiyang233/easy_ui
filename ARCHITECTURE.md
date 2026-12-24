# Easy UI Architecture Design

> A Rust UI framework built for embedded devices: `#![no_std]`, zero-copy, `0 unsafe`, `0 panic`, strongly typed, zero-dependency core, and swappable rendering backends.

---

## 1. Design Goals & Hard Constraints

| Dimension | Constraint & Implementation |
| :--- | :--- |
| **No `std` / No Heap Allocation** | Core crate is `#![no_std]` without `alloc`; memory usage is fully deterministic at compile time |
| **Memory Safety** | `#![forbid(unsafe_code)]` forbids any `unsafe` code across the workspace |
| **Zero Runtime Panics** | `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]`; arithmetic uses saturating operations (`saturating_*`), and edge cases return `Result` / `Option` |
| **Zero-Copy** | Text borrows `&'a str` directly, dynamic lists borrow `&[T]` directly, and bitmap/EUF fonts read `&'static [u8]` directly from Flash |
| **Strongly Typed API** | Units (`Px` / `Percent` / `Fill`), color formats, business events (`Msg`), and theme palettes are all strongly typed so errors surface at compile time |
| **Zero-Dependency Core** | `easy_ui_core` depends only on Rust `core` and is not coupled to `embedded-graphics` or any specific rendering crate |

---

## 2. Workspace Layout

```text
easy_ui/
├── crates/
│   ├── easy_ui/                # Unified facade crate (feature-gated re-exports)
│   ├── easy_ui_core/           # Core crate (zero external deps, no_std, 0 unsafe, 0 panic)
│   │   └── src/
│   │       ├── geometry/       # Geometry & units (Point / Size / Rect / CompactRect / Edges / Length)
│   │       ├── color/          # Unified Color (RGBA8) + hardware conversions (Mono / Rgb565 / SWAR)
│   │       ├── theme/          # Theme + ColorToken semantic palette + light/dark/mono themes
│   │       ├── style/          # Two-layer Style (<= 64 B) / LayoutStyle / StyleRef (&'static Style) / Styled
│   │       ├── render/         # Renderer / ClippedRenderer / RotatedRenderer / EUF2 / DirtyRegion<8>
│   │       ├── layout/         # Flex / Absolute / Overflow + zero-cost ScrollSlot (NoScroll / ScrollState)
│   │       ├── input/          # RawInput (Touch / Key / Encoder / EncoderButton) / TouchCalibration / FocusId / GestureRecognizer
│   │       ├── anim/           # Fixed-point easing & spring / Animated<T> / next_tick_in_ms()
│   │       ├── nav/            # NavStack / Router / LazyRouter + define_pages! / PageTransition
│   │       ├── widget/         # Full HMI widget library (Flex/Stack/Grid/SpinBox/Roller/FormatLabel/Modal/ListView/WithFocusId/...)
│   │       └── app/            # App lifecycle, dirty-rect & band rendering, low-power sleep scheduling, PerfOverlay
│   ├── easy_ui_soft/           # Software framebuffers (Rgb32 / Rgb565 / Strip / MonoPageFramebuffer / PingPongDirtyBandFlusher)
│   ├── easy_ui_eg/             # embedded-graphics-core DrawTarget adapter
│   ├── easy_ui_stm32_dma2d/    # Zero-unsafe STM32 DMA2D (Chrom-ART) hardware 2D acceleration adapter
│   ├── easy_ui_wgpu/           # wgpu GPU-accelerated desktop backend
│   ├── easy_ui_image/          # Compile-time image! proc-macro (SVG/PNG/JPG/BMP) + optional decoders
│   └── easy_ui_ttf/            # Runtime .ttf/.ttc fontdue provider (no_std + alloc)
├── tools/
│   ├── easy_ui_fontgen/        # Offline EUF2 4-bit anti-aliased subset font baker
│   └── easy_ui_bench/          # RAM footprint & rendering/layout micro-benchmark harness
└── examples/
    ├── widget_testbed/         # PC all-widgets interactive QA testbed
    ├── smart_dashboard/        # Desktop IoT dashboard showcase
    ├── wokwi_esp32c6/          # ESP32-C6 + ILI9341 Wokwi firmware
    ├── stm32f407_spark/        # STM32F407 Spark V1 Embassy async firmware
    └── stm32f407_launcher/     # STM32F407 async Launcher firmware
```

---

## 3. Core Architecture: Static UI Tree + Dynamic Data-Driven State

To avoid borrow-checker friction and heap allocation pitfalls common with immediate-mode or imperative UIs in Rust `no_std`, Easy UI adopts a **"static retained widget tree + external `&State` data binding + strongly typed `Msg` events"** model:

- **UI Widget Tree**: Statically composed at compile time; holds internal UI interaction state in-place (focus, `scroll_offset`, animation state `Animated<T>`, dirty flags).
- **Application Data (`&State`)**: Fully owned by the user (a plain struct supporting borrowed slices like `&[WifiInfo]`), allowing state updates without handles or borrow conflicts.
- **Application Events (`Msg`)**: User-defined strongly typed enum, eliminating `Box<dyn FnMut>` callback allocations.

### Target Ergonomics Example

```rust
#[derive(Clone, Copy)]
enum Msg {
    ConnectWifi(usize),
    ToggleTheme,
}

struct WifiInfo<'a> {
    ssid: &'a str,
    rssi: i8,
}

struct State<'a> {
    wifis: &'a [WifiInfo<'a>],
    dark_mode: bool,
}

const CARD_STYLE: Style<Rgb565> = Style::new()
    .bg(ColorValue::Token(ColorToken::Surface))
    .radius(6)
    .padding(Edges::all(8));

let layout = Column::new()
    .gap(Px(6))
    .overflow(Overflow::Auto(Axis::Vertical))
    .child(Label::new("Wi-Fi Networks"))
    .child(
        ListView::new(|s: &State| s.wifis)
            .item_height(Px(28))
            .on_select(Msg::ConnectWifi)
            .render_item(|wifi| {
                Row::new()
                    .style(CARD_STYLE)
                    .child(Label::new(wifi.ssid))
            }),
    )
    .child(
        Button::new("Switch Theme")
            .style(CARD_STYLE)
            .bg(ColorValue::Token(ColorToken::Primary))
            .on_click(Msg::ToggleTheme),
    );

let mut app = App::new(layout, Theme::rgb565_light());
```

---

## 4. Rendering Abstraction Layer (Unified Implementation + Overridable Acceleration)

### 4.1 Color Abstraction (Supports Both Monochrome OLED and Color TFT)

```rust
pub trait Color: Copy + PartialEq + Animatable {
    fn transparent() -> Option<Self> { None }
}
```

Built-in lightweight color types:
- `Mono` (1-bit black & white, suited for SSD1306 and other monochrome OLEDs)
- `Rgb565` (16-bit, suited for mainstream SPI/RGB color TFT displays)
- `Rgba8` (32-bit, suited for the desktop simulator and `wgpu`)

### 4.2 Minimal Primitives + Single Default Implementation

A backend only needs to implement 3 minimal methods to run the entire UI. `easy_ui_core` provides a single canonical default software implementation for higher-level primitives (rounded rectangles, borders, bitmap text, lines). When integrating `wgpu` or MCU 2D hardware acceleration, backends only need to override the corresponding high-level methods.

```rust
pub trait Renderer {
    type Color: Color;
    type Error;

    // --- Minimal primitives required from every backend ---
    fn viewport(&self) -> Size;
    fn draw_pixel(&mut self, pos: Point, color: Self::Color) -> Result<(), Self::Error>;
    fn fill_rect(&mut self, rect: Rect, color: Self::Color) -> Result<(), Self::Error>;

    // --- Canonical defaults provided by easy_ui_core (overridable by accelerated backends) ---
    fn draw_rounded_rect(
        &mut self,
        rect: Rect,
        radius: u16,
        fill: Option<Self::Color>,
        border: Option<Border<Self::Color>>,
    ) -> Result<(), Self::Error> { /* default software implementation */ }

    fn draw_text(
        &mut self,
        rect: Rect,
        text: &str,
        font: FontId,
        color: Self::Color,
    ) -> Result<(), Self::Error> { /* default zero-copy bitmap font rendering */ }
}
```

### 4.3 Clip Stack & Text Measurement
- **Clip Stack (`ClipStack<const DEPTH: usize>`)**: Fixed-depth stack (e.g., 16 levels). Before entering an `Overflow` container, `push_clip(viewport_rect)` intersects with the current clip region, and `pop_clip()` restores it on exit, preventing any out-of-bounds drawing.
- **Text Measurement (`TextMeasurer`)**: Dedicated trait taking `(&str, FontId)` and returning `Size`, completely decoupling the layout engine from bitmap or vector font implementations.
- **Dirty Region Tracking (`DirtyRect`)**: Tracks the minimal bounding area modified during each frame, redrawing only dirty regions to balance SPI display bandwidth and animation frame rate.

### 4.4 Unified Box Model Rendering & Custom Widget Extensibility
- **Unified Box Model**: The framework provides `render_box(renderer, rect, style, theme)` to uniformly handle background fills (including `ColorToken` resolution), rounded corners, borders, `padding` insets, and `Overflow` clipping.
- **Widgets Draw Only Their Unique Content**: Both built-in and **user-defined widgets** simply implement the `Widget` trait (with the `impl_styled!` macro) and call generic `Renderer` primitives inside `content_rect`—no changes to any rendering backend are needed.

---

## 5. Styling, Theming & Inheritance System

### 5.1 Theme System (`Theme<C>` + Semantic Color Palette)

Widget style colors use `ColorValue<C>`, supporting both dynamic theme switching and fixed custom colors:

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ColorToken {
    Background,     // Page background
    Surface,        // Card/container surface
    Primary,        // Primary accent (buttons, active state)
    OnPrimary,      // Text/icons on primary color
    Text,           // Default body text
    TextMuted,      // Secondary/muted text
    Border,         // Border color
    FocusRing,      // Focus highlight ring
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ColorValue<C: Color> {
    Token(ColorToken), // Resolves dynamically from the active Theme
    Custom(C),         // Fixed color unaffected by theme switches
}

#[derive(Clone, Copy)]
pub struct Theme<C: Color> {
    pub background: C,
    pub surface: C,
    pub primary: C,
    pub on_primary: C,
    pub text: C,
    pub text_muted: C,
    pub border: C,
    pub focus_ring: C,
}
```

- **One-Call Theme Switching**: Calling `app.set_theme(Theme::rgb565_dark())` automatically updates all `ColorToken`-bound widgets on the next frame and marks them dirty—zero heap allocation, zero-copy.
- **Cross-Display Portability**: Passing `Theme::mono()` for monochrome OLEDs (where focus rings and active states automatically invert) requires zero changes to application UI code.

### 5.2 Style Reuse & the `Styled` Macro

- `Style<C>` implements `Copy` with all builder methods marked `const fn`, allowing styles to be declared as `const` in Flash and shared across widgets.
- The unified `Styled` trait provides `.style(s)` (full replacement) as well as `.bg()`, `.padding()`, `.radius()`, `.overflow()`, `.width()`, and `.pos()` (partial overrides).
- The declarative `impl_styled!(WidgetType, style_field);` macro lets any new widget gain the full fluent styling API in one line with zero boilerplate.

### 5.3 Lightweight Context Inheritance

Only intuitive inherited properties are placed in `InheritedStyle<C>` (~8 bytes, passed downward purely on the stack):
- `text_color: Option<ColorValue<C>>`
- `font: Option<FontId>`
- `disabled: bool`

Before rendering children, a container runs `let child_ctx = ctx.inherit(&self.style);`. A child inherits the parent value when its own field is `None`, or overrides it locally when `Some(v)`. Box-model properties (`bg` / `border` / `padding` / `overflow`) are never inherited.

---

## 6. Layout & Scrolling System (Flex + Absolute + Overflow)

### 6.1 Layout Modes (Pure Integer Math)
- **Flex Layout (`Row` / `Column`)**: Supports `gap`, `padding`, `MainAlign` (`Start` / `Center` / `End` / `SpaceBetween`), `CrossAlign` (`Start` / `Center` / `End` / `Stretch`), and `flex_grow`.
- **Absolute Layout (`Position::Absolute { x, y }`)**: Positions relative to the parent container's content box, ideal for badges, overlays, and custom gauges.

### 6.2 CSS-Style Scrolling (`Overflow`)

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Axis { Vertical, Horizontal, Both }

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    Hidden,         // Clips overflowing content; scrolling disabled
    Scroll(Axis),   // Enables scrolling along the specified axis
    Auto(Axis),     // Automatically enables scrolling when content exceeds the viewport
}
```

- **Dual-Size Model**: Layout computes both the container's visible `viewport: Rect` and the total `content_size: Size` spanned by children, yielding `max_scroll = content_size.saturating_sub(viewport.size)`.
- **Automatic Scroll-Into-View**: When encoder/keyboard navigation moves focus to an off-screen widget, the container computes the target `scroll_offset` and animates smoothly to bring it into view.
- **Dynamic Disabling**: Setting `Overflow::Hidden` or `.scrollable(false)` locks scrolling and ignores drag gestures.

---

## 7. Unified Input & Focus System

Uses a two-layer architecture separating **physical inputs from semantic events**, natively supporting touchscreens, keyboards, 3-button/rotary encoders, and hybrid interaction:

```text
Physical Input (RawInput)       Mapper (InputMapper)          Semantic Event (UiEvent)
─────────────────────────       ────────────────────          ────────────────────────
Touch { pos, state }    ──────────────────────────────────▶   PointerEvent (Hit-Test + Drag Scroll)
                                                                    │ (Click syncs focus)
Encoder { delta, btn }  ──▶  Default / Custom Mapping  ───▶   NavEvent { Next, Prev, Confirm, Back, Adjust }
Key { code, state }     ──▶  (Minimal-key customization) ─▶         ▼
                                                              FocusManager (Focus Navigation + Sliding Focus Ring)
```

- **Custom Key Mapping**: Through the `InputMapper<K>` trait, users can map any 2–4 physical button enum variants to `NavEvent`.
- **Seamless Hybrid Operation**: Tapping a widget via touch automatically syncs `Focus` to that widget, so subsequent rotary encoder turns or physical button presses continue seamlessly from that element.

---

## 8. Animation System (Fixed-Point + Zero Heap Allocation)

- **Decoupled Time Source**: The outer main loop periodically calls `app.tick(dt_ms: u32)` with no hard dependency on any hardware timer.
- **Pure Integer / Fixed-Point Easing**: Progress `t: u16` (`0..=65535` maps to `0.0..=1.0`), with built-in `Linear`, `EaseOutCubic`, `EaseInOutQuad`, and fixed-point damped `Spring` curves—running smoothly even on FPU-less low-end MCUs.
- **Interpolatable Trait (`Animatable`)**: Uniformly supports smooth interpolation for `i16`, `i32`, `Point`, `Rect`, and color channels (`Rgb565` / `Rgba8`).
- **Value-Type Animation State (`Animated<T>`)**: Embedded directly inside widgets or `App` with zero heap allocation.
- **Core Smooth Interactions**:
  1. **Global Sliding Focus Ring**: Uses `Animated<Rect>` to smoothly glide and resize the highlight ring to match the newly focused widget.
  2. **Smooth Scrolling & Overscroll Bounce**: List scrolling and Scroll-Into-View use easing/spring interpolation.
  3. **Partial Dirty-Region Refresh**: During animations, only `old_region ∪ new_region` is merged and redrawn to maintain stable frame rates.

---

## 9. Phased Development Milestones

- **v0.1 — Minimum Viable Loop (MVP)**
  - Initialize Cargo workspace enforcing `no_std` / `forbid(unsafe_code)` / `deny(unwrap/panic)`
  - Implement core geometry, `Color`, `Theme<C>`, `Style<C>`, `Styled` + `impl_styled!`, and context inheritance
  - Implement `Renderer` trait, default software framebuffer drawing, `ClipStack`, and built-in 8x16 bitmap font
  - Implement `Flex` (`Column`/`Row`) + `Absolute` + `Overflow` scrolling
  - Implement `Label`, `Button`, `ListView` (Wi-Fi dynamic list scenario)
  - Implement unified input (touch + keyboard + encoder) + sliding focus ring animation
  - Run desktop simulator demo (live theme switching, scrollable list, mouse/keyboard/encoder input)
- **v0.2 — Polish & Embedded Verification**
  - Unified display-agnostic `Color`, `EventResult<Msg>`, `UiError`, and `easy_ui` facade crate
  - Two-layer `Style` / `LayoutStyle` separation, `StyleRef` (`&'static Style`), `LazyRouter`, `easy_ui_stm32_dma2d`, `easy_ui_wgpu`, `easy_ui_image`, and STM32F407 / ESP32-C6 real hardware verification
- **v0.3 — Embedded Optimization, HMI Completeness & Ergonomics**
  - Zero-cost optional widget slots (`NoScroll`, `NoMarquee`, `NoModalBody`, `NoFocusOverride`, exact-capacity `CompactLayoutCache`) and `EUF2` compact zero-RAM-table font format
  - Zero-heap dynamic formatting (`FormatLabel` / `TextBuf`), `App::next_tick_in_ms()` low-power deep-sleep scheduling, `MonoPageFramebuffer`, and `PingPongDirtyBandFlusher`
  - New HMI widgets & utilities: `Stack`, `Grid`, `SpinBox`, `Roller`, `RotatedRenderer`, `TouchCalibration`, `.flex(grow)` shorthand
  - Zero-cost `FocusId` + programmatic `App` focus APIs, 3-mode rich `Modal` with text wrapping and focus restoration, `RawInput::EncoderButton` long-press (`LongConfirm` → `Back`), 2-stage accelerated key-hold repeat, multi-step encoder `delta`, and `ListView::confirm_to_scroll(bool)`
  - Dirty-rectangle partial refresh optimization
  - Extended widgets (`Slider`, `Switch`, `ProgressBar`, `Modal`) and multi-page routing helpers
  - Provide `easy_ui_eg` adapter and verify unmodified execution on real MCUs / `embedded-graphics`
- **v0.3 — Advanced Rendering & Tooling**
  - Optional `easy_ui_wgpu` GPU-accelerated backend
  - Vector font / custom bitmap font tooling support
