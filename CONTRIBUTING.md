# Easy UI Core Development Guidelines (`easy_ui_core`)

> This document defines the coding constraints, module layout, widget development template, and verification standards for `easy_ui_core`. Any newly added widgets, layouts, rendering primitives, or system capabilities must adhere to these guidelines.

---

## 1. Non-Negotiable Hard Rules

1. **Zero External Dependencies & `#![no_std]`**
   - `[dependencies]` in `crates/easy_ui_core/Cargo.toml` must remain empty—depend only on Rust `core`.
   - Never introduce `alloc` (dynamic lists, fonts, and text must achieve zero-copy via borrowed slices or fixed-capacity arrays).
2. **Zero `unsafe`**
   - `#![forbid(unsafe_code)]` is enforced globally; `unsafe` is prohibited in all modules.
3. **Zero Runtime Panics**
   - The workspace enforces `deny(unwrap_used, expect_used, panic, indexing_slicing, todo, unimplemented)`.
   - All slice/array accesses must use `.get()` / `.get_mut()`; `arr[i]` indexing is forbidden.
   - All integer arithmetic must use `saturating_add` / `saturating_sub` / `saturating_mul` / `checked_div` / `clamp`.
   - Floating-point math (`f32` / `f64`) is forbidden in core layout, animation, and rendering paths; use pure integers or fixed-point math instead.
4. **Doc Comments & Rust Edition**
   - The entire repository uses `edition = "2024"`, with shared dependencies managed centrally in the root `Cargo.toml` under `[workspace.dependencies]`.
   - All `pub` structs, enums, fields, traits, and methods must have doc comments (`missing_docs = "warn"`).

---

## 2. Module & Directory Organization

- **Always organize by directory**: Each subsystem lives in its own dedicated directory (such as `anim/`, `app/`, `color/`, `geometry/`, `input/`, `layout/`, `nav/`, `render/`, `style/`, `theme/`, `widget/`), even if it initially contains only one file.
- **`mod.rs` only declares and re-exports submodules**: Place actual implementations in semantically named submodules (e.g., `widget/switch.rs`, `render/euf.rs`).
- **Re-export common public types in `src/lib.rs`'s `prelude`** so users can get started immediately with `use easy_ui_core::prelude::*;`.

---

## 3. Standard Guidelines & Template for New Widgets

### 3.1 Design Principles
1. **Reuse the unified box model**: Widget backgrounds, rounded corners, borders, and padding must be drawn via `render_box(ctx.renderer, rect, &self.style, ctx.theme)?`. **Do not reimplement background/border drawing per widget.**
2. **Keep `Renderer` widget-agnostic**: Never add widget-specific methods like `draw_button` or `draw_slider` to the `Renderer` trait; widgets must compose generic `Renderer` primitives (`fill_rect`, `draw_rounded_rect`, `draw_circle`, `draw_line`, `draw_text`).
3. **Always implement `Styled`**: Use `impl_styled!(MyWidget<...>, style);` (write `impl_styled!(MyWidget, style);` when non-generic, or implement `Styled` manually when `const` generic parameters are present) so every widget supports `.style()` full replacement and chained overrides like `.bg()`, `.padding()`, and `.overflow()`.
4. **Display-agnostic `Color`**: The widget, layout, and style layers uniformly use `Color` (4-byte RGBA8). **Do not introduce a `<C>` color generic on widgets or styles.** Color format conversion (e.g., to `RGB565` / `Mono` / `u32`) is handled uniformly by the rendering backend when writing to the framebuffer, ensuring the same UI code ports across displays unchanged. Prefer `ColorToken` for default styles and `ColorValue::Overlay` for focus highlights.
5. **Dual-mode callbacks**:
   - Direct state mutation: `.on_*_state(fn(&mut State, ...))` (for local state updates or triggering Embassy `Signal::signal` / `Channel::try_send`);
   - Message emission: `.on_*(fn(...) -> Msg)` or `.on_click(Msg)` (for cross-widget routing or `&mut App` operations);
   - Both may be bound simultaneously: execute `on_*_state` first and set `ctx.changed = true`, then return `Option<Msg>`.
6. **Input & focus contract**:
   - Focusable widgets must return the exact slot count in `focus_count()` (`0` when `disabled == Some(true)`), call `ctx.next_focus_slot(rect)` in `render()`, and call `ctx.next_focus_slot()` in `handle_event()`. **The call count and traversal order must match strictly!**
   - **Touch vs. encoder interaction rules**:
     - Pointer/touch (`UiEvent::Pointer`) always operates directly (tap to toggle, drag to adjust);
     - Encoder (`UiEvent::Nav`): single-step widgets (`Button`/`Checkbox`/`Radio`) trigger immediately on `Confirm`; two-step widgets (`Switch`/`Slider`/`Select`) toggle edit mode on `Confirm` (`ctx.focus.enter_edit()` / `exit_edit()`), respond to `NavEvent::Adjust(delta)` while editing, and exit edit mode on `NavEvent::Back`.
