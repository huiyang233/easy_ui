//! Trait for mapping physical input to semantic events (supports custom low-button hardware).

use crate::input::events::{DefaultKey, KeyState, NavEvent, PointerEvent, RawInput, TouchState, UiEvent};

/// Custom physical input mapper.
pub trait InputMapper<K> {
    /// Maps raw physical input to a unified semantic `UiEvent`, returning `None` if ignored.
    #[must_use]
    fn map(&self, input: RawInput<K>) -> Option<UiEvent>;
}

/// Default input mapper supporting touchscreens, 3-action rotary encoders, and standard directional/confirm keys.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultInputMapper;

impl InputMapper<DefaultKey> for DefaultInputMapper {
    fn map(&self, input: RawInput<DefaultKey>) -> Option<UiEvent> {
        match input {
            RawInput::Touch { pos, state } => {
                let pe = match state {
                    TouchState::Down => PointerEvent::PressDown(pos),
                    TouchState::Move => PointerEvent::DragMove {
                        start: pos,
                        current: pos,
                        delta: crate::geometry::Point::ZERO,
                    },
                    TouchState::Up => PointerEvent::PressUp(pos),
                    TouchState::Cancel => PointerEvent::Cancel,
                };
                Some(UiEvent::Pointer(pe))
            }
            RawInput::Encoder { delta, pressed } => {
                if pressed {
                    Some(UiEvent::Nav(NavEvent::Confirm))
                } else if delta > 0 {
                    Some(UiEvent::Nav(NavEvent::Next))
                } else if delta < 0 {
                    Some(UiEvent::Nav(NavEvent::Prev))
                } else {
                    None
                }
            }
            RawInput::EncoderButton(state) => {
                if state == KeyState::Down {
                    Some(UiEvent::Nav(NavEvent::Confirm))
                } else {
                    None
                }
            }
            RawInput::Key { code, state } => {
                if state != KeyState::Down {
                    return None;
                }
                let nav = match code {
                    DefaultKey::Up | DefaultKey::Left => NavEvent::Prev,
                    DefaultKey::Down | DefaultKey::Right | DefaultKey::Tab => NavEvent::Next,
                    DefaultKey::Enter => NavEvent::Confirm,
                    DefaultKey::Back => NavEvent::Back,
                };
                Some(UiEvent::Nav(nav))
            }
            RawInput::Wheel { delta_y } => Some(UiEvent::Pointer(PointerEvent::Scroll(delta_y))),
        }
    }
}
