//! Core geometry types (pure integer, saturating arithmetic, zero panics).

/// Strongly-typed pixel value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Px(pub u16);

/// Strongly-typed percentage value (`0..=100`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Percent(pub u8);

/// Numeric unit extension trait supporting `16.px()`, `16.to_px()`, `50.pct()`, and `50.to_pct()`.
pub trait LengthExt: Copy {
    /// Converts to strongly-typed pixel unit [`Px`] (saturates at `u16::MAX`, clamps negatives to zero).
    #[must_use]
    fn px(self) -> Px;

    /// Alias for [`LengthExt::px`], supporting `16.to_px()`.
    #[must_use]
    #[inline]
    fn to_px(self) -> Px {
        self.px()
    }

    /// Converts to strongly-typed percentage unit [`Percent`] (clamped to `0..=100`).
    #[must_use]
    fn pct(self) -> Percent;

    /// Alias for [`LengthExt::pct`], supporting `50.to_pct()`.
    #[must_use]
    #[inline]
    fn to_pct(self) -> Percent {
        self.pct()
    }
}

impl LengthExt for u8 {
    #[inline]
    fn px(self) -> Px {
        Px(u16::from(self))
    }

    #[inline]
    fn pct(self) -> Percent {
        Percent(self.min(100))
    }
}

impl LengthExt for u16 {
    #[inline]
    fn px(self) -> Px {
        Px(self)
    }

    #[inline]
    fn pct(self) -> Percent {
        Percent(self.min(100) as u8)
    }
}

impl LengthExt for u32 {
    #[inline]
    fn px(self) -> Px {
        Px(self.min(u32::from(u16::MAX)) as u16)
    }

    #[inline]
    fn pct(self) -> Percent {
        Percent(self.min(100) as u8)
    }
}

impl LengthExt for i32 {
    #[inline]
    fn px(self) -> Px {
        Px(self.clamp(0, i32::from(u16::MAX)) as u16)
    }

    #[inline]
    fn pct(self) -> Percent {
        Percent(self.clamp(0, 100) as u8)
    }
}

impl LengthExt for usize {
    #[inline]
    fn px(self) -> Px {
        Px(self.min(usize::from(u16::MAX)) as u16)
    }

    #[inline]
    fn pct(self) -> Percent {
        Percent(self.min(100) as u8)
    }
}

/// Strongly-typed length unit to prevent mixing pixels and percentages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Length {
    /// Automatically computes size from content.
    #[default]
    Auto,
    /// Fixed pixel value.
    Px(u16),
    /// Percentage of the parent container's corresponding dimension (clamped to 100).
    Percent(u8),
    /// Fills the remaining space in the parent container.
    Fill,
}

impl From<Px> for Length {
    fn from(value: Px) -> Self {
        Self::Px(value.0)
    }
}

impl From<Percent> for Length {
    fn from(value: Percent) -> Self {
        Self::Percent(value.0.min(100))
    }
}

impl Length {
    /// Resolves the length to concrete pixels; returns `None` for `Auto`.
    #[must_use]
    pub const fn resolve(self, available: u32) -> Option<u32> {
        match self {
            Self::Auto => None,
            Self::Px(px) => Some(px as u32),
            Self::Percent(pct) => {
                let clamped = (if pct > 100 { 100 } else { pct }) as u32;
                // Exact pure-32-bit identity: avoids 64-bit software division on Cortex-M / RISC-V
                let res = (available / 100) * clamped + ((available % 100) * clamped) / 100;
                Some(res)
            }
            Self::Fill => Some(available),
        }
    }
}

/// 2D integer coordinate point (allows negative values for scroll offsets and clipping calculations).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Point {
    /// Horizontal coordinate.
    pub x: i32,
    /// Vertical coordinate.
    pub y: i32,
}

impl Point {
    /// Origin `(0, 0)`.
    pub const ZERO: Self = Self { x: 0, y: 0 };

    /// Constructs a point.
    #[must_use]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Saturating offset.
    #[must_use]
    pub const fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x.saturating_add(dx),
            y: self.y.saturating_add(dy),
        }
    }
}

/// 2D dimensions (width and height).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Size {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl Size {
    /// Zero size `(0, 0)`.
    pub const ZERO: Self = Self {
        width: 0,
        height: 0,
    };

    /// Constructs a size.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Saturating subtraction.
    #[must_use]
    pub const fn saturating_sub(self, other: Self) -> Self {
        Self {
            width: self.width.saturating_sub(other.width),
            height: self.height.saturating_sub(other.height),
        }
    }

    /// Returns whether the area is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Rectangular region.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    /// Top-left corner coordinate.
    pub origin: Point,
    /// Width and height of the rectangle.
    pub size: Size,
}

impl Rect {
    /// Zero rectangle.
    pub const ZERO: Self = Self {
        origin: Point::ZERO,
        size: Size::ZERO,
    };

