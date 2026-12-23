//! Styling system (two-layer `Style` + `LayoutStyle`, `const fn` presets, `Styled` / `ContainerStyled` / `ScrollStyled`, `StyleRef`, and context inheritance).

mod styled;
mod types;

pub use styled::{ContainerStyled, ScrollStyled, Styled};
pub use types::{
    Anchor, Axis, Background, Border, BorderSides, CrossAlign, FontId, GradientDir,
    InheritedStyle, LayoutStyle, MainAlign, Overflow, Position, StateStyles, Style, StyleRef,
    TextAlign, Visibility, VisualOverride,
};
