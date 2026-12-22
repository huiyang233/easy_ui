//! Unified `#![no_std]`, zero-heap-allocation error types for the `easy_ui` crate family.

use core::convert::Infallible;
use core::fmt;

/// Asset parsing and decoding errors (e.g., `.euf` / `.ttf` fonts, `.bmp` / `.jpg` / `.png` images).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AssetError {
    /// Invalid file header or magic bytes.
    InvalidHeader,
    /// Unsupported pixel format, bit depth, or compression mode.
    UnsupportedFormat,
    /// Incompatible asset format version.
    UnsupportedVersion,
    /// Input byte slice is truncated or shorter than declared by headers.
    TruncatedData,
    /// Asset dimensions exceed `u16::MAX` or configured limits.
    DimensionsTooLarge,
    /// Internal decoder failure on corrupted payload data.
    DecodeFailed,
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader => f.write_str("invalid asset header"),
            Self::UnsupportedFormat => f.write_str("unsupported asset format"),
            Self::UnsupportedVersion => f.write_str("unsupported asset version"),
            Self::TruncatedData => f.write_str("truncated asset data"),
            Self::DimensionsTooLarge => f.write_str("asset dimensions too large"),
            Self::DecodeFailed => f.write_str("asset decode failed"),
        }
    }
}

impl core::error::Error for AssetError {}

/// Buffer capacity and memory limit errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BufferError {
    /// Caller-provided destination slice or framebuffer is too small.
    InsufficientCapacity,
    /// Fixed-capacity internal stack (e.g., navigation or clip stack) is full.
    StackOverflow,
    /// Dynamic memory allocation failed (e.g., during runtime image decoding).
    OutOfMemory,
}

impl fmt::Display for BufferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsufficientCapacity => f.write_str("insufficient buffer capacity"),
            Self::StackOverflow => f.write_str("stack overflow"),
            Self::OutOfMemory => f.write_str("out of memory"),
        }
    }
}

impl core::error::Error for BufferError {}

/// Top-level unified error enum for Easy UI (`#![no_std]`, `Copy`, zero heap allocation).
///
/// The type parameter `R` carries the underlying rendering backend error (defaulting to
/// [`Infallible`] for infallible software framebuffers or pure asset/buffer operations).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiError<R = Infallible> {
    /// Rendering backend or display bus error (`Renderer::Error`).
    Render(R),
    /// Font or image parsing/decoding error.
    Asset(AssetError),
    /// Buffer capacity or memory limit error.
    Buffer(BufferError),
}

impl<R> From<AssetError> for UiError<R> {
    #[inline]
    fn from(err: AssetError) -> Self {
        Self::Asset(err)
    }
}

impl<R> From<BufferError> for UiError<R> {
    #[inline]
    fn from(err: BufferError) -> Self {
        Self::Buffer(err)
    }
}

impl<R: fmt::Display> fmt::Display for UiError<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Render(e) => write!(f, "render error: {e}"),
            Self::Asset(e) => write!(f, "asset error: {e}"),
            Self::Buffer(e) => write!(f, "buffer error: {e}"),
        }
    }
}

impl<R: core::error::Error + 'static> core::error::Error for UiError<R> {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Render(e) => Some(e),
            Self::Asset(e) => Some(e),
            Self::Buffer(e) => Some(e),
        }
    }
}
