//! `Toast` notification system (supports deduplication, replace/queue/stack concurrency policies, zero heap allocation, and non-blocking interaction).

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer};
use crate::style::{FontId, Style, StyleRef, Styled};
use crate::theme::ColorToken;
use crate::widget::text_input::TextBuf;
use crate::widget::traits::{Widget, min_opt_ms};

/// Semantic severity level for a toast notification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ToastLevel {
    /// Informational notice (theme primary color).
    #[default]
    Info,
    /// Success notice (theme success color).
    Success,
    /// Warning notice (amber).
    Warning,
    /// Error notice (theme danger color).
    Error,
}

/// Scheduling policy when multiple toasts are triggered concurrently.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ToastPolicy {
    /// Immediately replace the current toast with the new one (ideal for 1.3"–2.4" small embedded screens; default policy).
    #[default]
    Replace,
    /// Display one by one in a queue: show the next toast only after the current one expires, never cluttering the screen.
    Queue,
    /// Stack up to `n` toasts vertically at once (evicting the oldest when exceeded).
    Stack(u8),
}

/// Single toast notification item (zero heap allocation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToastItem {
    /// Notification text (up to 64 bytes of UTF-8).
    pub text: TextBuf<64>,
    /// Semantic level.
    pub level: ToastLevel,
    /// Remaining display duration in milliseconds.
    pub remaining_ms: u32,
    /// Total display duration in milliseconds.
    pub total_ms: u32,
}

/// Zero-allocation toast state manager (embed directly in your `AppState`).
#[derive(Clone, Copy, Debug)]
pub struct ToastManager<const MAX: usize = 4> {
    items: [Option<ToastItem>; MAX],
    len: usize,
    policy: ToastPolicy,
}

impl<const MAX: usize> Default for ToastManager<MAX> {
    fn default() -> Self {
        Self::new(ToastPolicy::Replace)
    }
}

impl<const MAX: usize> ToastManager<MAX> {
    /// Create a toast manager with the specified concurrency policy.
    #[must_use]
    pub const fn new(policy: ToastPolicy) -> Self {
        Self {
            items: [None; MAX],
            len: 0,
            policy,
        }
    }

    /// Update the concurrency scheduling policy.
    pub fn set_policy(&mut self, policy: ToastPolicy) {
        self.policy = policy;
    }

    /// Get the current scheduling policy.
    #[must_use]
    pub const fn policy(&self) -> ToastPolicy {
        self.policy
    }

    /// Total number of toasts currently in the queue.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether there are no active or queued toasts.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Push a toast notification (automatically deduplicates matching text and level by refreshing its timer to prevent spam).
    pub fn push(&mut self, text: &str, level: ToastLevel, duration_ms: u32) {
        if MAX == 0 {
            return;
        }
        let duration_ms = duration_ms.max(1);
        let buf = TextBuf::<64>::from_str_truncated(text);

        // 1. Deduplicate: if an item with the same text and level exists, just refresh its countdown
        for slot in self.items.iter_mut().take(self.len) {
            if let Some(existing) = slot
                && existing.level == level
                && existing.text.as_str() == buf.as_str()
            {
                existing.remaining_ms = duration_ms;
                existing.total_ms = duration_ms;
                return;
            }
        }

        let item = ToastItem {
            text: buf,
            level,
            remaining_ms: duration_ms,
            total_ms: duration_ms,
        };

        // 2. Enqueue according to policy
        match self.policy {
            ToastPolicy::Replace => {
                self.items = [None; MAX];
                if let Some(first) = self.items.first_mut() {
                    *first = Some(item);
                    self.len = 1;
                }
            }
            ToastPolicy::Queue | ToastPolicy::Stack(_) => {
                if self.len < MAX {
                    if let Some(slot) = self.items.get_mut(self.len) {
                        *slot = Some(item);
                        self.len = self.len.saturating_add(1);
                    }
                } else {
                    // When the queue is full, evict the oldest item (slot 0) and shift the rest left
                    for i in 0..MAX.saturating_sub(1) {
                        let next = self.items.get(i + 1).copied().flatten();
                        if let Some(dst) = self.items.get_mut(i) {
                            *dst = next;
                        }
                    }
                    if let Some(last) = self.items.get_mut(MAX.saturating_sub(1)) {
                        *last = Some(item);
                    }
                }
            }
        }
    }

