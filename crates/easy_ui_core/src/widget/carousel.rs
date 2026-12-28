//! Generic magnetic `Carousel` container widget wrapping arbitrary `Widget` children (via `.child(...)` or tuple `.children((...))`),
//! providing horizontal drag tracking, snap-to-center physics, dynamic center-large/side-small scaling, and `push_opacity` fade.

use crate::anim::{Animated, Easing};
use crate::color::Color;
use crate::geometry::{CompactRect, Px, Rect, Size};
use crate::input::{EventResult, NavEvent, PointerEvent, UiEvent};
use crate::layout::{EditNavAction, EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::ColorToken;
use crate::widget::children::{ChildPair, EmptyChildren};
use crate::widget::traits::{Widget, min_opt_ms};

/// Static heterogeneous child collection trait for `Carousel` (supports random index access for painter's-algorithm depth sorting).
pub trait CarouselItems<State, Msg> {
    /// Returns the number of child cards.
    fn item_count(&self) -> usize;

    /// Returns the number of focusable slots inside the card at `index`.
    fn item_focus_count(&self, index: usize, state: &State) -> usize;

    /// Renders the card at `index`.
    fn render_item<R: Renderer>(
        &mut self,
        index: usize,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;

    /// Dispatches an input event to the card at `index`.
    fn handle_item_event(
        &mut self,
        index: usize,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;

    /// Advances animations inside all child cards.
    fn tick_items(&mut self, dt_ms: u32) -> bool;

    /// Advances animations inside all child cards with fine-grained dirty reporting.
    fn tick_items_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool;

    /// Returns earliest wakeup timer across all child cards.
    fn next_tick_items_ms(&self) -> Option<u32>;

    /// Forwards the second-pass overlay render to all child cards.
    fn render_items_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error>;

    /// Forwards priority overlay event interception to all child cards.
    fn handle_items_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg>;
}

impl<State, Msg> CarouselItems<State, Msg> for EmptyChildren {
    fn item_count(&self) -> usize {
        0
    }

    fn item_focus_count(&self, _index: usize, _state: &State) -> usize {
        0
    }

    fn render_item<R: Renderer>(
        &mut self,
        _index: usize,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    fn handle_item_event(
        &mut self,
        _index: usize,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }

    fn tick_items(&mut self, _dt_ms: u32) -> bool {
        false
    }

    fn tick_items_dirty(&mut self, _dt_ms: u32, _dirty: &mut DirtyRegion<8>) -> bool {
        false
    }

    fn next_tick_items_ms(&self) -> Option<u32> {
        None
    }

    fn render_items_overlay<R: Renderer>(
        &mut self,
        _state: &State,
        _rect: Rect,
        _ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        Ok(())
    }

    fn handle_items_overlay_event(
        &mut self,
        _state: &mut State,
        _rect: Rect,
        _event: UiEvent,
        _ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        EventResult::Ignored
    }
}

impl<State, Msg, Head, Tail> CarouselItems<State, Msg> for ChildPair<Head, Tail>
where
    Head: CarouselItems<State, Msg>,
    Tail: Widget<State, Msg>,
{
    fn item_count(&self) -> usize {
        self.head.item_count().saturating_add(1)
    }

    fn item_focus_count(&self, index: usize, state: &State) -> usize {
        let hc = self.head.item_count();
        if index < hc {
            self.head.item_focus_count(index, state)
        } else if index == hc {
            self.tail.focus_count(state)
        } else {
            0
        }
    }

    fn render_item<R: Renderer>(
        &mut self,
        index: usize,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let hc = self.head.item_count();
        if index < hc {
            self.head.render_item(index, state, rect, ctx)
        } else if index == hc {
            self.tail.render(state, rect, ctx)
        } else {
            Ok(())
        }
    }

    fn handle_item_event(
        &mut self,
        index: usize,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let hc = self.head.item_count();
        if index < hc {
            self.head.handle_item_event(index, state, rect, event, ctx)
        } else if index == hc {
            self.tail.handle_event(state, rect, event, ctx)
        } else {
            EventResult::Ignored
        }
    }

    fn tick_items(&mut self, dt_ms: u32) -> bool {
        let a = self.head.tick_items(dt_ms);
        let b = self.tail.tick(dt_ms);
        a || b
    }

    fn tick_items_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let a = self.head.tick_items_dirty(dt_ms, dirty);
        let b = self.tail.tick_dirty(dt_ms, dirty);
        a || b
    }

    fn next_tick_items_ms(&self) -> Option<u32> {
        min_opt_ms(self.head.next_tick_items_ms(), self.tail.next_tick_in_ms())
    }

    fn render_items_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.head.render_items_overlay(state, rect, ctx)?;
        self.tail.render_overlay(state, rect, ctx)
    }

    fn handle_items_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let res = self.tail.handle_overlay_event(state, rect, event, ctx);
        if res.is_handled() {
            return res;
        }
        self.head.handle_items_overlay_event(state, rect, event, ctx)
    }
}

macro_rules! impl_carousel_tuple {
    ($count:expr => $(($idx:tt, $T:ident)),+) => {
        impl<State, Msg, $($T),+> CarouselItems<State, Msg> for ($($T,)+)
        where
            $($T: Widget<State, Msg>,)+
        {
            fn item_count(&self) -> usize {
                $count
            }

            fn item_focus_count(&self, index: usize, state: &State) -> usize {
                match index {
                    $($idx => self.$idx.focus_count(state),)+
                    _ => 0,
                }
            }

            fn render_item<R: Renderer>(
                &mut self,
                index: usize,
                state: &State,
                rect: Rect,
                ctx: &mut RenderCtx<'_, '_, R>,
            ) -> Result<(), R::Error> {
                match index {
                    $($idx => self.$idx.render(state, rect, ctx),)+
                    _ => Ok(()),
                }
            }

            fn handle_item_event(
                &mut self,
                index: usize,
                state: &mut State,
                rect: Rect,
                event: UiEvent,
                ctx: &mut EventCtx<'_>,
            ) -> EventResult<Msg> {
                match index {
                    $($idx => self.$idx.handle_event(state, rect, event, ctx),)+
                    _ => EventResult::Ignored,
                }
            }

            fn tick_items(&mut self, dt_ms: u32) -> bool {
                let mut active = false;
                $(
                    if self.$idx.tick(dt_ms) {
                        active = true;
                    }
                )+
                active
            }

            fn tick_items_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
                let mut active = false;
                $(
                    if self.$idx.tick_dirty(dt_ms, dirty) {
                        active = true;
                    }
                )+
                active
            }

            fn next_tick_items_ms(&self) -> Option<u32> {
                let mut next = None;
                $(
                    next = min_opt_ms(next, self.$idx.next_tick_in_ms());
                )+
                next
            }

            fn render_items_overlay<R: Renderer>(
                &mut self,
                state: &State,
                rect: Rect,
                ctx: &mut RenderCtx<'_, '_, R>,
            ) -> Result<(), R::Error> {
                $(self.$idx.render_overlay(state, rect, ctx)?;)+
                Ok(())
            }

            fn handle_items_overlay_event(
                &mut self,
                state: &mut State,
                rect: Rect,
                event: UiEvent,
                ctx: &mut EventCtx<'_>,
            ) -> EventResult<Msg> {
                $(
                    let res = self.$idx.handle_overlay_event(state, rect, event, ctx);
                    if res.is_handled() {
                        return res;
                    }
                )+
                EventResult::Ignored
            }
        }
    };
}

