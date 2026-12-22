//! Zero-heap-allocation dirty rectangle set `DirtyRegion<N>` (supports overlap merging, viewport clipping, and partial-region refresh).

use crate::geometry::{Point, Rect, Size};

/// Zero-heap-allocation dirty rectangle manager (fixed-capacity array tracking up to 8 independent dirty regions by default, merging into a minimal bounding box on overflow).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRegion<const MAX: usize = 8> {
    rects: [Rect; MAX],
    len: usize,
    full: bool,
}

impl<const MAX: usize> Default for DirtyRegion<MAX> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const MAX: usize> DirtyRegion<MAX> {
    /// Creates an empty dirty rectangle set.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            rects: [Rect::ZERO; MAX],
            len: 0,
            full: false,
        }
    }

    /// Creates a dirty set marked for full-screen redraw (for the initial frame).
    #[must_use]
    pub const fn full() -> Self {
        Self {
            rects: [Rect::ZERO; MAX],
            len: 0,
            full: true,
        }
    }

    /// Returns whether any region needs redrawing.
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.full || self.len > 0
    }

    /// Returns whether a full-screen redraw is marked.
    #[must_use]
    pub const fn is_full(&self) -> bool {
        self.full
    }

    /// Marks the entire screen as dirty.
    pub fn mark_full(&mut self) {
        self.full = true;
        self.len = 0;
    }

    /// Marks a local rectangle as dirty (automatically merges with intersecting or adjacent dirty regions to prevent fragmentation).
    pub fn mark_rect(&mut self, rect: Rect) {
        if self.full || rect.is_empty() || MAX == 0 {
            return;
        }

        // Check if intersecting or adjacent to an existing dirty region (expand by 1px for adjacency check)
        let padded = Rect::new(
            rect.left().saturating_sub(1),
            rect.top().saturating_sub(1),
            rect.size.width.saturating_add(2),
            rect.size.height.saturating_add(2),
        );
        for i in 0..self.len {
            if let Some(existing) = self.rects.get_mut(i)
                && !existing.intersect(padded).is_empty()
            {
                *existing = existing.union(rect);
                return;
            }
        }

        if self.len < MAX {
            if let Some(slot) = self.rects.get_mut(self.len) {
                *slot = rect;
                self.len = self.len.saturating_add(1);
            }
        } else {
            // Safely merge into a single minimal bounding box when fixed slots overflow (zero dropped frames, zero heap allocation)
            let mut merged = rect;
            for i in 0..self.len {
                if let Some(&r) = self.rects.get(i) {
                    merged = merged.union(r);
                }
            }
            if let Some(first) = self.rects.first_mut() {
                *first = merged;
                self.len = 1;
            }
        }
    }

    /// Clears all dirty flags.
    pub fn clear(&mut self) {
        self.full = false;
        self.len = 0;
    }

    /// Normalizes the dirty rectangle list against the viewport size (expands `full` to the viewport rect and clips out-of-bounds parts), returning a slice.
    pub fn resolve(&mut self, viewport: Size) -> &[Rect] {
        let vp_rect = Rect::from_origin_size(Point::ZERO, viewport);
        if vp_rect.is_empty() {
            self.clear();
            return &[];
        }
        if self.full {
            self.full = false;
            if let Some(first) = self.rects.first_mut() {
                *first = vp_rect;
                self.len = 1;
            }
            return self.rects.get(..self.len).unwrap_or(&[]);
        }

        let mut write = 0usize;
        for read in 0..self.len {
            if let Some(&r) = self.rects.get(read) {
                let clipped = r.intersect(vp_rect);
                if !clipped.is_empty() {
                    if let Some(dst) = self.rects.get_mut(write) {
                        *dst = clipped;
                    }
                    write = write.saturating_add(1);
                }
            }
        }
        self.len = write;
        self.rects.get(..self.len).unwrap_or(&[])
    }

    /// Returns the resolved dirty rectangle slice (empty if `full` is set without calling `resolve`; prefer `resolve` or `bounding_box`).
    #[must_use]
    pub fn as_slice(&self) -> &[Rect] {
        self.rects.get(..self.len).unwrap_or(&[])
    }

    /// Computes the minimal bounding box uniting all dirty rectangles (ideal for single-window SPI `flush_rect` refreshes).
    #[must_use]
    pub fn bounding_box(&self, viewport: Size) -> Rect {
        let vp_rect = Rect::from_origin_size(Point::ZERO, viewport);
        if self.full {
            return vp_rect;
        }
        let mut acc = Rect::ZERO;
        for i in 0..self.len {
            if let Some(&r) = self.rects.get(i) {
                let c = r.intersect(vp_rect);
                if !c.is_empty() {
                    acc = acc.union(c);
                }
            }
        }
        acc
    }
}
