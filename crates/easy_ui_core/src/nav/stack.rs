//! Zero-allocation fixed-depth navigation history stack (supports push, pop, replace, and reset with zero panics).

/// Fixed-capacity page navigation history stack (`DEPTH` recommended in `4..=16`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavStack<R: Copy + PartialEq, const DEPTH: usize = 8> {
    stack: [R; DEPTH],
    fallback: R,
    len: usize,
}

impl<R: Copy + PartialEq, const DEPTH: usize> NavStack<R, DEPTH> {
    /// Initializes the navigation stack with a root page.
    #[must_use]
    pub const fn new(root: R) -> Self {
        Self {
            stack: [root; DEPTH],
            fallback: root,
            len: if DEPTH > 0 { 1 } else { 0 },
        }
    }

    /// Returns a `(current_route, current_depth)` snapshot suitable for `Router::with_depth`.
    #[must_use]
    pub fn snapshot(&self) -> (R, usize) {
        (self.current(), self.len)
    }

    /// Returns the current page route.
    #[must_use]
    pub fn current(&self) -> R {
        let idx = self.len.saturating_sub(1);
        self.stack.get(idx).copied().unwrap_or(self.fallback)
    }

    /// Returns the current history stack depth.
    #[must_use]
    pub const fn depth(&self) -> usize {
        self.len
    }

    /// Returns `true` if popping to a previous page is possible (`depth > 1`).
    #[must_use]
    pub const fn can_pop(&self) -> bool {
        self.len > 1
    }

    /// Pushes a new page (no-op if already on that route; returns `false` if full, never panics).
    pub fn push(&mut self, route: R) -> bool {
        if self.len > 0 && self.current() == route {
            return false;
        }
        if let Some(slot) = self.stack.get_mut(self.len) {
            *slot = route;
            self.len = self.len.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Pops back to the previous page (always keeps at least the root page).
    pub fn pop(&mut self) -> bool {
        if self.len > 1 {
            self.len = self.len.saturating_sub(1);
            true
        } else {
            false
        }
    }

    /// Replaces the current page without increasing history depth.
    pub fn replace(&mut self, route: R) {
        let idx = self.len.saturating_sub(1);
        if let Some(slot) = self.stack.get_mut(idx) {
            *slot = route;
        }
    }

    /// Clears history and resets to the given root page.
    pub fn reset(&mut self, root: R) {
        if let Some(first) = self.stack.first_mut() {
            *first = root;
            self.len = 1;
        }
    }
}