impl_carousel_tuple!(1 => (0, W0));
impl_carousel_tuple!(2 => (0, W0), (1, W1));
impl_carousel_tuple!(3 => (0, W0), (1, W1), (2, W2));
impl_carousel_tuple!(4 => (0, W0), (1, W1), (2, W2), (3, W3));
impl_carousel_tuple!(5 => (0, W0), (1, W1), (2, W2), (3, W3), (4, W4));
impl_carousel_tuple!(6 => (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5));
impl_carousel_tuple!(7 => (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6));
impl_carousel_tuple!(8 => (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7));
impl_carousel_tuple!(9 => (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8));
impl_carousel_tuple!(10 => (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9));
impl_carousel_tuple!(11 => (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9), (10, W10));
impl_carousel_tuple!(12 => (0, W0), (1, W1), (2, W2), (3, W3), (4, W4), (5, W5), (6, W6), (7, W7), (8, W8), (9, W9), (10, W10), (11, W11));

/// Generic magnetic scaling and fading carousel container (supports `.static_style(&'static Style)`).
///
/// Holds arbitrary `Widget` children (such as `Column`, `Image`, `RingGauge`, `Switch`, or `Button`)
/// and handles horizontal dragging, snap-to-center easing, dynamic scaling, and `push_opacity` fading.
pub struct Carousel<State, Msg, Items = EmptyChildren, S: StyleRef = Style> {
    items: Items,
    card_w: u16,
    card_h: u16,
    slot_step: u16,
    side_scale_permille: u16,
    side_opacity: u8,
    show_dots: bool,
    direct_nav: bool,
    loop_scroll: bool,
    on_change: Option<fn(usize) -> Msg>,
    on_change_state: Option<fn(&mut State, usize)>,
    on_activate: Option<fn(usize) -> Msg>,
    pos_fp: Animated<i32>,
    last_rect: CompactRect,
    dragging: bool,
    pressed: bool,
    drag_start_fp: i32,
    style: S,
}

