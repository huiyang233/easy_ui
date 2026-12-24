//! Core `App` main-loop orchestration (integrating gesture recognition, theme, focus ring configuration, and rendering).

#[cfg(feature = "perf-overlay")]
use crate::app::perf::{FpsCounter, perf_overlay_rect, render_perf_overlay};
use crate::app::perf::{PerfOverlayConfig, PerfStats};
#[cfg(feature = "perf-overlay")]
use crate::geometry::CompactRect;
use crate::geometry::{Point, Rect, Size};
use crate::input::{
    EventResult, FocusId, FocusManager, FocusRingStyle, GestureConfig, GestureRecognizer,
    InputMapper, KeyState, NavEvent, PointerEvent, RawInput, UiEvent,
};
use crate::layout::{EventCtx, RenderCtx};
use crate::render::{BuiltinFont, ClippedRenderer, DirtyRegion, FontProvider, Renderer};
use crate::style::InheritedStyle;
use crate::theme::{ColorToken, Theme};
use crate::widget::traits::{Widget, min_opt_ms};

/// Top-level container for an Easy UI application.
pub struct App<Root, F: FontProvider = BuiltinFont> {
    root: Root,
    theme: Theme,
    focus: FocusManager,
    focus_ring: FocusRingStyle,
    gesture: GestureRecognizer,
    fonts: F,
    viewport: Size,
    dirty_region: DirtyRegion<8>,
    frame_id: u16,
    in_band_frame: bool,
    #[cfg(feature = "perf-overlay")]
    perf_config: PerfOverlayConfig,
    #[cfg(feature = "perf-overlay")]
    perf_stats: PerfStats,
    #[cfg(feature = "perf-overlay")]
    fps_counter: FpsCounter,
    #[cfg(feature = "perf-overlay")]
    last_perf_rect: CompactRect,
}

impl<Root> App<Root, BuiltinFont> {
    /// Creates an `App` with the built-in 8x8 font provider (sliding focus outline enabled by default; set `FocusRingStyle::None` anytime).
    #[must_use]
    pub const fn new(root: Root, theme: Theme) -> Self {
        Self {
            root,
            theme,
            focus: FocusManager::new(),
            focus_ring: FocusRingStyle::default_outline(),
            gesture: GestureRecognizer::new(GestureConfig::DEFAULT),
            fonts: BuiltinFont,
            viewport: Size::ZERO,
            dirty_region: DirtyRegion::full(),
            frame_id: 1,
            in_band_frame: false,
            #[cfg(feature = "perf-overlay")]
            perf_config: PerfOverlayConfig::none(),
            #[cfg(feature = "perf-overlay")]
            perf_stats: PerfStats {
                fps: 0,
                cpu_percent: 0,
                mem_percent: 0,
            },
            #[cfg(feature = "perf-overlay")]
            fps_counter: FpsCounter::new(),
            #[cfg(feature = "perf-overlay")]
            last_perf_rect: CompactRect::ZERO,
        }
    }
}

impl<Root, F: FontProvider> App<Root, F> {
    /// Creates an `App` with a custom font provider (supports `EufFont` / `EufFontFamily` / `EufFontTable` / `TtfFont`).
    #[must_use]
    pub const fn with_fonts(root: Root, theme: Theme, fonts: F) -> Self {
        Self {
            root,
            theme,
            focus: FocusManager::new(),
            focus_ring: FocusRingStyle::default_outline(),
            gesture: GestureRecognizer::new(GestureConfig::DEFAULT),
            fonts,
            viewport: Size::ZERO,
            dirty_region: DirtyRegion::full(),
            frame_id: 1,
            in_band_frame: false,
            #[cfg(feature = "perf-overlay")]
            perf_config: PerfOverlayConfig::none(),
            #[cfg(feature = "perf-overlay")]
            perf_stats: PerfStats {
                fps: 0,
                cpu_percent: 0,
                mem_percent: 0,
            },
            #[cfg(feature = "perf-overlay")]
            fps_counter: FpsCounter::new(),
            #[cfg(feature = "perf-overlay")]
            last_perf_rect: CompactRect::ZERO,
        }
    }

