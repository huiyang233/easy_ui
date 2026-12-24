//! Zero-heap-allocation dirty rectangle set `DirtyRegion<N>` (compact 8-byte internal entries, overlap merging, viewport clipping, and partial-region refresh).

use crate::geometry::{CompactRect, Point, Rect, Size};

/// Zero-copy iterator over resolved dirty [`Rect`]s inside a [`DirtyRegion`].
#[derive(Clone, Debug)]
pub struct DirtyRectsIter<'a> {
    slice: &'a [CompactRect],
    idx: usize,
}

impl<'a> DirtyRectsIter<'a> {
    /// Returns the number of remaining rectangles.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.slice.len().saturating_sub(self.idx)
    }

    /// Returns `true` if there are no remaining rectangles.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the first rectangle without advancing the iterator.
    #[must_use]
    pub fn first(&self) -> Option<Rect> {
        self.slice.get(self.idx).map(|r| r.to_rect())
    }

    /// Returns the rectangle at relative index `i`.
    #[must_use]
    pub fn get(&self, i: usize) -> Option<Rect> {
        self.slice
            .get(self.idx.saturating_add(i))
            .map(|r| r.to_rect())
    }
}

impl Iterator for DirtyRectsIter<'_> {
    type Item = Rect;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let r = self.slice.get(self.idx)?.to_rect();
        self.idx = self.idx.saturating_add(1);
        Some(r)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.len();
        (rem, Some(rem))
    }
}

impl ExactSizeIterator for DirtyRectsIter<'_> {}

/// Zero-heap-allocation dirty rectangle manager (fixed-capacity array tracking up to 8 independent
/// dirty regions by default using compact 8-byte internal storage, merging into a minimal bounding box on overflow).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRegion<const MAX: usize = 8> {
    rects: [CompactRect; MAX],
    len: u8,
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
            rects: [CompactRect::ZERO; MAX],
            len: 0,
            full: false,
        }
    }

    /// Creates a dirty set marked for full-screen redraw (for the initial frame).
    #[must_use]
    pub const fn full() -> Self {
        Self {
            rects: [CompactRect::ZERO; MAX],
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

    /// Returns the number of stored discrete dirty rectangles (excluding unresolved `full`).
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Returns `true` if no discrete dirty rectangles are stored.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the stored dirty rectangle at `index`, if present.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<Rect> {
        if index >= self.len as usize {
            return None;
        }
        self.rects.get(index).map(|r| r.to_rect())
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
        let len = self.len as usize;
        for i in 0..len {
            if let Some(existing) = self.rects.get_mut(i) {
                let ex_rect = existing.to_rect();
                if !ex_rect.intersect(padded).is_empty() {
                    *existing = CompactRect::from_rect(ex_rect.union(rect));
                    return;
                }
            }
        }

        if len < MAX && len < usize::from(u8::MAX) {
            if let Some(slot) = self.rects.get_mut(len) {
                *slot = CompactRect::from_rect(rect);
                self.len = self.len.saturating_add(1);
            }
        } else {
            // Safely merge into a single minimal bounding box when fixed slots overflow (zero dropped frames, zero heap allocation)
            let mut merged = rect;
            for i in 0..len {
                if let Some(&r) = self.rects.get(i) {
                    merged = merged.union(r.to_rect());
                }
            }
            if let Some(first) = self.rects.first_mut() {
                *first = CompactRect::from_rect(merged);
                self.len = 1;
            }
        }
    }

    /// Clears all dirty flags.
    pub fn clear(&mut self) {
        self.full = false;
        self.len = 0;
    }

    /// Normalizes the dirty rectangle list against the viewport size (expands `full` to the viewport rect and clips out-of-bounds parts), returning a lightweight iterator view.
    pub fn resolve(&mut self, viewport: Size) -> DirtyRectsIter<'_> {
        let vp_rect = Rect::from_origin_size(Point::ZERO, viewport);
        if vp_rect.is_empty() {
            self.clear();
            return DirtyRectsIter { slice: &[], idx: 0 };
        }
        if self.full {
            self.full = false;
            if let Some(first) = self.rects.first_mut() {
                *first = CompactRect::from_rect(vp_rect);
                self.len = 1;
            }
            return self.iter();
        }

        let len = self.len as usize;
        let mut write = 0usize;
        for read in 0..len {
            if let Some(&r) = self.rects.get(read) {
                let clipped = r.to_rect().intersect(vp_rect);
                if !clipped.is_empty() {
                    if let Some(dst) = self.rects.get_mut(write) {
                        *dst = CompactRect::from_rect(clipped);
                    }
                    write = write.saturating_add(1);
                }
            }
        }
        self.len = write.min(usize::from(u8::MAX)) as u8;
        self.iter()
    }

    /// Iterates over the currently stored dirty rectangles (call [`resolve`](Self::resolve) first if `full` may be set).
    #[must_use]
    pub fn iter(&self) -> DirtyRectsIter<'_> {
        DirtyRectsIter {
            slice: self.rects.get(..self.len as usize).unwrap_or(&[]),
            idx: 0,
        }
    }

    /// Computes the minimal bounding box uniting all dirty rectangles (ideal for single-window SPI `flush_rect` refreshes).
    #[must_use]
    pub fn bounding_box(&self, viewport: Size) -> Rect {
        let vp_rect = Rect::from_origin_size(Point::ZERO, viewport);
        if self.full {
            return vp_rect;
        }
        let mut acc = Rect::ZERO;
        for i in 0..(self.len as usize) {
            if let Some(&r) = self.rects.get(i) {
                let c = r.to_rect().intersect(vp_rect);
                if !c.is_empty() {
                    acc = acc.union(c);
                }
            }
        }
        acc
    }
}
