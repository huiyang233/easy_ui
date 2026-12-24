//! Zero-allocation gesture and long-press recognition state machine (Click / LongPress / Repeat / Drag / Swipe / Cancel).

use crate::geometry::Point;
use crate::input::events::{NavEvent, PointerEvent, SwipeDirection, TouchState, UiEvent};

/// Gesture recognition threshold configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GestureConfig {
    /// Minimum movement distance in pixels to trigger a drag.
    pub drag_threshold_px: i32,
    /// Minimum total displacement in pixels to trigger a swipe.
    pub swipe_threshold_px: i32,
    /// Maximum duration in milliseconds to qualify as a swipe.
    pub swipe_max_ms: u32,
    /// Hold duration threshold in milliseconds to trigger a long press.
    pub long_press_ms: u32,
    /// Repeat interval in milliseconds after a long press triggers.
    pub repeat_interval_ms: u32,
}

impl Default for GestureConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl GestureConfig {
    /// Default gesture thresholds (tuned for typical embedded touchscreens and mouse simulation).
    pub const DEFAULT: Self = Self {
        drag_threshold_px: 6,
        swipe_threshold_px: 36,
        swipe_max_ms: 350,
        long_press_ms: 500,
        repeat_interval_ms: 120,
    };
}

/// Fixed-capacity event batch emitted by a single input step (zero heap allocation).
#[derive(Clone, Copy, Debug, Default)]
pub struct EventBatch {
    events: [Option<UiEvent>; 3],
    len: usize,
}

impl EventBatch {
    /// Creates an empty event batch.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            events: [None; 3],
            len: 0,
        }
    }

    /// Pushes an event (safely ignored if full, never panics).
    pub fn push(&mut self, event: UiEvent) {
        if let Some(slot) = self.events.get_mut(self.len) {
            *slot = Some(event);
            self.len = self.len.saturating_add(1);
        }
    }

    /// Iterates over the emitted semantic events in order.
    pub fn iter(&self) -> impl Iterator<Item = UiEvent> + '_ {
        self.events.iter().take(self.len).filter_map(|e| *e)
    }
}

/// Zero-allocation touch gesture, long-press, and key-hold auto-repeat recognizer state machine.
#[derive(Clone, Copy, Debug)]
pub struct GestureRecognizer {
    config: GestureConfig,
    pressed: bool,
    start_pos: Point,
    last_pos: Point,
    dragging: bool,
    long_pressed: bool,
    elapsed_ms: u32,
    repeat_acc_ms: u32,
    held_nav: Option<NavEvent>,
    key_elapsed_ms: u32,
    key_repeat_acc_ms: u32,
    key_repeating: bool,
    confirm_held: bool,
    confirm_long_fired: bool,
    confirm_elapsed_ms: u32,
    confirm_repeat_acc_ms: u32,
}

impl Default for GestureRecognizer {
    fn default() -> Self {
        Self::new(GestureConfig::DEFAULT)
    }
}

impl GestureRecognizer {
    /// Creates a gesture recognizer with the given configuration.
    #[must_use]
    pub const fn new(config: GestureConfig) -> Self {
        Self {
            config,
            pressed: false,
            start_pos: Point::ZERO,
            last_pos: Point::ZERO,
            dragging: false,
            long_pressed: false,
            elapsed_ms: 0,
            repeat_acc_ms: 0,
            held_nav: None,
            key_elapsed_ms: 0,
            key_repeat_acc_ms: 0,
            key_repeating: false,
            confirm_held: false,
            confirm_long_fired: false,
            confirm_elapsed_ms: 0,
            confirm_repeat_acc_ms: 0,
        }
    }

    /// Starts tracking a held confirm / encoder push-button (`KeyState::Down`) for release-on-short
    /// `NavEvent::Confirm` vs. hold `NavEvent::LongConfirm` / `RepeatConfirm` discrimination.
    pub fn on_confirm_down(&mut self) {
        if !self.confirm_held {
            self.confirm_held = true;
            self.confirm_long_fired = false;
            self.confirm_elapsed_ms = 0;
            self.confirm_repeat_acc_ms = 0;
        }
    }

    /// Completes a confirm / encoder push-button press (`KeyState::Up`), emitting `NavEvent::Confirm`
    /// only if a long press has not already fired (zero misfire).
    #[must_use]
    pub fn on_confirm_up(&mut self) -> EventBatch {
        let mut batch = EventBatch::new();
        if self.confirm_held {
            let fired_long = self.confirm_long_fired;
            self.confirm_held = false;
            self.confirm_long_fired = false;
            self.confirm_elapsed_ms = 0;
            self.confirm_repeat_acc_ms = 0;
            if !fired_long {
                batch.push(UiEvent::Nav(NavEvent::Confirm));
            }
        }
        batch
    }