    #[cfg(feature = "perf-overlay")]
    fn invalidate_perf_overlay(&mut self) {
        let mut marked = false;
        if !self.last_perf_rect.is_empty() {
            self.dirty_region.mark_rect(self.last_perf_rect.to_rect());
            marked = true;
        }
        let next_rect = perf_overlay_rect(self.viewport, &self.fonts, self.perf_config, self.perf_stats);
        if !next_rect.is_empty() {
            self.dirty_region.mark_rect(next_rect);
            marked = true;
        }
        if !marked {
            self.dirty_region.mark_full();
        }
    }

    /// Configures the system performance monitor overlay (no-op with zero overhead when the `perf-overlay` feature is disabled).
    #[inline]
    pub fn set_perf_overlay(&mut self, config: PerfOverlayConfig) {
        #[cfg(feature = "perf-overlay")]
        {
            if self.perf_config != config {
                self.perf_config = config;
                self.dirty_region.mark_full();
            }
        }
        #[cfg(not(feature = "perf-overlay"))]
        let _ = config;
    }

    /// Returns the current performance overlay configuration (returns `PerfOverlayConfig::none()` when `perf-overlay` is disabled).
    #[inline]
    #[must_use]
    pub const fn perf_overlay(&self) -> PerfOverlayConfig {
        #[cfg(feature = "perf-overlay")]
        {
            self.perf_config
        }
        #[cfg(not(feature = "perf-overlay"))]
        {
            PerfOverlayConfig::none()
        }
    }

    /// Updates platform-sampled CPU and memory usage (`0..=100`); no-op when `perf-overlay` is disabled.
    #[inline]
    pub fn set_system_metrics(&mut self, cpu_percent: u8, mem_percent: u8) {
        #[cfg(feature = "perf-overlay")]
        {
            let cpu = cpu_percent.min(100);
            let mem = mem_percent.min(100);
            if self.perf_stats.cpu_percent != cpu || self.perf_stats.mem_percent != mem {
                self.perf_stats.cpu_percent = cpu;
                self.perf_stats.mem_percent = mem;
                if self.perf_config.is_visible() {
                    self.invalidate_perf_overlay();
                }
            }
        }
        #[cfg(not(feature = "perf-overlay"))]
        let _ = (cpu_percent, mem_percent);
    }

    /// Returns current performance statistics (returns all zeros when `perf-overlay` is disabled).
    #[inline]
    #[must_use]
    pub const fn perf_stats(&self) -> PerfStats {
        #[cfg(feature = "perf-overlay")]
        {
            self.perf_stats
        }
        #[cfg(not(feature = "perf-overlay"))]
        {
            PerfStats {
                fps: 0,
                cpu_percent: 0,
                mem_percent: 0,
            }
        }
    }

    /// Switches the global theme (immediately marks the screen dirty for redraw).
    pub fn set_theme(&mut self, theme: Theme) {
        if self.theme != theme {
            self.theme = theme;
            self.dirty_region.mark_full();
        }
    }

    /// Returns a reference to the current theme.
    #[must_use]
    pub const fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Configures the global focus highlight ring style; pass `FocusRingStyle::None` to hide it and let widgets draw custom highlights.
    pub fn set_focus_ring(&mut self, style: FocusRingStyle) {
        if self.focus_ring != style {
            self.focus_ring = style;
            self.dirty_region.mark_full();
        }
    }

    /// Returns the current global focus ring configuration.
    #[must_use]
    pub const fn focus_ring(&self) -> FocusRingStyle {
        self.focus_ring
    }

    /// Returns a read-only reference to the global [`FocusManager`].
    #[must_use]
    pub const fn focus(&self) -> &FocusManager {
        &self.focus
    }

    /// Returns the currently focused slot index.
    #[must_use]
    pub const fn focus_index(&self) -> usize {
        self.focus.current()
    }

    /// Programmatically moves focus to a specific slot index (exits edit mode and marks screen dirty).
    pub fn set_focus(&mut self, index: usize) {
        self.focus.exit_edit();
        self.focus.set_current(index);
        self.dirty_region.mark_full();
    }