impl<State, Msg> Carousel<State, Msg, EmptyChildren, Style> {
    /// Creates an empty magnetic carousel container (add children via `.child(...)` or `.children((...))`).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            items: EmptyChildren,
            card_w: 146,
            card_h: 168,
            slot_step: 144,
            side_scale_permille: 780,
            side_opacity: 130,
            show_dots: true,
            direct_nav: false,
            loop_scroll: true,
            on_change: None,
            on_change_state: None,
            on_activate: None,
            pos_fp: Animated::new(0, 260, Easing::EaseOutCubic),
            last_rect: CompactRect::ZERO,
            dragging: false,
            pressed: false,
            drag_start_fp: 0,
            style: Style::new(),
        }
    }
}

impl<State, Msg> Default for Carousel<State, Msg, EmptyChildren, Style> {
    fn default() -> Self {
        Self::new()
    }
}

impl<State, Msg, Items, S: StyleRef> Carousel<State, Msg, Items, S> {
    /// Replaces this carousel's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> Carousel<State, Msg, Items, &'static Style> {
        Carousel {
            items: self.items,
            card_w: self.card_w,
            card_h: self.card_h,
            slot_step: self.slot_step,
            side_scale_permille: self.side_scale_permille,
            side_opacity: self.side_opacity,
            show_dots: self.show_dots,
            direct_nav: self.direct_nav,
            loop_scroll: self.loop_scroll,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            on_activate: self.on_activate,
            pos_fp: self.pos_fp,
            last_rect: self.last_rect,
            dragging: self.dragging,
            pressed: self.pressed,
            drag_start_fp: self.drag_start_fp,
            style,
        }
    }

    /// Appends a child card widget (compile-time static composition, zero heap allocation).
    #[must_use]
    pub fn child<W>(self, widget: W) -> Carousel<State, Msg, ChildPair<Items, W>, S> {
        Carousel {
            items: ChildPair {
                head: self.items,
                tail: widget,
            },
            card_w: self.card_w,
            card_h: self.card_h,
            slot_step: self.slot_step,
            side_scale_permille: self.side_scale_permille,
            side_opacity: self.side_opacity,
            show_dots: self.show_dots,
            direct_nav: self.direct_nav,
            loop_scroll: self.loop_scroll,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            on_activate: self.on_activate,
            pos_fp: self.pos_fp,
            last_rect: self.last_rect,
            dragging: self.dragging,
            pressed: self.pressed,
            drag_start_fp: self.drag_start_fp,
            style: self.style,
        }
    }

    /// Sets a tuple of 1–12 heterogeneous child widgets (e.g., `.children((card1, card2, card3))`).
    #[must_use]
    pub fn children<T>(self, items: T) -> Carousel<State, Msg, T, S> {
        Carousel {
            items,
            card_w: self.card_w,
            card_h: self.card_h,
            slot_step: self.slot_step,
            side_scale_permille: self.side_scale_permille,
            side_opacity: self.side_opacity,
            show_dots: self.show_dots,
            direct_nav: self.direct_nav,
            loop_scroll: self.loop_scroll,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            on_activate: self.on_activate,
            pos_fp: self.pos_fp,
            last_rect: self.last_rect,
            dragging: self.dragging,
            pressed: self.pressed,
            drag_start_fp: self.drag_start_fp,
            style: self.style,
        }
    }

    /// Sets the base width and height of the centered primary card.
    #[must_use]
    pub const fn card_size(mut self, width: Px, height: Px) -> Self {
        self.card_w = if width.0 < 32 { 32 } else { width.0 };
        self.card_h = if height.0 < 32 { 32 } else { height.0 };
        self
    }

    /// Sets the horizontal spacing between adjacent card centers.
    #[must_use]
    pub const fn slot_step(mut self, step: Px) -> Self {
        self.slot_step = if step.0 < 16 { 16 } else { step.0 };
        self
    }

    /// Sets the scale factor of adjacent side cards in permille (default `780`, i.e., 78%).
    #[must_use]
    pub const fn side_scale(mut self, permille: u16) -> Self {
        self.side_scale_permille = if permille > 1000 {
            1000
        } else if permille < 400 {
            400
        } else {
            permille
        };
        self
    }

    /// Sets the opacity of adjacent side cards (`0..=255`, default `130`).
    #[must_use]
    pub const fn side_opacity(mut self, alpha: u8) -> Self {
        self.side_opacity = alpha;
        self
    }

    /// Controls whether bottom dynamic pill indicator dots are shown (enabled by default).
    #[must_use]
    pub const fn show_dots(mut self, show: bool) -> Self {
        self.show_dots = show;
        self
    }

    /// Enables direct navigation mode: `Prev` / `Next` immediately slide between cards and
    /// `Confirm` triggers [`Self::on_activate`] without requiring focus cycling or edit mode.
    /// Ideal for full-screen launcher/app-picker pages where the carousel is the primary control.
    #[must_use]
    pub const fn direct_nav(mut self, enabled: bool) -> Self {
        self.direct_nav = enabled;
        self
    }

    /// Enables or disables seamless circular wrap-around looping (enabled by default).
    #[must_use]
    pub const fn loop_scroll(mut self, enabled: bool) -> Self {
        self.loop_scroll = enabled;
        self
    }

    /// Binds a strongly-typed message emitted when the centered card is activated
    /// (via `Confirm` in [`Self::direct_nav`] mode, or clicking the centered card).
    #[must_use]
    pub const fn on_activate(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_activate = Some(f);
        self
    }

    /// Binds a strongly-typed message emitted when the centered card index changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Binds a callback that mutates `&mut State` when the centered card index changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_change_state = Some(f);
        self
    }

    fn calc_card_geometry(
        &self,
        content: Rect,
        idx: usize,
        count: usize,
        cur_fp: i32,
    ) -> (Rect, i32, u8) {
        let dots_h = if self.show_dots { 20u32 } else { 0u32 };
        let center_x = content.left().saturating_add((content.size.width / 2) as i32);
        let center_y = content
            .top()
            .saturating_add((content.size.height.saturating_sub(dots_h) / 2) as i32);

        let rel_fp = circular_rel_fp(idx, cur_fp, count, self.loop_scroll);
        let abs_dist = rel_fp.abs();

        let side_s = i32::from(self.side_scale_permille);
        let drop_s = 1000i32.saturating_sub(side_s);
        let scale = if abs_dist <= 1000 {
            1000 - (abs_dist * drop_s) / 1000
        } else {
            (side_s - ((abs_dist - 1000) * drop_s) / 1000).max(480)
        };

        let side_a = i32::from(self.side_opacity);
        let drop_a = 255i32.saturating_sub(side_a);
        let alpha = if abs_dist <= 1000 {
            (255 - (abs_dist * drop_a) / 1000).clamp(0, 255) as u8
        } else {
            (side_a - ((abs_dist - 1000) * side_a) / 1200).clamp(24, 255) as u8
        };

        let x_offset = (rel_fp * i32::from(self.slot_step)) / 1000;
        let cw = ((i32::from(self.card_w) * scale) / 1000).max(24) as u32;
        let ch = ((i32::from(self.card_h) * scale) / 1000).max(24) as u32;
        let cx = center_x.saturating_add(x_offset);

        let rect = Rect::new(
            cx.saturating_sub((cw / 2) as i32),
            center_y.saturating_sub((ch / 2) as i32),
            cw,
            ch,
        );
        (rect, abs_dist, alpha)
    }
}

