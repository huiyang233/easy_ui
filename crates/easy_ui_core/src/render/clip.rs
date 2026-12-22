//! Fixed-depth clip stack (zero heap allocation, zero out-of-bounds panics).

use crate::geometry::Rect;

/// Fixed-depth rendering clip stack.
#[derive(Clone, Debug)]
pub struct ClipStack<const N: usize = 16> {
    stack: [Rect; N],
    len: usize,
}

impl<const N: usize> ClipStack<N> {
    /// Creates a clip stack initialized with the given viewport.
    #[must_use]
    pub const fn new(viewport: Rect) -> Self {
        let mut stack = [Rect::ZERO; N];
        if N > 0 {
            stack[0] = viewport;
        }
        Self {
            stack,
            len: if N > 0 { 1 } else { 0 },
        }
    }

    /// Returns the currently active clip rectangle.
    #[must_use]
    pub fn current(&self) -> Rect {
        let Some(idx) = self.len.checked_sub(1) else {
            return Rect::ZERO;
        };
        self.stack.get(idx).copied().unwrap_or(Rect::ZERO)
    }

    /// Pushes a new clip region (intersected with the stack top); returns `false` without panicking if the stack is full.
    pub fn push(&mut self, rect: Rect) -> bool {
        let clipped = self.current().intersect(rect);
        if let Some(slot) = self.stack.get_mut(self.len) {
            *slot = clipped;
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