    /// Shortcut to push an Info toast (default 2 seconds).
    pub fn info(&mut self, text: &str) {
        self.push(text, ToastLevel::Info, 2000);
    }

    /// Shortcut to push a Success toast (default 2 seconds).
    pub fn success(&mut self, text: &str) {
        self.push(text, ToastLevel::Success, 2000);
    }

    /// Shortcut to push a Warning toast (default 2.5 seconds).
    pub fn warning(&mut self, text: &str) {
        self.push(text, ToastLevel::Warning, 2500);
    }

    /// Shortcut to push an Error toast (default 3 seconds).
    pub fn error(&mut self, text: &str) {
        self.push(text, ToastLevel::Error, 3000);
    }

    /// Clear all toast notifications.
    pub fn clear(&mut self) {
        self.items = [None; MAX];
        self.len = 0;
    }

    /// Number of toasts that should be rendered simultaneously on screen.
    #[must_use]
    pub fn visible_count(&self) -> usize {
        match self.policy {
            ToastPolicy::Replace | ToastPolicy::Queue => self.len.min(1),
            ToastPolicy::Stack(limit) => self.len.min(usize::from(limit.max(1))),
        }
    }

    /// Get the toast item at the given index.
    #[must_use]
    pub fn get(&self, idx: usize) -> Option<&ToastItem> {
        self.items.get(idx).and_then(|s| s.as_ref())
    }

    /// Advance countdowns for all visible toasts (returns `true` if a redraw is needed).
    pub fn tick(&mut self, dt_ms: u32) -> bool {
        if self.len == 0 || dt_ms == 0 {
            return false;
        }
        let vis = self.visible_count();
        let mut expired_any = false;
        let mut animating = false;

        for slot in self.items.iter_mut().take(vis) {
            if let Some(item) = slot {
                let elapsed = item.total_ms.saturating_sub(item.remaining_ms);
                if elapsed < 180 || item.remaining_ms <= 220 {
                    animating = true;
                }
                item.remaining_ms = item.remaining_ms.saturating_sub(dt_ms);
                if item.remaining_ms == 0 {
                    *slot = None;
                    expired_any = true;
                }
            }
        }

        if expired_any {
            let mut write = 0usize;
            for read in 0..self.len {
                let val = self.items.get(read).copied().flatten();
                if let Some(v) = val {
                    if let Some(dst) = self.items.get_mut(write) {
                        *dst = Some(v);
                    }
                    write = write.saturating_add(1);
                }
            }
            for clear_idx in write..MAX {
                if let Some(dst) = self.items.get_mut(clear_idx) {
                    *dst = None;
                }
            }
            self.len = write;
            return true;
        }

        animating
    }

    /// Returns milliseconds until the next toast animation frame or expiration (`None` when empty).
    #[must_use]
    pub fn next_tick_in_ms(&self) -> Option<u32> {
        if self.len == 0 {
            return None;
        }
        let vis = self.visible_count();
        let mut next: Option<u32> = None;
        for item in self.items.iter().take(vis).flatten() {
            let elapsed = item.total_ms.saturating_sub(item.remaining_ms);
            let step = if elapsed < 180 || item.remaining_ms <= 220 {
                16u32.min(item.remaining_ms.max(1))
            } else {
                item.remaining_ms.saturating_sub(220).max(1)
            };
            next = min_opt_ms(next, Some(step));
        }
        next
    }
}

/// Toast overlay wrapper: wraps the root page, renders toasts on top, and **never blocks underlying input events**
/// (supports `.static_style(&'static Style)`).
pub struct ToastOverlay<State, Content, const MAX: usize = 4, S: StyleRef = Style> {
    content: Content,
    manager_fn: fn(&State) -> &ToastManager<MAX>,
    style: S,
}