7. **Overlay widget rules**:
   - Floating elements such as dropdowns, popovers, and menus must not expand `measure()` dimensions;
   - Record anchor screen coordinates during `render()`, draw the top-layer overlay in `render_overlay()`, and intercept events first in `handle_overlay_event()` returning `(true, msg)`.

### 3.2 New Widget Code Template

Create `<name>.rs` under `crates/easy_ui_core/src/widget/`:

```rust
//! Brief description of `<MyWidget>`.

use crate::geometry::{Rect, Size};
use crate::impl_styled;
use crate::input::{NavEvent, PointerEvent, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{Renderer, render_box};
use crate::style::Style;
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Doc comment for the widget struct.
pub struct MyWidget<State, Msg> {
    value_fn: fn(&State) -> i32,
    on_change: Option<fn(i32) -> Msg>,
    on_change_state: Option<fn(&mut State, i32)>,
    style: Style,
}

impl<State, Msg> MyWidget<State, Msg> {
    /// Constructor (prefer `const fn` whenever possible).
    #[must_use]
    pub const fn new(value_fn: fn(&State) -> i32) -> Self {
        Self {
            value_fn,
            on_change: None,
            on_change_state: None,
            style: Style::new()
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(6),
        }
    }

    /// Binds a message callback.
    #[must_use]
    pub const fn on_change(mut self, f: fn(i32) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Binds a callback that mutates `&mut State` directly.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, i32)) -> Self {
        self.on_change_state = Some(f);
        self
    }
}

impl_styled!(MyWidget<State, Msg>, style);

impl<State, Msg> Widget<State, Msg> for MyWidget<State, Msg> {
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::new(
            self.style.width.resolve(available.width).unwrap_or(100),
            self.style.height.resolve(available.height).unwrap_or(32),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.disabled == Some(true) { 0 } else { 1 }
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let inherited = ctx.inherited.inherit(&self.style);
        if !inherited.disabled {
            let _focused = ctx.next_focus_slot(rect);
        }
        let content = render_box(ctx.renderer, rect, &self.style, ctx.theme)?;
        let _val = (self.value_fn)(state);
        // Draw widget-specific content inside `content` via `ctx.renderer` / `ctx.draw_text`
        let _ = content;
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> Option<Msg> {
        let inherited = ctx.inherited.inherit(&self.style);
        if inherited.disabled {
            return None;
        }
        let (slot, is_focused) = ctx.next_focus_slot();
        match event {
            UiEvent::Nav(NavEvent::Confirm) if is_focused => {
                let next = (self.value_fn)(state).saturating_add(1);
                if let Some(f) = self.on_change_state {
                    f(state, next);
                    ctx.changed = true;
                }
                self.on_change.map(|f| f(next))
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) if rect.contains(pos) => {
                ctx.focus.set_current(slot);
                let next = (self.value_fn)(state).saturating_add(1);
                if let Some(f) = self.on_change_state {
                    f(state, next);
                }
                ctx.changed = true;
                self.on_change.map(|f| f(next))
            }
            _ => None,
        }
    }
}
```

Finally, export the new widget from `widget/mod.rs` and `src/lib.rs`'s `prelude`.

---

## 4. Anti-Aliased Rendering & Single-Pass Compositing

- **Avoid double-pass color bleeding**: Anti-aliased primitives with both `fill` and `border` must compute inner and outer coverage in a single pass, composite with `Color::blend(border, fill, inner_alpha)`, and then `blend_pixel` onto the canvas.
- **Respect the color alpha channel**: All new primitives must read `color.alpha()` and multiply it with shape coverage so `Color::rgba` and `ColorValue::Overlay` work properly while converting automatically on `Mono` / `Rgb565` backends.

---

## 5. Zero-Overhead Compile-Time Features

- Debug or optional system capabilities (such as `perf-overlay`) must be gated behind `[features]` in `easy_ui_core/Cargo.toml`, with `default = []` maintaining minimal zero-overhead builds.
- When a feature is disabled, struct fields must be completely stripped with `#[cfg(feature = "...")]` (0 RAM / 0 Flash), while public configuration methods remain as `#[inline]` no-ops so callers never need scattered `#[cfg]` blocks.

---

## 6. Pre-Commit Verification Checklist

After modifying `easy_ui_core`, all of the following commands must pass with zero warnings and zero failures:

```bash
# 1. Default zero-overhead mode tests and Clippy
cargo test -p easy_ui_core
cargo clippy -p easy_ui_core --all-targets -- -D warnings

# 2. Tests and Clippy with `perf-overlay` enabled and across the workspace
cargo test -p easy_ui_core --features perf-overlay
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 3. Bare-metal embedded RISC-V build check (ensures `no_std` remains intact)
(cd examples/wokwi_esp32c6 && cargo build --release && cargo clippy --release -- -D warnings)
```
