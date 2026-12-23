//! Core `App` main-loop orchestration (integrating gesture recognition, theme, focus ring configuration, and rendering).

#[cfg(feature = "perf-overlay")]
use crate::app::perf::{FpsCounter, render_perf_overlay};
use crate::app::perf::{PerfOverlayConfig, PerfStats};
use crate::geometry::{Point, Rect, Size};
use crate::input::{
    FocusManager, FocusRingStyle, GestureConfig, GestureRecognizer, InputMapper, KeyState,
    NavEvent, PointerEvent, RawInput, UiEvent,
};
use crate::layout::{EventCtx, RenderCtx};
use crate::render::{BuiltinFont, ClippedRenderer, DirtyRegion, FontProvider, Renderer};
use crate::style::InheritedStyle;
use crate::theme::{ColorToken, Theme};
use crate::widget::Widget;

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
        }
    }
}

impl<Root, F: FontProvider> App<Root, F> {
    /// Creates an `App` with a custom font provider (supports `EufFont` / `EufFontFamily` / `TtfFont`).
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
                    self.dirty_region.mark_full();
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
        if let RawInput::Touch { pos, state: tstate } = input {
            let batch = self.gesture.on_touch(pos, tstate);
            let mut result = None;
            for event in batch.iter() {
                if let Some(msg) = self.handle_event(state, event)
                    && result.is_none()
                {
                    result = Some(msg);
                }
            }
            return result;
        }

        if let RawInput::Key {
            state: KeyState::Up,
            ..
        } = input
        {
            self.gesture.on_nav_key_up();
            return None;
        }

        let is_key_down = matches!(
            input,
            RawInput::Key {
                state: KeyState::Down,
                ..
            }
        );
        let event = mapper.map(input)?;
        if is_key_down && let UiEvent::Nav(nav) = event {
            self.gesture.on_nav_key_down(nav);
        }
        self.handle_event(state, event)
    }

    /// Handles a semantic UI event (coordinates overlay interception, direct touch interaction, and encoder edit mode).
    pub fn handle_event<State, Msg>(&mut self, state: &mut State, event: UiEvent) -> Option<Msg>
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
                let msg = res.into_msg();
                if overlay_ctx.changed || msg.is_some() {
                    self.dirty_region.mark_full();
                }
                return msg;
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
                    return None;
                }
                UiEvent::Nav(NavEvent::Prev) => {
                    self.focus.prev();
                    self.dirty_region.mark_full();
                    return None;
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
        let msg = self
            .root
            .handle_event(state, root_rect, effective_event, &mut ctx)
            .into_msg();
        if ctx.changed || msg.is_some() {
            self.dirty_region.mark_full();
        }
        msg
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

    /// Advances global animations (also updates FPS when `perf-overlay` is enabled).
    ///
    /// When only the sliding focus ring moves, marks only the union of previous and current ring
    /// bounds dirty instead of forcing a full-screen redraw.
    pub fn tick<State, Msg>(&mut self, dt_ms: u32) -> bool
    where
        Root: Widget<State, Msg>,
    {
        let prev_ring = self.focus.active_ring_rect();
        let focus_moved = self.focus.tick(dt_ms);
        let tree_moved = self.root.tick(dt_ms);
        #[cfg(feature = "perf-overlay")]
        let perf_dirty = {
            let fps_changed = self.fps_counter.tick(dt_ms);
            if fps_changed {
                self.perf_stats.fps = self.fps_counter.fps();
            }
            fps_changed && self.perf_config.is_visible()
        };
        #[cfg(not(feature = "perf-overlay"))]
        let perf_dirty = false;

        if tree_moved || perf_dirty {
            self.dirty_region.mark_full();
            true
        } else if focus_moved {
            let pad = match self.focus_ring {
                FocusRingStyle::Outline { offset, width, .. } => {
                    i32::from(offset).max(0).saturating_add(i32::from(width)).saturating_add(2)
                }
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
            true
        } else {
            false
        }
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
            if let Some(&clip_rect) = flushed.as_slice().get(i) {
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

        // 4. System performance overlay (only compiled and drawn when the perf-overlay feature is enabled)
        #[cfg(feature = "perf-overlay")]
        {
            if record_fps {
                self.fps_counter.record_frame();
            }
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