    /// Programmatically focuses the widget tagged with `.with_focus_id(id)` on the next render or event pass.
    pub fn focus_by_id(&mut self, id: FocusId) {
        self.focus.request_focus_id(id);
        self.dirty_region.mark_full();
    }

    /// Programmatically advances focus to the next focusable widget (exits edit mode and marks screen dirty).
    pub fn focus_next(&mut self) {
        self.focus.exit_edit();
        self.focus.next();
        self.dirty_region.mark_full();
    }

    /// Programmatically moves focus to the previous focusable widget (exits edit mode and marks screen dirty).
    pub fn focus_prev(&mut self) {
        self.focus.exit_edit();
        self.focus.prev();
        self.dirty_region.mark_full();
    }

    /// Exits encoder edit mode if currently active (marks screen dirty when changed).
    pub fn exit_edit(&mut self) {
        if self.focus.is_editing() {
            self.focus.exit_edit();
            self.dirty_region.mark_full();
        }
    }

    /// Customizes touch gesture thresholds (such as long-press duration, repeat interval, and drag/swipe thresholds).
    pub fn set_gesture_config(&mut self, config: GestureConfig) {
        self.gesture.set_config(config);
    }

    /// Marks the entire screen dirty for redraw (e.g., when external application state changes).
    pub fn mark_dirty(&mut self) {
        self.dirty_region.mark_full();
    }

    /// Marks a specific local rectangle as dirty (for partial dirty-rect updates, greatly reducing SPI/CPU overhead).
    pub fn invalidate_rect(&mut self, rect: Rect) {
        self.dirty_region.mark_rect(rect);
    }

    /// Returns the current set of dirty rectangles pending redraw.
    #[must_use]
    pub const fn dirty_region(&self) -> &DirtyRegion<8> {
        &self.dirty_region
    }

