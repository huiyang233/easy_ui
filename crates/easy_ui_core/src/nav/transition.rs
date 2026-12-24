//! Smooth page transition animations (`PageTransition`) for `Router` and `LazyRouter` (`no_std`, zero heap).

use crate::anim::{Animated, Easing};
use crate::geometry::Rect;

/// Page transition animation style for [`crate::nav::Router`] and [`crate::nav::LazyRouter`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageTransition {
    /// Instant switch with zero animation overhead (default).
    #[default]
    None,
    /// Horizontal slide-in (right-to-left on push, left-to-right on pop).
    SlideHorizontal,
    /// Vertical slide-in (bottom-to-top on push, top-to-bottom on pop).
    SlideVertical,
    /// Smooth opacity fade-in using `ClippedRenderer::push_opacity`.
    Fade,
}

/// Compact internal animation state driving a [`PageTransition`] (`0..=1000` fixed-point `u16` progress).
#[derive(Clone, Copy, Debug)]
pub(crate) struct TransitionState {
    progress: Animated<u16>,
    kind: PageTransition,
    direction: i8,
}

impl TransitionState {
    pub(crate) const fn new(kind: PageTransition) -> Self {
        Self {
            progress: Animated::new(1000, 220, Easing::EaseOutCubic),
            kind,
            direction: 1,
        }
    }

    pub(crate) const fn set_kind(&mut self, kind: PageTransition) {
        self.kind = kind;
    }

    pub(crate) fn trigger(&mut self, forward: bool) {
        if matches!(self.kind, PageTransition::None) {
            return;
        }
        self.direction = if forward { 1 } else { -1 };
        self.progress.snap(0);
        self.progress.animate_to(1000);
    }

    pub(crate) fn tick(&mut self, dt_ms: u32) -> bool {
        if matches!(self.kind, PageTransition::None) {
            return false;
        }
        self.progress.tick(dt_ms)
    }

    pub(crate) const fn next_tick_in_ms(&self) -> Option<u32> {
        if matches!(self.kind, PageTransition::None) {
            return None;
        }
        self.progress.next_tick_in_ms()
    }

    /// Computes the `(draw_rect, optional_opacity)` for the current transition progress.
    pub(crate) fn transform(&self, rect: Rect) -> (Rect, Option<u8>) {
        if matches!(self.kind, PageTransition::None) || !self.progress.is_active() {
            return (rect, None);
        }
        let p = i32::from(self.progress.current().min(1000));
        let rem = 1000 - p;
        let dir = i32::from(self.direction);
        match self.kind {
            PageTransition::None => (rect, None),
            PageTransition::SlideHorizontal => {
                let dx = dir.saturating_mul((rem.saturating_mul(rect.size.width as i32)) / 1000);
                (rect.translate(dx, 0), None)
            }
            PageTransition::SlideVertical => {
                let dy = dir.saturating_mul((rem.saturating_mul(rect.size.height as i32)) / 1000);
                (rect.translate(0, dy), None)
            }
            PageTransition::Fade => {
                let alpha = ((p * 255) / 1000).clamp(0, 255) as u8;
                (rect, Some(alpha))
            }
        }
    }
}
