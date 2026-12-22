//! Styling system: box-model styles, style inheritance, the `Styled` trait, and the `impl_styled!` macro.

mod styled;
mod types;

pub use styled::Styled;
pub use types::{
    Axis, Border, CrossAlign, FontId, InheritedStyle, MainAlign, Overflow, Position, Style,
};
