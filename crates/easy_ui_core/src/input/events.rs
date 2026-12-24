//! Physical input events and semantic UI event definitions.

use crate::geometry::Point;

/// Touch / pointer physical state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchState {
    /// Pressed down.
    Down,
    /// Moved.
    Move,
    /// Released.
    Up,
    /// Touch interrupted or cancelled by the system.
    Cancel,
}

/// Physical key state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// Key pressed.
    Down,
    /// Key released.
    Up,
}

/// Swipe gesture direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwipeDirection {
    /// Swipe upward.
    Up,
    /// Swipe downward.
    Down,
    /// Swipe left.
    Left,
    /// Swipe right.
    Right,
}

/// Built-in default key enum (users may also implement `InputMapper` for custom key types).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DefaultKey {
    /// Up arrow key.
    Up,
    /// Down arrow key.
    Down,
    /// Left arrow key.
    Left,
    /// Right arrow key.
    Right,
    /// Confirm / Enter key.
    Enter,
    /// Back / Cancel key.
    Back,
    /// Focus cycle (Tab) key.
    Tab,
}

/// Raw physical input reported by hardware drivers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawInput<K = DefaultKey> {
    /// Touch / mouse event.
    Touch {
        /// Screen coordinates.
        pos: Point,
        /// Touch state.
        state: TouchState,
    },
    /// Rotary encoder event (step rotation + legacy immediate confirm pulse).
    Encoder {
        /// Step delta (negative for previous item, positive for next item; `|delta| > 1` applies multi-step acceleration).
        delta: i8,
        /// Legacy immediate confirm pulse (`true` fires `NavEvent::Confirm` right away).
        /// For short-press vs. long-press (`LongConfirm`) discrimination, report the switch edges
        /// via [`RawInput::EncoderButton`].
        pressed: bool,
    },
    /// Rotary encoder push-button (`SW` pin) press/release edge for short-press (`Confirm`) vs. long-press (`LongConfirm`).
    EncoderButton(KeyState),
    /// Physical key event (supports custom key type `K`).
    Key {
        /// Key code.
        code: K,
        /// Key state.
        state: KeyState,
    },
    /// Scroll wheel event (helpful for desktop debugging, or mapped from an encoder).
    Wheel {
        /// Vertical scroll delta in pixels.
        delta_y: i32,
    },
}

/// Focus navigation and encoder semantic events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavEvent {
    /// Move focus to the previous item.
    Prev,
    /// Move focus to the next item.
    Next,
    /// Short-press confirm / activate the focused widget.
    Confirm,
    /// Long-press confirm (e.g., open settings menu or delete action).
    LongConfirm,
    /// Repeated confirm while long-pressing.
    RepeatConfirm,
    /// Back / exit the current layer.
    Back,
    /// Step adjustment in edit mode (e.g., adjusting a Slider or numeric input).
    Adjust(i16),
}

/// Semantic pointer and gesture events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerEvent {
    /// Initial press down.
    PressDown(Point),
    /// Released.
    PressUp(Point),
    /// Short click completed (triggered on release without dragging or long-pressing).
    Click(Point),
    /// Long press triggered (held beyond `long_press_ms`).
    LongPress(Point),
    /// Long-press repeat (fires every `repeat_interval_ms`).
    LongPressRepeat(Point),
    /// Interaction cancelled (used to safely reset widget pressed state).
    Cancel,
    /// Drag started (with origin and current point).
    DragStart {
        /// Drag start point.
        start: Point,
        /// Current point.
        current: Point,
    },
    /// Drag moved (with origin, current point, and step delta).
    DragMove {
        /// Drag start point.
        start: Point,
        /// Current point.
        current: Point,
        /// Displacement delta `(dx, dy)` relative to the previous position.
        delta: Point,
    },
    /// Drag ended (with origin, end point, and total displacement).
    DragEnd {
        /// Drag start point.
        start: Point,
        /// Drag end point.
        end: Point,
        /// Total displacement `end - start`.
        total_delta: Point,
    },
    /// Fast swipe gesture (for paging or swipe-back).
    Swipe {
        /// Swipe direction.
        direction: SwipeDirection,
        /// Start point.
        start: Point,
        /// End point.
        end: Point,
    },
    /// Direct scroll offset in pixels.
    Scroll(i32),
}

/// Unified semantic event consumed internally by the framework.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiEvent {
    /// Focus navigation / encoder event.
    Nav(NavEvent),
    /// Pointer / touch gesture event.
    Pointer(PointerEvent),
}

/// Result returned by [`Widget::handle_event`](crate::widget::Widget::handle_event) and
/// [`Widget::handle_overlay_event`](crate::widget::Widget::handle_overlay_event).
///
/// Makes event propagation explicit in the type system, replacing `Option<Msg>` + manual `ctx.consume()`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EventResult<Msg> {
    /// Event was not handled by this widget; parent/sibling containers may still process it.
    #[default]
    Ignored,
    /// Event was consumed internally (e.g., scrolling, dragging, edit-mode toggle) without emitting a message.
    Consumed,
    /// Event was consumed and produced a strongly-typed application message.
    Emit(Msg),
}

impl<Msg> EventResult<Msg> {
    /// Returns `true` if this event was consumed (either `Consumed` or `Emit`).
    #[inline]
    #[must_use]
    pub const fn is_handled(&self) -> bool {
        !matches!(self, Self::Ignored)
    }

    /// Extracts the emitted message, if any.
    #[inline]
    #[must_use]
    pub fn into_msg(self) -> Option<Msg> {
        match self {
            Self::Emit(msg) => Some(msg),
            Self::Ignored | Self::Consumed => None,
        }
    }

    /// Converts an `Option<Msg>` into `Emit(msg)` when `Some`, or `Consumed` when `None`.
    #[inline]
    #[must_use]
    pub fn consumed_or_emit(msg: Option<Msg>) -> Self {
        match msg {
            Some(m) => Self::Emit(m),
            None => Self::Consumed,
        }
    }

    /// Maps the inner message type while preserving `Ignored` / `Consumed`.
    #[inline]
    #[must_use]
    pub fn map<U>(self, f: impl FnOnce(Msg) -> U) -> EventResult<U> {
        match self {
            Self::Ignored => EventResult::Ignored,
            Self::Consumed => EventResult::Consumed,
            Self::Emit(m) => EventResult::Emit(f(m)),
        }
    }
}
