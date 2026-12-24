//! Unified input system: physical layer (touch / keys / encoder + calibration) -> gesture recognition -> semantic layer (navigation + pointer + focus management).

mod calibration;
mod events;
mod focus;
mod gesture;
mod mapper;

pub use calibration::TouchCalibration;
pub use events::{
    DefaultKey, EventResult, KeyState, NavEvent, PointerEvent, RawInput, SwipeDirection,
    TouchState, UiEvent,
};
pub use focus::{FocusId, FocusManager, FocusRingStyle};
pub use gesture::{EventBatch, GestureConfig, GestureRecognizer};
pub use mapper::{DefaultInputMapper, InputMapper};
