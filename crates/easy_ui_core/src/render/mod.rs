//! Rendering abstraction layer: minimal `Renderer` primitives, 256-level SDF anti-aliased drawing,
//! clip stack, rotation wrapper, font providers, zero-copy `.euf` fonts, and unified box-model rendering.

mod box_model;
mod clip;
mod dirty;
mod euf;
mod font;
mod renderer;
mod rotation;

pub use box_model::render_box;
pub use clip::ClipStack;
pub use dirty::{DirtyRectsIter, DirtyRegion};
pub use euf::{
    EUF_ENTRY_SIZE, EUF_HEADER_SIZE, EUF_MAGIC, EUF2_ENTRY_SIZE, EUF2_MAGIC, EufFont,
    EufFontFamily, EufFontTable,
};
pub use font::{
    BuiltinFont, BuiltinFontMeasurer, FontProvider, GrayscaleFont, GrayscaleGlyph, TextMeasurer,
    draw_text_with, glyph_8x8, measure_text_with,
};
pub use renderer::{ClippedRenderer, Renderer};
pub use rotation::{RotatedRenderer, Rotation};
