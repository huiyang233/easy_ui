//! Zero-float 16.16 fixed-point 6-coefficient affine touch screen calibration (`TouchCalibration`).

use crate::geometry::{Point, Size};
use crate::render::Rotation;

const FP_SHIFT: u32 = 16;
const FP_ONE: i32 = 1 << FP_SHIFT;
const FP_HALF: i64 = 1 << (FP_SHIFT - 1);

/// 6-coefficient 16.16 fixed-point affine touch calibration matrix (24 bytes, zero floating point).
///
/// Maps raw ADC/controller coordinates `(raw.x, raw.y)` to pixel coordinates:
/// - `x = (ax * raw.x + bx * raw.y + cx + 0.5) >> 16`
/// - `y = (ay * raw.x + by * raw.y + cy + 0.5) >> 16`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchCalibration {
    /// X scale contribution from raw X (16.16 fixed point).
    pub ax: i32,
    /// X skew/swap contribution from raw Y (16.16 fixed point).
    pub bx: i32,
    /// X offset (16.16 fixed point).
    pub cx: i32,
    /// Y skew/swap contribution from raw X (16.16 fixed point).
    pub ay: i32,
    /// Y scale contribution from raw Y (16.16 fixed point).
    pub by: i32,
    /// Y offset (16.16 fixed point).
    pub cy: i32,
}

impl Default for TouchCalibration {
    fn default() -> Self {
        Self::identity()
    }
}

impl TouchCalibration {
    /// Identity mapping (`raw -> raw`).
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            ax: FP_ONE,
            bx: 0,
            cx: 0,
            ay: 0,
            by: FP_ONE,
            cy: 0,
        }
    }

    /// Constructs a calibration from 2-corner raw ADC bounds (`x_min..x_max`, `y_min..y_max`)
    /// mapped onto `[0..screen_w, 0..screen_h)`. Supports inverted axes (`min > max`) and `swap_xy`.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub const fn from_raw_bounds(
        x_min: i32,
        x_max: i32,
        y_min: i32,
        y_max: i32,
        screen_w: u32,
        screen_h: u32,
        swap_xy: bool,
    ) -> Self {
        let dx = x_max.saturating_sub(x_min);
        let dy = y_max.saturating_sub(y_min);
        let sw = if screen_w > 32_767 {
            32_767i32
        } else {
            screen_w as i32
        };
        let sh = if screen_h > 32_767 {
            32_767i32
        } else {
            screen_h as i32
        };
        if swap_xy {
            // Raw Y drives screen X; Raw X drives screen Y
            let bx = if dy == 0 { 0 } else { (sw << FP_SHIFT) / dy };
            let ay = if dx == 0 { 0 } else { (sh << FP_SHIFT) / dx };
            let cx = (-bx).saturating_mul(y_min);
            let cy = (-ay).saturating_mul(x_min);
            Self {
                ax: 0,
                bx,
                cx,
                ay,
                by: 0,
                cy,
            }
        } else {
            let ax = if dx == 0 { 0 } else { (sw << FP_SHIFT) / dx };
            let by = if dy == 0 { 0 } else { (sh << FP_SHIFT) / dy };
            let cx = (-ax).saturating_mul(x_min);
            let cy = (-by).saturating_mul(y_min);
            Self {
                ax,
                bx: 0,
                cx,
                ay: 0,
                by,
                cy,
            }
        }
    }

    /// Computes a full 6-coefficient affine calibration from 3 non-collinear `(raw, screen)` sample pairs.
    ///
    /// Handles axis swap, inversion, scale, offset, and slight panel skew; returns `None` if the 3 raw points are collinear.
    #[must_use]
    pub const fn from_three_points(raw: [Point; 3], screen: [Point; 3]) -> Option<Self> {
        let dx0 = (raw[0].x as i64) - (raw[2].x as i64);
        let dy0 = (raw[0].y as i64) - (raw[2].y as i64);
        let dx1 = (raw[1].x as i64) - (raw[2].x as i64);
        let dy1 = (raw[1].y as i64) - (raw[2].y as i64);
        let det = dx0 * dy1 - dx1 * dy0;
        if det == 0 {
            return None;
        }

        let dsx0 = (screen[0].x as i64) - (screen[2].x as i64);
        let dsx1 = (screen[1].x as i64) - (screen[2].x as i64);
        let dsy0 = (screen[0].y as i64) - (screen[2].y as i64);
        let dsy1 = (screen[1].y as i64) - (screen[2].y as i64);

        let a_num = dsx0 * dy1 - dsx1 * dy0;
        let b_num = dx0 * dsx1 - dx1 * dsx0;
        let d_num = dsy0 * dy1 - dsy1 * dy0;
        let e_num = dx0 * dsy1 - dx1 * dsy0;

        let ax = (a_num << FP_SHIFT) / det;
        let bx = (b_num << FP_SHIFT) / det;
        let cx = ((screen[2].x as i64) << FP_SHIFT) - ax * (raw[2].x as i64) - bx * (raw[2].y as i64);

        let ay = (d_num << FP_SHIFT) / det;
        let by = (e_num << FP_SHIFT) / det;
        let cy = ((screen[2].y as i64) << FP_SHIFT) - ay * (raw[2].x as i64) - by * (raw[2].y as i64);

        Some(Self {
            ax: clamp_i64_to_i32(ax),
            bx: clamp_i64_to_i32(bx),
            cx: clamp_i64_to_i32(cx),
            ay: clamp_i64_to_i32(ay),
            by: clamp_i64_to_i32(by),
            cy: clamp_i64_to_i32(cy),
        })
    }

    /// Applies the affine calibration to a raw touch sample (pure multiply-add + shift, zero division).
    #[must_use]
    #[inline]
    pub const fn apply(&self, raw: Point) -> Point {
        let x64 = (self.ax as i64) * (raw.x as i64)
            + (self.bx as i64) * (raw.y as i64)
            + (self.cx as i64)
            + FP_HALF;
        let y64 = (self.ay as i64) * (raw.x as i64)
            + (self.by as i64) * (raw.y as i64)
            + (self.cy as i64)
            + FP_HALF;
        Point::new((x64 >> FP_SHIFT) as i32, (y64 >> FP_SHIFT) as i32)
    }

    /// Applies calibration and clamps the resulting coordinates inside `[0..viewport.width, 0..viewport.height)`.
    #[must_use]
    #[inline]
    pub const fn apply_clamped(&self, raw: Point, viewport: Size) -> Point {
        let p = self.apply(raw);
        let max_x = viewport.width.saturating_sub(1) as i32;
        let max_y = viewport.height.saturating_sub(1) as i32;
        let cx = if p.x < 0 {
            0
        } else if p.x > max_x {
            max_x
        } else {
            p.x
        };
        let cy = if p.y < 0 {
            0
        } else if p.y > max_y {
            max_y
        } else {
            p.y
        };
        Point::new(cx, cy)
    }

    /// Applies calibration to physical screen coordinates, then transforms into rotated logical UI coordinates.
    #[must_use]
    #[inline]
    pub const fn apply_rotated(
        &self,
        raw: Point,
        physical: Size,
        rotation: Rotation,
    ) -> Point {
        let phys = self.apply_clamped(raw, physical);
        rotation.physical_to_logical(phys, physical)
    }
}

#[inline]
const fn clamp_i64_to_i32(v: i64) -> i32 {
    if v < i32::MIN as i64 {
        i32::MIN
    } else if v > i32::MAX as i64 {
        i32::MAX
    } else {
        v as i32
    }
}