impl<State, Msg, Items: CarouselItems<State, Msg>, S: StyleRef> Carousel<State, Msg, Items, S> {
    fn max_fp(&self) -> i32 {
        (self.items.item_count().saturating_sub(1) as i32).saturating_mul(1000)
    }

    /// Returns the index of the card currently closest to center.
    #[must_use]
    pub fn active_index(&self) -> usize {
        let count = self.items.item_count();
        if count == 0 {
            return 0;
        }
        if self.loop_scroll && count > 1 {
            let slot = (self.pos_fp.current().saturating_add(500)).div_euclid(1000);
            slot.rem_euclid(count as i32) as usize
        } else {
            let fp = self.pos_fp.current().clamp(0, self.max_fp());
            ((fp.saturating_add(500)) / 1000).clamp(0, count.saturating_sub(1) as i32) as usize
        }
    }

    fn snap_to_slot(&mut self, state: &mut State, slot: i32) -> Option<Msg> {
        let count = self.items.item_count();
        if count == 0 {
            return None;
        }
        let (target_slot, logical_idx) = if self.loop_scroll && count > 1 {
            (slot, slot.rem_euclid(count as i32) as usize)
        } else {
            let clamped = slot.clamp(0, count.saturating_sub(1) as i32);
            (clamped, clamped as usize)
        };
        self.pos_fp.animate_to(target_slot.saturating_mul(1000));
        if let Some(f) = self.on_change_state {
            f(state, logical_idx);
        }
        self.on_change.map(|f| f(logical_idx))
    }