    #[inline]
    const fn active_key_repeat_interval_ms(&self) -> u32 {
        let base = self.config.repeat_interval_ms;
        if base == 0 {
            return 0;
        }
        // Stage-2 acceleration after holding for `2 * long_press_ms` (~1s): 3x faster (floor 35ms)
        let accel_after = self.config.long_press_ms.saturating_mul(2);
        if self.key_elapsed_ms >= accel_after {
            let fast = base / 3;
            if fast < 35 {
                if base < 35 { base } else { 35 }
            } else {
                fast
            }
        } else {
            base
        }
    }

    /// Starts tracking a held navigation key (`Prev` / `Next` / `Adjust`) for continuous auto-repeat.
    pub fn on_nav_key_down(&mut self, nav: NavEvent) {
        if matches!(nav, NavEvent::Prev | NavEvent::Next | NavEvent::Adjust(_)) {
            if self.held_nav != Some(nav) {
                self.held_nav = Some(nav);
                self.key_elapsed_ms = 0;
                self.key_repeat_acc_ms = 0;
                self.key_repeating = false;
            }
        } else {
            self.on_nav_key_up();
        }
    }

    /// Stops any active navigation key auto-repeat (called on key release).
    pub fn on_nav_key_up(&mut self) {
        self.held_nav = None;
        self.key_elapsed_ms = 0;
        self.key_repeat_acc_ms = 0;
        self.key_repeating = false;
    }

    /// Updates the gesture configuration.
    pub fn set_config(&mut self, config: GestureConfig) {
        self.config = config;
    }

    /// Processes a raw touch event and returns the resulting semantic event batch.
    #[must_use]
    pub fn on_touch(&mut self, pos: Point, state: TouchState) -> EventBatch {
        let mut batch = EventBatch::new();
        match state {
            TouchState::Down => {
                self.pressed = true;
                self.start_pos = pos;
                self.last_pos = pos;
                self.dragging = false;
                self.long_pressed = false;
                self.elapsed_ms = 0;
                self.repeat_acc_ms = 0;
                batch.push(UiEvent::Pointer(PointerEvent::PressDown(pos)));
            }
            TouchState::Move => {
                if !self.pressed {
                    return batch;
                }
                let delta = Point::new(
                    pos.x.saturating_sub(self.last_pos.x),
                    pos.y.saturating_sub(self.last_pos.y),
                );
                let total_x = pos.x.saturating_sub(self.start_pos.x).abs();
                let total_y = pos.y.saturating_sub(self.start_pos.y).abs();

                if !self.dragging
                    && (total_x >= self.config.drag_threshold_px
                        || total_y >= self.config.drag_threshold_px)
                {
                    self.dragging = true;
                    batch.push(UiEvent::Pointer(PointerEvent::DragStart {
                        start: self.start_pos,
                        current: pos,
                    }));
                }

                if self.dragging && (delta.x != 0 || delta.y != 0) {
                    batch.push(UiEvent::Pointer(PointerEvent::DragMove {
                        start: self.start_pos,
                        current: pos,
                        delta,
                    }));
                }
                self.last_pos = pos;
            }
            TouchState::Up => {
                if !self.pressed {
                    return batch;
                }
                let was_dragging = self.dragging;
                let was_long_pressed = self.long_pressed;
                let start = self.start_pos;
                let elapsed = self.elapsed_ms;
                self.reset();

                batch.push(UiEvent::Pointer(PointerEvent::PressUp(pos)));

                if was_dragging {
                    let total_delta = Point::new(
                        pos.x.saturating_sub(start.x),
                        pos.y.saturating_sub(start.y),
                    );
                    batch.push(UiEvent::Pointer(PointerEvent::DragEnd {
                        start,
                        end: pos,
                        total_delta,
                    }));

                    // Determine whether the drag qualifies as a fast swipe
                    if elapsed <= self.config.swipe_max_ms {
                        let abs_x = total_delta.x.abs();
                        let abs_y = total_delta.y.abs();
                        if abs_x >= self.config.swipe_threshold_px && abs_x >= abs_y {
                            let direction = if total_delta.x > 0 {
                                SwipeDirection::Right
                            } else {
                                SwipeDirection::Left
                            };
                            batch.push(UiEvent::Pointer(PointerEvent::Swipe {
                                direction,
                                start,
                                end: pos,
                            }));
                        } else if abs_y >= self.config.swipe_threshold_px {
                            let direction = if total_delta.y > 0 {
                                SwipeDirection::Down
                            } else {
                                SwipeDirection::Up
                            };
                            batch.push(UiEvent::Pointer(PointerEvent::Swipe {
                                direction,
                                start,
                                end: pos,
                            }));
                        }
                    }
                } else if !was_long_pressed {
                    batch.push(UiEvent::Pointer(PointerEvent::Click(pos)));
                }
            }
            TouchState::Cancel => {
                if self.pressed {
                    self.reset();
                    batch.push(UiEvent::Pointer(PointerEvent::Cancel));
                }
            }
        }
        batch
    }

