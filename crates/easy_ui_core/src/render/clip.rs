//! Fixed-depth clip stack (zero heap allocation, compact 8-byte entries, zero out-of-bounds panics).

use crate::geometry::{CompactRect, Rect};

/// Fixed-depth rendering clip stack (stores compact 8-byte internal rectangles to halve stack usage).
#[derive(Clone, Debug)]
pub struct ClipStack<const N: usize = 16> {
    stack: [CompactRect; N],
    len: u8,
}

impl<const N: usize> ClipStack<N> {
    /// Creates a clip stack initialized with the given viewport.
    #[must_use]
    pub const fn new(viewport: Rect) -> Self {
        let mut stack = [CompactRect::ZERO; N];
        if N > 0 {
            stack[0] = CompactRect::from_rect(viewport);
        }
        Self {
            stack,
            len: if N > 0 { 1 } else { 0 },
        }
    }

    /// Returns the currently active clip rectangle.
    #[must_use]
    pub fn current(&self) -> Rect {
        let Some(idx) = (self.len as usize).checked_sub(1) else {
            return Rect::ZERO;
        };
        self.stack
            .get(idx)
            .map_or(Rect::ZERO, |r| r.to_rect())
    }

    /// Pushes a new clip region (intersected with the stack top); returns `false` without panicking if the stack is full.
    pub fn push(&mut self, rect: Rect) -> bool {
        let clipped = self.current().intersect(rect);
        let idx = self.len as usize;
        if let Some(slot) = self.stack.get_mut(idx) {
            *slot = CompactRect::from_rect(clipped);
            self.len = self.len.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Pops the top clip region (always preserves the root viewport).
    pub fn pop(&mut self) {
        if self.len > 1 {
            self.len = self.len.saturating_sub(1);
        }
    }
}