    fn step_by(&mut self, state: &mut State, delta: i32) -> Option<Msg> {
        let count = self.items.item_count();
        if count == 0 {
            return None;
        }
        let base_slot = (self.pos_fp.target().saturating_add(500)).div_euclid(1000);
        self.snap_to_slot(state, base_slot.saturating_add(delta))
    }
}

impl<State, Msg, Items> Styled for Carousel<State, Msg, Items, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, Items, S: StyleRef> Widget<State, Msg> for Carousel<State, Msg, Items, S>
where
    Items: CarouselItems<State, Msg>,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let dots_h = if self.show_dots { 22u32 } else { 0u32 };
        let default_h = u32::from(self.card_h)
            .saturating_add(dots_h)
            .saturating_add(style.padding.vertical());
        Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(default_h),
        )
    }

    fn focus_count(&self, state: &State) -> usize {
        if self.style.as_style().disabled == Some(true) || self.items.item_count() == 0 {
            return 0;
        }
        let active = self.active_index();
        let inner = self.items.item_focus_count(active, state);
        if self.direct_nav {
            inner
        } else {
            1usize.saturating_add(inner)
        }
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = *self.style.as_style();
        self.last_rect = CompactRect::from_rect(rect);
        let inherited = ctx.inherited.inherit(&style);
        let count = self.items.item_count();
        if !inherited.disabled && count > 0 && !self.direct_nav {
            let _ = ctx.next_focus_slot(rect);
        }

        let content = render_box(ctx.renderer, rect, &style, ctx.theme)?;
        if count == 0 || content.is_empty() {
            return Ok(());
        }

        let prev_inherited = ctx.inherited;
        ctx.inherited = inherited;
        let pushed_clip = ctx.renderer.push_clip(content);

        let cur_fp = self.pos_fp.current();
        let active_idx = self.active_index();

        // Painter's algorithm: non-generic sort helper avoids monomorphization bloat in Flash per child tuple
        let mut order: [usize; 16] = [0; 16];
        let n = count.min(16);
        sort_carousel_depth_order(&mut order, n, cur_fp, self.loop_scroll);

        for &idx in order.iter().take(n) {
            let (card_rect, abs_dist, alpha) = self.calc_card_geometry(content, idx, n, cur_fp);
            if abs_dist > 2300 || alpha == 0 {
                continue;
            }

            let card_rect = if idx == active_idx && self.pressed && !self.dragging {
                let dx = (card_rect.size.width * 3) / 100;
                let dy = (card_rect.size.height * 3) / 100;
                Rect::new(
                    card_rect.origin.x.saturating_add(dx as i32),
                    card_rect.origin.y.saturating_add(dy as i32),
                    card_rect.size.width.saturating_sub(dx.saturating_mul(2)),
                    card_rect.size.height.saturating_sub(dy.saturating_mul(2)),
                )
            } else {
                card_rect
            };

            let card_clip = ctx.renderer.push_clip(card_rect);
            let op_pushed = ctx.renderer.push_opacity(alpha);

            if idx == active_idx {
                self.items.render_item(idx, state, card_rect, ctx)?;
                if self.pressed && !self.dragging {
                    ctx.renderer.draw_rounded_rect(
                        card_rect,
                        12,
                        Some(ctx.theme.pressed_overlay),
                        None,
                    )?;
                }
            } else {
                // Non-centered cards do not consume global focus slots, keeping strict parity with focus_count()
                let saved_cursor = ctx.focus_cursor;
                ctx.focus_cursor = usize::MAX / 2;
                self.items.render_item(idx, state, card_rect, ctx)?;
                ctx.focus_cursor = saved_cursor;
            }

            if op_pushed {
                ctx.renderer.pop_opacity();
            }
            if card_clip {
                ctx.renderer.pop_clip();
            }
        }

        // Bottom dynamic indicator dots (extracted as a non-generic helper so only 1 copy is compiled)
        if self.show_dots && n > 1 {
            draw_carousel_dots(
                ctx.renderer,
                content,
                n,
                cur_fp,
                self.loop_scroll,
                ctx.theme.color(ColorToken::Primary),
                ctx.theme.color(ColorToken::Border),
            )?;
        }

        if pushed_clip {
            ctx.renderer.pop_clip();
        }
        ctx.inherited = prev_inherited;
        Ok(())
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let style = *self.style.as_style();
        let inherited = ctx.inherited.inherit(&style);
        let count = self.items.item_count();
        if inherited.disabled || count == 0 {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = if self.direct_nav {
            (0, false)
        } else {
            ctx.next_focus_slot()
        };
        let content = rect.inset(style.padding);
        let cur_fp = self.pos_fp.current();
        let active_idx = self.active_index();
        let (active_rect, _, _) = self.calc_card_geometry(content, active_idx, count, cur_fp);

        let prev_inherited = ctx.inherited;
        ctx.inherited = inherited;

        // 1. Give inner widgets of the centered card first chance (e.g., Button / Switch / Slider)
        let is_drag_event = matches!(
            event,
            UiEvent::Pointer(
                PointerEvent::DragStart { .. }
                    | PointerEvent::DragMove { .. }
                    | PointerEvent::DragEnd { .. }
            )
        );
        let child_res = if !self.dragging || !is_drag_event {
            self.items
                .handle_item_event(active_idx, state, active_rect, event, ctx)
        } else {
            // Keep focus cursor advancement consistent
            ctx.focus_cursor = ctx
                .focus_cursor
                .saturating_add(self.items.item_focus_count(active_idx, state));
            EventResult::Ignored
        };
        ctx.inherited = prev_inherited;

        if child_res.is_handled() {
            return child_res;
        }

        // 2. If unconsumed by children, handle dragging, snapping, side-card click, scroll wheel, and encoder navigation
        let max_fp = self.max_fp();
        let step_px = i32::from(self.slot_step).max(16);

        match event {
            UiEvent::Pointer(PointerEvent::PressDown(pos))
                if active_rect.contains(pos) && self.on_activate.is_some() =>
            {
                self.pressed = true;
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::DragStart { start, current }) if content.contains(start) => {
                ctx.focus.set_current(slot);
                self.dragging = true;
                self.pressed = false;
                self.drag_start_fp = self.pos_fp.current();
                let dx = current.x.saturating_sub(start.x);
                let raw = self.drag_start_fp - (dx * 1000) / step_px;
                let snapped = if self.loop_scroll && count > 1 {
                    raw
                } else {
                    raw.clamp(-280, max_fp + 280)
                };
                self.pos_fp.snap(snapped);
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::DragMove { start, current, .. }) if self.dragging => {
                let dx = current.x.saturating_sub(start.x);
                let raw = self.drag_start_fp - (dx * 1000) / step_px;
                let snapped = if self.loop_scroll && count > 1 {
                    raw
                } else {
                    raw.clamp(-280, max_fp + 280)
                };
                self.pos_fp.snap(snapped);
                ctx.changed = true;
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::DragEnd { total_delta, .. }) if self.dragging => {
                self.dragging = false;
                self.pressed = false;
                let start_slot = (self.drag_start_fp.saturating_add(500)).div_euclid(1000);
                let target_slot = if total_delta.x < -36 {
                    start_slot.saturating_add(1)
                } else if total_delta.x > 36 {
                    start_slot.saturating_sub(1)
                } else {
                    (self.pos_fp.current().saturating_add(500)).div_euclid(1000)
                };
                ctx.changed = true;
                EventResult::consumed_or_emit(self.snap_to_slot(state, target_slot))
            }
            UiEvent::Pointer(PointerEvent::PressUp(_) | PointerEvent::Cancel) if self.dragging => {
                self.dragging = false;
                self.pressed = false;
                let target_slot = (self.pos_fp.current().saturating_add(500)).div_euclid(1000);
                ctx.changed = true;
                EventResult::consumed_or_emit(self.snap_to_slot(state, target_slot))
            }
            UiEvent::Pointer(PointerEvent::PressUp(_) | PointerEvent::Cancel) if self.pressed => {
                self.pressed = false;
                ctx.changed = true;
                EventResult::Ignored
            }
            // Clicking the centered card activates it when `on_activate` is bound
            UiEvent::Pointer(PointerEvent::Click(pos))
                if active_rect.contains(pos) && self.on_activate.is_some() =>
            {
                self.pressed = false;
                ctx.changed = true;
                EventResult::consumed_or_emit(self.on_activate.map(|f| f(active_idx)))
            }
            // Clicking a left/right side card snaps it to center
            UiEvent::Pointer(PointerEvent::Click(pos))
                if content.contains(pos) && !active_rect.contains(pos) =>
            {
                ctx.focus.set_current(slot);
                let cx = content.left().saturating_add((content.size.width / 2) as i32);
                let delta = if pos.x > cx { 1 } else { -1 };
                ctx.changed = true;
                EventResult::consumed_or_emit(self.step_by(state, delta))
            }
            UiEvent::Pointer(PointerEvent::Scroll(delta)) if delta != 0 => {
                let step = if delta > 0 { 1 } else { -1 };
                ctx.changed = true;
                EventResult::consumed_or_emit(self.step_by(state, step))
            }
            _ => match ctx.handle_edit_nav(is_focused, event) {
                EditNavAction::Handled => EventResult::Consumed,
                EditNavAction::Adjust(delta) => {
                    ctx.changed = true;
                    EventResult::consumed_or_emit(self.step_by(state, i32::from(delta)))
                }
                EditNavAction::Ignored => EventResult::Ignored,
            },
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        let a = self.pos_fp.tick(dt_ms);
        if self.loop_scroll && !self.dragging && !a && self.pos_fp.current() == self.pos_fp.target() {
            let count = self.items.item_count();
            if count > 1 {
                let total_fp = (count as i32).saturating_mul(1000);
                let cur = self.pos_fp.current();
                if cur < 0 || cur >= total_fp {
                    self.pos_fp.snap(cur.rem_euclid(total_fp));
                }
            }
        }
        let b = self.items.tick_items(dt_ms);
        a || b
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        let a = self.pos_fp.tick(dt_ms);
        if self.loop_scroll && !self.dragging && !a && self.pos_fp.current() == self.pos_fp.target() {
            let count = self.items.item_count();
            if count > 1 {
                let total_fp = (count as i32).saturating_mul(1000);
                let cur = self.pos_fp.current();
                if cur < 0 || cur >= total_fp {
                    self.pos_fp.snap(cur.rem_euclid(total_fp));
                }
            }
        }
        if a {
            if self.last_rect.is_empty() {
                dirty.mark_full();
            } else {
                dirty.mark_rect(self.last_rect.to_rect());
            }
        }
        let b = self.items.tick_items_dirty(dt_ms, dirty);
        a || b
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        min_opt_ms(self.pos_fp.next_tick_in_ms(), self.items.next_tick_items_ms())
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.items.render_items_overlay(state, rect, ctx)
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let res = self
            .items
            .handle_items_overlay_event(state, rect, event, ctx);
        if res.is_handled() {
            return res;
        }

        if self.direct_nav
            && self.style.as_style().disabled != Some(true)
            && !ctx.focus.is_editing()
            && self.items.item_count() > 0
        {
            let active_idx = self.active_index();
            match event {
                UiEvent::Nav(NavEvent::Next) => {
                    ctx.changed = true;
                    return EventResult::consumed_or_emit(self.step_by(state, 1));
                }
                UiEvent::Nav(NavEvent::Prev) => {
                    ctx.changed = true;
                    return EventResult::consumed_or_emit(self.step_by(state, -1));
                }
                UiEvent::Nav(NavEvent::Confirm) => {
                    return EventResult::consumed_or_emit(self.on_activate.map(|f| f(active_idx)));
                }
                _ => {}
            }
        }

        EventResult::Ignored
    }
}

/// Computes signed fixed-point offset (`1000 = 1 card slot`) from `cur_fp` to card `idx`,
/// wrapping along the shortest circular arc when `loop_scroll` is enabled.
#[inline]
const fn circular_rel_fp(idx: usize, cur_fp: i32, count: usize, loop_scroll: bool) -> i32 {
    let rel = (idx as i32).saturating_mul(1000).saturating_sub(cur_fp);
    if loop_scroll && count > 1 {
        let total = (count as i32).saturating_mul(1000);
        let half = total / 2;
        (rel.saturating_add(half)).rem_euclid(total).saturating_sub(half)
    } else {
        rel
    }
}

/// Non-generic painter's-algorithm depth sort (descending distance from center to avoid per-combination monomorphization).
fn sort_carousel_depth_order(order: &mut [usize; 16], n: usize, cur_fp: i32, loop_scroll: bool) {
    for (i, slot) in order.iter_mut().take(n).enumerate() {
        *slot = i;
    }
    for i in 1..n {
        let key = order.get(i).copied().unwrap_or(0);
        let key_dist = circular_rel_fp(key, cur_fp, n, loop_scroll).abs();
        let mut j = i;
        while j > 0 {
            let prev = order.get(j - 1).copied().unwrap_or(0);
            let prev_dist = circular_rel_fp(prev, cur_fp, n, loop_scroll).abs();
            if prev_dist < key_dist {
                if let Some(dst) = order.get_mut(j) {
                    *dst = prev;
                }
                j -= 1;
            } else {
                break;
            }
        }
        if let Some(dst) = order.get_mut(j) {
            *dst = key;
        }
    }
}

/// Non-generic helper for drawing bottom pill indicator dots.
fn draw_carousel_dots<R: Renderer>(
    renderer: &mut R,
    content: Rect,
    n: usize,
    cur_fp: i32,
    loop_scroll: bool,
    primary: Color,
    muted: Color,
) -> Result<(), R::Error> {
    let center_x = content.left().saturating_add((content.size.width / 2) as i32);
    let dot_y = content.bottom().saturating_sub(10);
    let total_w = (n as u32).saturating_mul(14).saturating_add(10);
    let mut dx = center_x.saturating_sub((total_w / 2) as i32);

    for i in 0..n {
        let d = circular_rel_fp(i, cur_fp, n, loop_scroll).abs().min(1000);
        let pill_w = (6 + ((1000 - d) * 14) / 1000) as u32;
        let t = (((1000 - d) * 255) / 1000) as u8;
        let dot_c = Color::blend(muted, primary, t);
        renderer.draw_rounded_rect(Rect::new(dx, dot_y, pill_w, 6), 3, Some(dot_c), None)?;
        dx = dx.saturating_add(pill_w as i32).saturating_add(6);
    }
    Ok(())
}