    /// Constructs a rectangle from `x, y, width, height`.
    #[must_use]
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            origin: Point::new(x, y),
            size: Size::new(width, height),
        }
    }

    /// Constructs a rectangle from an origin and size.
    #[must_use]
    pub const fn from_origin_size(origin: Point, size: Size) -> Self {
        Self { origin, size }
    }

    /// Left edge X coordinate.
    #[must_use]
    pub const fn left(self) -> i32 {
        self.origin.x
    }

    /// Top edge Y coordinate.
    #[must_use]
    pub const fn top(self) -> i32 {
        self.origin.y
    }

    /// Right edge X coordinate (exclusive).
    #[must_use]
    pub const fn right(self) -> i32 {
        self.origin.x.saturating_add(self.size.width as i32)
    }

    /// Bottom edge Y coordinate (exclusive).
    #[must_use]
    pub const fn bottom(self) -> i32 {
        self.origin.y.saturating_add(self.size.height as i32)
    }

    /// Returns whether the rectangle is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.size.is_empty()
    }

    /// Returns whether a point lies inside the rectangle.
    #[must_use]
    pub const fn contains(self, point: Point) -> bool {
        !self.is_empty()
            && point.x >= self.left()
            && point.x < self.right()
            && point.y >= self.top()
            && point.y < self.bottom()
    }

    /// Computes the intersection of two rectangles (used by the clip stack).
    #[must_use]
    pub const fn intersect(self, other: Self) -> Self {
        let left = if self.left() > other.left() {
            self.left()
        } else {
            other.left()
        };
        let top = if self.top() > other.top() {
            self.top()
        } else {
            other.top()
        };
        let right = if self.right() < other.right() {
            self.right()
        } else {
            other.right()
        };
        let bottom = if self.bottom() < other.bottom() {
            self.bottom()
        } else {
            other.bottom()
        };

        if right <= left || bottom <= top {
            Self::ZERO
        } else {
            Self::new(
                left,
                top,
                right.saturating_sub(left) as u32,
                bottom.saturating_sub(top) as u32,
            )
        }
    }

    /// Computes the minimal bounding box of two rectangles (used for dirty-rectangle merging).
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let left = if self.left() < other.left() {
            self.left()
        } else {
            other.left()
        };
        let top = if self.top() < other.top() {
            self.top()
        } else {
            other.top()
        };
        let right = if self.right() > other.right() {
            self.right()
        } else {
            other.right()
        };
        let bottom = if self.bottom() > other.bottom() {
            self.bottom()
        } else {
            other.bottom()
        };
        Self::new(
            left,
            top,
            right.saturating_sub(left) as u32,
            bottom.saturating_sub(top) as u32,
        )
    }

    /// Returns the inner content region after subtracting edge insets.
    #[must_use]
    pub const fn inset(self, edges: Edges) -> Self {
        let h_pad = (edges.left as u32).saturating_add(edges.right as u32);
        let v_pad = (edges.top as u32).saturating_add(edges.bottom as u32);
        Self::new(
            self.origin.x.saturating_add(edges.left as i32),
            self.origin.y.saturating_add(edges.top as i32),
            self.size.width.saturating_sub(h_pad),
            self.size.height.saturating_sub(v_pad),
        )
    }

    /// Translates the rectangle by `(dx, dy)`.
    #[must_use]
    pub const fn translate(self, dx: i32, dy: i32) -> Self {
        Self {
            origin: self.origin.offset(dx, dy),
            size: self.size,
        }
    }
}

/// Compact 8-byte rectangle (`i16`/`u16`) used internally by `DirtyRegion`, `ClipStack`,
/// `FocusManager`, and widget dirty-rect tracking to halve RAM/stack usage vs 16-byte `Rect`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct CompactRect {
    pub x: i16,
    pub y: i16,
    pub w: u16,
    pub h: u16,
}

impl CompactRect {
    pub const ZERO: Self = Self {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };

    #[inline]
    pub const fn from_rect(r: Rect) -> Self {
        let x = if r.origin.x > i16::MAX as i32 {
            i16::MAX
        } else if r.origin.x < i16::MIN as i32 {
            i16::MIN
        } else {
            r.origin.x as i16
        };
        let y = if r.origin.y > i16::MAX as i32 {
            i16::MAX
        } else if r.origin.y < i16::MIN as i32 {
            i16::MIN
        } else {
            r.origin.y as i16
        };
        let w = if r.size.width > u16::MAX as u32 {
            u16::MAX
        } else {
            r.size.width as u16
        };
        let h = if r.size.height > u16::MAX as u32 {
            u16::MAX
        } else {
            r.size.height as u16
        };
        Self { x, y, w, h }
    }

    #[inline]
    pub const fn to_rect(self) -> Rect {
        Rect::new(self.x as i32, self.y as i32, self.w as u32, self.h as u32)
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.w == 0 || self.h == 0
    }
}

/// Four-sided edge insets (padding / margin).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Edges {
    /// Top edge.
    pub top: u16,
    /// Right edge.
    pub right: u16,
    /// Bottom edge.
    pub bottom: u16,
    /// Left edge.
    pub left: u16,
}

impl Edges {
    /// Zero insets on all sides.
    pub const ZERO: Self = Self {
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
    };

    /// Uniform insets on all four sides.
    #[must_use]
    pub const fn all(value: u16) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    /// Symmetric horizontal and vertical insets.
    #[must_use]
    pub const fn xy(horizontal: u16, vertical: u16) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    /// Specifies top, right, bottom, and left insets individually.
    #[must_use]
    pub const fn new(top: u16, right: u16, bottom: u16, left: u16) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    /// Total horizontal inset.
    #[must_use]
    pub const fn horizontal(self) -> u32 {
        (self.left as u32).saturating_add(self.right as u32)
    }

    /// Total vertical inset.
    #[must_use]
    pub const fn vertical(self) -> u32 {
        (self.top as u32).saturating_add(self.bottom as u32)
    }
}
