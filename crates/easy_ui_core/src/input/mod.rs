//! Unified input system: physical layer (touch / keys / encoder) -> gesture recognition -> semantic layer (navigation + pointer + focus management).

mod events;
mod focus;
mod gesture;
mod mapper;

pub use events::{
    DefaultKey, EventResult, KeyState, NavEvent, PointerEvent, RawInput, SwipeDirection,
    TouchState, UiEvent,
};
pub use focus::{FocusManager, FocusRingStyle};
pub use gesture::{EventBatch, GestureConfig, GestureRecognizer};
pub use mapper::{DefaultInputMapper, InputMapper};