impl<State, Content, const MAX: usize> ToastOverlay<State, Content, MAX, Style> {
    /// Wrap the root page widget with a toast overlay.
    #[must_use]
    pub const fn new(content: Content, manager_fn: fn(&State) -> &ToastManager<MAX>) -> Self {
        Self {
            content,
            manager_fn,
            style: Style::new(),
        }
    }
}

impl<State, Content, const MAX: usize, S: StyleRef> ToastOverlay<State, Content, MAX, S> {
    /// Replaces this overlay wrapper's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> ToastOverlay<State, Content, MAX, &'static Style> {
        ToastOverlay {
            content: self.content,
            manager_fn: self.manager_fn,
            style,
        }
    }
}

impl<State, Content, const MAX: usize> Styled for ToastOverlay<State, Content, MAX, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, Content, const MAX: usize, S: StyleRef> Widget<State, Msg>
    for ToastOverlay<State, Content, MAX, S>
where
    Content: Widget<State, Msg>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        self.content.measure(state, available, ctx)
    }

    fn focus_count(&self, state: &State) -> usize {
        self.content.focus_count(state)
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.content.render(state, rect, ctx)
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        self.content.handle_event(state, rect, event, ctx)
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.content.tick(dt_ms)
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        self.content.tick_dirty(dt_ms, dirty)
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        self.content.next_tick_in_ms()
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        // Render inner widget overlays first (e.g., dropdowns, virtual keyboard)
        self.content.render_overlay(state, rect, ctx)?;

        // Then render toast pills centered at the top of the screen
        let mgr = (self.manager_fn)(state);
        let vis = mgr.visible_count();
        if vis == 0 {
            return Ok(());
        }

        let vp = ctx.renderer.viewport();
        let mut y = 10i32;

        for idx in 0..vis {
            let Some(item) = mgr.get(idx) else {
                continue;
            };
            let text = item.text.as_str();
            let ts = ctx.measure_text(text, FontId::SMALL);
            let pad_x = 12u32;
            let pad_y = 6u32;
            let dot_space = 12u32;
            let max_w = vp.width.saturating_sub(24);
            let w = ts
                .width
                .saturating_add(pad_x.saturating_mul(2))
                .saturating_add(dot_space)
                .min(max_w);
            let h = ts.height.saturating_add(pad_y.saturating_mul(2)).max(26);
            let x = (vp.width.saturating_sub(w) / 2) as i32;

            // Smooth slide-in / slide-out vertical offset
            let elapsed = item.total_ms.saturating_sub(item.remaining_ms);
            let slide_y = if elapsed < 150 {
                -((((150u32.saturating_sub(elapsed)) * 12) / 150) as i32)
            } else if item.remaining_ms < 180 {
                -((((180u32.saturating_sub(item.remaining_ms)) * 12) / 180) as i32)
            } else {
                0
            };

            let pill = Rect::new(x, y.saturating_add(slide_y), w, h);
            let accent = match item.level {
                ToastLevel::Info => ctx.theme.color(ColorToken::Primary),
                ToastLevel::Success => Color::rgb(34, 197, 94),
                ToastLevel::Warning => Color::rgb(245, 158, 11),
                ToastLevel::Error => Color::rgb(239, 68, 68),
            };

            // Dark high-contrast pill background
            let bg = Color::rgba(24, 30, 41, 236);
            ctx.renderer
                .draw_rounded_rect(pill, (h / 2) as u16, Some(bg), Some((1, accent)))?;

            // Left status dot
            let dot_cx = pill.left().saturating_add(pad_x as i32 + 2);
            let dot_cy = pill.top().saturating_add((h / 2) as i32);
            ctx.renderer
                .draw_circle(Point::new(dot_cx, dot_cy), 4, Some(accent), None)?;

            // Notification text
            let text_x = dot_cx.saturating_add(10);
            let text_y = pill
                .top()
                .saturating_add((h.saturating_sub(ts.height) / 2) as i32);
            ctx.draw_text(Point::new(text_x, text_y), text, FontId::SMALL, Color::WHITE)?;

            y = y.saturating_add(h as i32).saturating_add(6);
        }

        Ok(())
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        // Toasts never intercept input events; pass directly through to the inner widget
        self.content.handle_overlay_event(state, rect, event, ctx)
    }
}