    /// Returns `true` if a redraw is needed.
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.dirty_region.is_dirty()
    }

    /// Processes raw physical input and returns the full [`EventResult<Msg>`]
    /// (distinguishing `Consumed` from `Ignored` for system-level fallbacks like global Back/Sleep keys).
    pub fn handle_raw_input_result<State, Msg, K, Mapper>(
        &mut self,
        state: &mut State,
        input: RawInput<K>,
        mapper: &Mapper,
    ) -> EventResult<Msg>
    where
        Root: Widget<State, Msg>,
        Mapper: InputMapper<K>,
    {
        if let RawInput::Touch { pos, state: tstate } = input {
            let batch = self.gesture.on_touch(pos, tstate);
            return self.dispatch_event_batch(state, batch);
        }

        // Dedicated encoder push-button (`SW` pin): release-on-short `Confirm`, hold `LongConfirm` (zero misfire).
        if let RawInput::EncoderButton(btn_state) = input {
            return match btn_state {
                KeyState::Down => {
                    self.gesture.on_confirm_down();
                    EventResult::Consumed
                }
                KeyState::Up => {
                    let batch = self.gesture.on_confirm_up();
                    self.dispatch_event_batch(state, batch)
                }
            };
        }

        // Physical rotary encoder rotation with multi-step `delta` preservation (and legacy `pressed: true` pulse).
        if let RawInput::Encoder { delta, pressed } = input {
            if pressed {
                return self.handle_event_result(state, UiEvent::Nav(NavEvent::Confirm));
            }
            if delta == 0 {
                return EventResult::Ignored;
            }
            if self.focus.is_editing() {
                return self.handle_event_result(state, UiEvent::Nav(NavEvent::Adjust(i16::from(delta))));
            }
            let step_ev = if delta > 0 {
                UiEvent::Nav(NavEvent::Next)
            } else {
                UiEvent::Nav(NavEvent::Prev)
            };
            let steps = delta.unsigned_abs();
            let mut result = EventResult::Ignored;
            for _ in 0..steps {
                match self.handle_event_result(state, step_ev) {
                    EventResult::Emit(msg) => {
                        if !matches!(result, EventResult::Emit(_)) {
                            result = EventResult::Emit(msg);
                        }
                    }
                    EventResult::Consumed => {
                        if matches!(result, EventResult::Ignored) {
                            result = EventResult::Consumed;
                        }
                    }
                    EventResult::Ignored => {}
                }
            }
            return result;
        }

        if let RawInput::Key {
            code,
            state: KeyState::Up,
        } = input
        {
            if matches!(
                mapper.map(RawInput::Key {
                    code,
                    state: KeyState::Down,
                }),
                Some(UiEvent::Nav(NavEvent::Confirm))
            ) {
                let batch = self.gesture.on_confirm_up();
                return self.dispatch_event_batch(state, batch);
            }
            self.gesture.on_nav_key_up();
            return EventResult::Ignored;
        }

        let is_key_down = matches!(
            input,
            RawInput::Key {
                state: KeyState::Down,
                ..
            }
        );
        let Some(event) = mapper.map(input) else {
            return EventResult::Ignored;
        };
        if is_key_down && let UiEvent::Nav(nav) = event {
            if nav == NavEvent::Confirm {
                // Release-on-short Confirm so holding Enter/Confirm fires LongConfirm without misfiring Confirm.
                self.gesture.on_confirm_down();
                return EventResult::Consumed;
            }
            self.gesture.on_nav_key_down(nav);
        }
        self.handle_event_result(state, event)
    }

    fn dispatch_event_batch<State, Msg>(
        &mut self,
        state: &mut State,
        batch: crate::input::EventBatch,
    ) -> EventResult<Msg>
    where
        Root: Widget<State, Msg>,
    {
        let mut result = EventResult::Ignored;
        for event in batch.iter() {
            match self.handle_event_result(state, event) {
                EventResult::Emit(msg) => {
                    if !matches!(result, EventResult::Emit(_)) {
                        result = EventResult::Emit(msg);
                    }
                }
                EventResult::Consumed => {
                    if matches!(result, EventResult::Ignored) {
                        result = EventResult::Consumed;
                    }
                }
                EventResult::Ignored => {}
            }
        }
        result
    }

    /// Processes raw physical input (touch uses the built-in gesture state machine; keys/encoder use `InputMapper`).
    pub fn handle_raw_input<State, Msg, K, Mapper>(
        &mut self,
        state: &mut State,
        input: RawInput<K>,
        mapper: &Mapper,
    ) -> Option<Msg>
    where
        Root: Widget<State, Msg>,
        Mapper: InputMapper<K>,
    {
        self.handle_raw_input_result(state, input, mapper).into_msg()
    }

    /// Handles a semantic UI event and returns the full [`EventResult<Msg>`] (`Ignored`, `Consumed`, or `Emit(Msg)`).
    pub fn handle_event_result<State, Msg>(
        &mut self,
        state: &mut State,
        event: UiEvent,
    ) -> EventResult<Msg>
    where
        Root: Widget<State, Msg>,
    {
        self.focus.set_total(self.root.focus_count(state));
        let root_rect = Rect::from_origin_size(Point::ZERO, self.viewport);

        // In edit mode, encoder steps (Prev/Next) map to Adjust(-1/+1) for the active widget or overlay
        let effective_event = if self.focus.is_editing() {
            match event {
                UiEvent::Nav(NavEvent::Next) => UiEvent::Nav(NavEvent::Adjust(1)),
                UiEvent::Nav(NavEvent::Prev) => UiEvent::Nav(NavEvent::Adjust(-1)),
                other => other,
            }
        } else {
            event
        };

        // 1. Overlays intercept events first (e.g., an expanded floating dropdown)
        {
            let mut overlay_ctx = EventCtx {
                theme: &self.theme,
                inherited: InheritedStyle::root(),
                fonts: &self.fonts,
                focus: &mut self.focus,
                focus_cursor: 0,
                changed: false,
            };
            let res = self
                .root
                .handle_overlay_event(state, root_rect, effective_event, &mut overlay_ctx);
            if res.is_handled() {
                if overlay_ctx.changed || matches!(res, EventResult::Emit(_)) {
                    self.dirty_region.mark_full();
                }
                return res;
            }
        }

        // 2. Touch press automatically exits encoder edit mode for direct touch responsiveness
        if matches!(effective_event, UiEvent::Pointer(PointerEvent::PressDown(_)))
            && self.focus.is_editing()
        {
            self.focus.exit_edit();
            self.dirty_region.mark_full();
        }

        // 3. Move focus backward/forward in navigation mode
        if !self.focus.is_editing() {
            match effective_event {
                UiEvent::Nav(NavEvent::Next) => {
                    self.focus.next();
                    self.dirty_region.mark_full();
                    return EventResult::Consumed;
                }
                UiEvent::Nav(NavEvent::Prev) => {
                    self.focus.prev();
                    self.dirty_region.mark_full();
                    return EventResult::Consumed;
                }
                _ => {}
            }
        }

        // 4. Dispatch normally to the widget tree
        let mut ctx = EventCtx {
            theme: &self.theme,
            inherited: InheritedStyle::root(),
            fonts: &self.fonts,
            focus: &mut self.focus,
            focus_cursor: 0,
            changed: false,
        };
        let res = self
            .root
            .handle_event(state, root_rect, effective_event, &mut ctx);
        if ctx.changed || matches!(res, EventResult::Emit(_)) {
            self.dirty_region.mark_full();
        }
        // Global long-press Confirm = Back fallback (essential for single-knob EC11 boards without a Back key):
        // widgets with explicit `.on_long_press(...)` already consumed `LongConfirm` above.
        if !res.is_handled() && matches!(effective_event, UiEvent::Nav(NavEvent::LongConfirm)) {
            if self.focus.is_editing() {
                self.focus.exit_edit();
                self.dirty_region.mark_full();
                return EventResult::Consumed;
            }
            return self.handle_event_result(state, UiEvent::Nav(NavEvent::Back));
        }

        // Global anti-deadlock failsafe: if the focused widget does not support edit mode
        // (e.g., after a dynamic UI transition), auto-exit edit mode on unhandled Back/Adjust.
        if !res.is_handled() && self.focus.is_editing() {
            match effective_event {
                UiEvent::Nav(NavEvent::Back) => {
                    self.focus.exit_edit();
                    self.dirty_region.mark_full();
                    return EventResult::Consumed;
                }
                UiEvent::Nav(NavEvent::Adjust(delta)) => {
                    self.focus.exit_edit();
                    if delta > 0 {
                        self.focus.next();
                    } else if delta < 0 {
                        self.focus.prev();
                    }
                    self.dirty_region.mark_full();
                    return EventResult::Consumed;
                }
                _ => {}
            }
        }
        res
    }

    /// Handles a semantic UI event (coordinates overlay interception, direct touch interaction, and encoder edit mode).
    pub fn handle_event<State, Msg>(&mut self, state: &mut State, event: UiEvent) -> Option<Msg>
    where
        Root: Widget<State, Msg>,
    {
        self.handle_event_result(state, event).into_msg()
    }

    /// Advances gesture long-press/repeat timers and dispatches `LongPress` / `LongPressRepeat` events if triggered.
    pub fn tick_gestures<State, Msg>(&mut self, state: &mut State, dt_ms: u32) -> Option<Msg>
    where
        Root: Widget<State, Msg>,
    {
        let batch = self.gesture.tick(dt_ms);
        let mut result = None;
        for event in batch.iter() {
            if let Some(msg) = self.handle_event(state, event)
                && result.is_none()
            {
                result = Some(msg);
            }
        }
        result
    }

    /// Advances global animations and records fine-grained widget / focus-ring / perf-overlay dirty rectangles.
    pub fn tick<State, Msg>(&mut self, dt_ms: u32) -> bool
    where
        Root: Widget<State, Msg>,
    {
        let prev_ring = self.focus.active_ring_rect();
        let focus_moved = self.focus.tick(dt_ms);
        let tree_moved = self.root.tick_dirty(dt_ms, &mut self.dirty_region);

        #[cfg(feature = "perf-overlay")]
        let perf_dirty = {
            let fps_changed = self.fps_counter.tick(dt_ms);
            if fps_changed {
                self.perf_stats.fps = self.fps_counter.fps();
            }
            if fps_changed && self.perf_config.is_visible() {
                self.invalidate_perf_overlay();
                true
            } else {
                false
            }
        };
        #[cfg(not(feature = "perf-overlay"))]
        let perf_dirty = false;

        if focus_moved {
            let pad = match self.focus_ring {
                FocusRingStyle::Outline { offset, width, .. } => i32::from(offset)
                    .max(0)
                    .saturating_add(i32::from(width))
                    .saturating_add(2),
                FocusRingStyle::None => 0,
            };
            let mut marked = false;
            if let Some(r) = prev_ring {
                self.dirty_region.mark_rect(inflate_rect(r, pad));
                marked = true;
            }
            if let Some(r) = self.focus.active_ring_rect() {
                self.dirty_region.mark_rect(inflate_rect(r, pad));
                marked = true;
            }
            if !marked {
                self.dirty_region.mark_full();
            }
        }

        tree_moved || perf_dirty || focus_moved
    }

    /// Returns the suggested delay in milliseconds until the next UI redraw, animation frame,
    /// long-press/repeat timer, or performance overlay update.
    ///
    /// - Returns `Some(0)` if dirty regions are ready to render right now.
    /// - Returns `Some(ms)` when animations, scrolling, cursor blink, or held gestures are active.
    /// - Returns `None` when the entire UI is stationary, allowing battery-powered MCUs to enter WFI / Deep Sleep until an external input interrupt arrives.
    #[must_use]
    pub fn next_tick_in_ms<State, Msg>(&self) -> Option<u32>
    where
        Root: Widget<State, Msg>,
    {
        if self.dirty_region.is_dirty() {
            return Some(0);
        }
        let mut next = min_opt_ms(
            self.focus.next_tick_in_ms(),
            self.gesture.next_tick_in_ms(),
        );
        next = min_opt_ms(next, self.root.next_tick_in_ms());
        #[cfg(feature = "perf-overlay")]
        if self.perf_config.is_visible() {
            next = min_opt_ms(next, Some(self.fps_counter.next_tick_in_ms()));
        }
        next
    }

    /// Redraws only the current dirty regions and returns the flushed [`DirtyRegion`] (for SPI/DMA partial screen updates).
    ///
    /// Skips rendering altogether and returns an empty `DirtyRegion` if nothing is dirty.
    pub fn render_dirty<State, Msg, R>(
        &mut self,
        state: &State,
        renderer: &mut R,
    ) -> Result<DirtyRegion<8>, R::Error>
    where
        Root: Widget<State, Msg>,
        R: Renderer,
    {
        if !self.dirty_region.is_dirty() {
            return Ok(DirtyRegion::new());
        }
        let vp = renderer.viewport();
        self.viewport = vp;

        let mut flushed = self.dirty_region;
        self.dirty_region.clear();
        self.in_band_frame = false;
        let rects_len = flushed.resolve(vp).len();

        for i in 0..rects_len {
            if let Some(clip_rect) = flushed.get(i) {
                self.render_clipped(state, renderer, clip_rect, i > 0, i + 1 == rects_len)?;
            }
        }
        Ok(flushed)
    }

    /// Renders a single horizontal/rectangular band (for low-RAM strip framebuffers and Ping-Pong DMA).
    ///
    /// Pass `is_last_band = true` on the final band of a frame to record the FPS sample and clear dirty flags.
    pub fn render_band<State, Msg, R>(
        &mut self,
        state: &State,
        renderer: &mut R,
        band_rect: Rect,
        is_last_band: bool,
    ) -> Result<(), R::Error>
    where
        Root: Widget<State, Msg>,
        R: Renderer,
    {
        let vp = renderer.viewport();
        self.viewport = vp;
        let is_subsequent = self.in_band_frame;
        self.render_clipped(state, renderer, band_rect, is_subsequent, is_last_band)?;
        self.in_band_frame = !is_last_band;
        if is_last_band {
            self.dirty_region.clear();
        }
        Ok(())
    }

    /// Renders the entire UI to any backend implementing `Renderer`.
    pub fn render<State, Msg, R>(
        &mut self,
        state: &State,
        renderer: &mut R,
    ) -> Result<(), R::Error>
    where
        Root: Widget<State, Msg>,
        R: Renderer,
    {
        let vp = renderer.viewport();
        self.viewport = vp;
        self.in_band_frame = false;
        let root_rect = Rect::from_origin_size(Point::ZERO, vp);
        self.render_clipped(state, renderer, root_rect, false, true)?;
        self.dirty_region.clear();
        Ok(())
    }

    fn render_clipped<State, Msg, R>(
        &mut self,
        state: &State,
        renderer: &mut R,
        clip_rect: Rect,
        is_subsequent_band: bool,
        record_fps: bool,
    ) -> Result<(), R::Error>
    where
        Root: Widget<State, Msg>,
        R: Renderer,
    {
        let vp = renderer.viewport();
        let root_rect = Rect::from_origin_size(Point::ZERO, vp);

        if !is_subsequent_band {
            self.frame_id = self.frame_id.wrapping_add(1);
            if self.frame_id == 0 {
                self.frame_id = 1;
            }
            self.focus.set_total(self.root.focus_count(state));
            self.focus.begin_frame();
        }

        let mut clipped = ClippedRenderer::new(renderer);
        if clip_rect != root_rect {
            clipped.set_raster_clip(clip_rect);
        }
        clipped.fill_rect(clip_rect, self.theme.color(ColorToken::Background))?;

        // 1. Normal pass + 2. Top-level overlay pass (floating dropdowns escape the parent clip stack)
        {
            let mut ctx = RenderCtx {
                theme: &self.theme,
                inherited: InheritedStyle::root(),
                fonts: &self.fonts,
                renderer: &mut clipped,
                focus: &mut self.focus,
                focus_cursor: 0,
                frame_id: self.frame_id,
                is_subsequent_band,
            };
            self.root.render(state, root_rect, &mut ctx)?;
            self.root.render_overlay(state, root_rect, &mut ctx)?;
        }

        // 3. Draw the smoothly sliding global focus ring per config (switches to thicker primary-color stroke in edit mode)
        if let FocusRingStyle::Outline {
            width,
            radius,
            offset,
            color,
        } = self.focus_ring
            && let Some(ring_rect) = self.focus.active_ring_rect()
        {
            let off = i32::from(offset);
            let expand = (off.saturating_mul(2)) as i64;
            let new_w = (i64::from(ring_rect.size.width) + expand).max(0) as u32;
            let new_h = (i64::from(ring_rect.size.height) + expand).max(0) as u32;
            let expanded = Rect::new(
                ring_rect.left().saturating_sub(off),
                ring_rect.top().saturating_sub(off),
                new_w,
                new_h,
            );
            let ring_color = if self.focus.is_editing() {
                self.theme.color(ColorToken::Primary)
            } else {
                color.resolve(&self.theme)
            };
            let ring_width = if self.focus.is_editing() {
                width.saturating_add(1)
            } else {
                width
            };
            clipped.draw_rounded_rect(expanded, radius, None, Some((ring_width, ring_color)))?;
        }

        if record_fps {
            // Clear any unresolved programmatic focus request after a complete frame pass so an
            // unmounted FocusId never hijacks focus unexpectedly on a much later route change.
            self.focus.clear_pending_id();
        }

        // 4. System performance overlay (only compiled and drawn when the perf-overlay feature is enabled)
        #[cfg(feature = "perf-overlay")]
        {
            if record_fps {
                self.fps_counter.record_frame();
            }
            self.last_perf_rect = CompactRect::from_rect(perf_overlay_rect(
                vp,
                &self.fonts,
                self.perf_config,
                self.perf_stats,
            ));
            render_perf_overlay(
                &mut clipped,
                &self.fonts,
                &self.theme,
                self.perf_config,
                self.perf_stats,
            )?;
        }
        #[cfg(not(feature = "perf-overlay"))]
        let _ = record_fps;

        Ok(())
    }
}

#[inline]
const fn inflate_rect(r: Rect, pad: i32) -> Rect {
    let p = if pad < 0 { 0 } else { pad };
    Rect::new(
        r.origin.x.saturating_sub(p),
        r.origin.y.saturating_sub(p),
        r.size.width.saturating_add((p as u32).saturating_mul(2)),
        r.size.height.saturating_add((p as u32).saturating_mul(2)),
    )
}