    /// Advances touch hold and key-hold timers to emit `LongPress`, `LongPressRepeat`,
    /// and continuous navigation auto-repeat (`NavEvent::Prev` / `Next` / `Adjust`) events.
    #[must_use]
    pub fn tick(&mut self, dt_ms: u32) -> EventBatch {
        let mut batch = EventBatch::new();

        // 1. Touch long-press / repeat
        if self.pressed && !self.dragging {
            self.elapsed_ms = self.elapsed_ms.saturating_add(dt_ms);

            if !self.long_pressed {
                if self.elapsed_ms >= self.config.long_press_ms {
                    self.long_pressed = true;
                    self.repeat_acc_ms = 0;
                    batch.push(UiEvent::Pointer(PointerEvent::LongPress(self.last_pos)));
                }
            } else if self.config.repeat_interval_ms > 0 {
                self.repeat_acc_ms = self.repeat_acc_ms.saturating_add(dt_ms);
                if self.repeat_acc_ms >= self.config.repeat_interval_ms {
                    self.repeat_acc_ms = self
                        .repeat_acc_ms
                        .saturating_sub(self.config.repeat_interval_ms);
                    batch.push(UiEvent::Pointer(PointerEvent::LongPressRepeat(
                        self.last_pos,
                    )));
                }
            }
        }

        // 2. Physical key-hold continuous navigation / adjustment auto-repeat (with 2-stage acceleration)
        if let Some(nav) = self.held_nav
            && self.config.repeat_interval_ms > 0
        {
            let delay_ms = self.config.long_press_ms.saturating_mul(7) / 10;
            self.key_elapsed_ms = self.key_elapsed_ms.saturating_add(dt_ms);
            if !self.key_repeating {
                if self.key_elapsed_ms >= delay_ms {
                    self.key_repeating = true;
                    self.key_repeat_acc_ms = 0;
                    batch.push(UiEvent::Nav(nav));
                }
            } else {
                let interval = self.active_key_repeat_interval_ms();
                self.key_repeat_acc_ms = self.key_repeat_acc_ms.saturating_add(dt_ms);
                if interval > 0 && self.key_repeat_acc_ms >= interval {
                    self.key_repeat_acc_ms = self.key_repeat_acc_ms.saturating_sub(interval);
                    batch.push(UiEvent::Nav(nav));
                }
            }
        }

        // 3. Confirm / Encoder push-button long-press & repeat
        if self.confirm_held {
            self.confirm_elapsed_ms = self.confirm_elapsed_ms.saturating_add(dt_ms);
            if !self.confirm_long_fired {
                if self.confirm_elapsed_ms >= self.config.long_press_ms {
                    self.confirm_long_fired = true;
                    self.confirm_repeat_acc_ms = 0;
                    batch.push(UiEvent::Nav(NavEvent::LongConfirm));
                }
            } else if self.config.repeat_interval_ms > 0 {
                self.confirm_repeat_acc_ms = self.confirm_repeat_acc_ms.saturating_add(dt_ms);
                if self.confirm_repeat_acc_ms >= self.config.repeat_interval_ms {
                    self.confirm_repeat_acc_ms = self
                        .confirm_repeat_acc_ms
                        .saturating_sub(self.config.repeat_interval_ms);
                    batch.push(UiEvent::Nav(NavEvent::RepeatConfirm));
                }
            }
        }

        batch
    }

    /// Returns the milliseconds until the next long-press or key-repeat event is due,
    /// or `None` when no touch or navigation key is actively held (allowing MCU deep sleep).
    #[must_use]
    pub const fn next_tick_in_ms(&self) -> Option<u32> {
        let touch_ms = if self.pressed && !self.dragging {
            if !self.long_pressed {
                Some(self.config.long_press_ms.saturating_sub(self.elapsed_ms))
            } else if self.config.repeat_interval_ms > 0 {
                Some(
                    self.config
                        .repeat_interval_ms
                        .saturating_sub(self.repeat_acc_ms),
                )
            } else {
                None
            }
        } else {
            None
        };

        let key_ms = if self.held_nav.is_some() && self.config.repeat_interval_ms > 0 {
            let delay_ms = self.config.long_press_ms.saturating_mul(7) / 10;
            if !self.key_repeating {
                Some(delay_ms.saturating_sub(self.key_elapsed_ms))
            } else {
                let interval = self.active_key_repeat_interval_ms();
                Some(interval.saturating_sub(self.key_repeat_acc_ms))
            }
        } else {
            None
        };

        let confirm_ms = if self.confirm_held {
            if !self.confirm_long_fired {
                Some(self.config.long_press_ms.saturating_sub(self.confirm_elapsed_ms))
            } else if self.config.repeat_interval_ms > 0 {
                Some(
                    self.config
                        .repeat_interval_ms
                        .saturating_sub(self.confirm_repeat_acc_ms),
                )
            } else {
                None
            }
        } else {
            None
        };

        let tk = match (touch_ms, key_ms) {
            (Some(a), Some(b)) => Some(if a < b { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        match (tk, confirm_ms) {
            (Some(a), Some(b)) => Some(if a < b { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    fn reset(&mut self) {
        self.pressed = false;
        self.dragging = false;
        self.long_pressed = false;
        self.elapsed_ms = 0;
        self.repeat_acc_ms = 0;
    }
}
