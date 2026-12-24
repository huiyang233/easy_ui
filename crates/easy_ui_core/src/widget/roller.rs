//! Vertical wheel / drum selector `Roller` for time pickers, mode wheels, and rotary dials.

use crate::anim::{Animated, Easing};
use crate::color::Color;
use crate::geometry::{CompactRect, Edges, Point, Px, Rect, Size};
use crate::input::{EventResult, PointerEvent, UiEvent};
use crate::layout::{EditNavAction, EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{Style, StyleRef, Styled};
use crate::theme::{ColorToken, ColorValue};
use crate::widget::traits::Widget;

/// Vertical wheel/drum selector widget (`no_std`, zero heap, supports touch drag/click and rotary encoder edit mode).
pub struct Roller<'a, State, Msg, S: StyleRef = Style> {
    options: &'a [&'a str],
    selected_fn: fn(&State) -> usize,
    on_change: Option<fn(usize) -> Msg>,
    on_change_state: Option<fn(&mut State, usize)>,
    visible_rows: u8,
    row_height: u16,
    wrap_around: bool,
    scroll_px: Animated<i32>,
    drag_accum_y: i16,
    dragging: bool,
    initialized: bool,
    last_rect: CompactRect,
    style: S,
}

impl<'a, State, Msg> Roller<'a, State, Msg, Style> {
    /// Creates a wheel selector over a static slice of option labels.
    #[must_use]
    pub const fn new(options: &'a [&'a str], selected_fn: fn(&State) -> usize) -> Self {
        Self {
            options,
            selected_fn,
            on_change: None,
            on_change_state: None,
            visible_rows: 3,
            row_height: 26,
            wrap_around: false,
            scroll_px: Animated::new(0, 140, Easing::EaseOutCubic),
            drag_accum_y: 0,
            dragging: false,
            initialized: false,
            last_rect: CompactRect::ZERO,
            style: Style::new()
                .padding(Edges::all(4))
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(8),
        }
    }
}

impl<'a, State, Msg, S: StyleRef> Roller<'a, State, Msg, S> {
    /// Replaces the roller's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(
        self,
        style: &'static Style,
    ) -> Roller<'a, State, Msg, &'static Style> {
        Roller {
            options: self.options,
            selected_fn: self.selected_fn,
            on_change: self.on_change,
            on_change_state: self.on_change_state,
            visible_rows: self.visible_rows,
            row_height: self.row_height,
            wrap_around: self.wrap_around,
            scroll_px: self.scroll_px,
            drag_accum_y: self.drag_accum_y,
            dragging: self.dragging,
            initialized: self.initialized,
            last_rect: self.last_rect,
            style,
        }
    }

    /// Sets the number of visible rows (defaults to `3`; clamped to odd `>= 3`).
    #[must_use]
    pub const fn visible_rows(mut self, rows: u8) -> Self {
        let clamped = if rows < 3 { 3 } else { rows };
        self.visible_rows = if clamped.is_multiple_of(2) {
            clamped.saturating_add(1)
        } else {
            clamped
        };
        self
    }

    /// Sets the pixel height of each option row (defaults to `26`).
    #[must_use]
    pub const fn row_height(mut self, height: Px) -> Self {
        self.row_height = if height.0 < 12 { 12 } else { height.0 };
        self
    }

    /// Enables or disables cyclic wrap-around scrolling (defaults to `false`).
    #[must_use]
    pub const fn wrap_around(mut self, wrap: bool) -> Self {
        self.wrap_around = wrap;
        self
    }

    /// Binds a strongly-typed message emitted when the selected option changes.
    #[must_use]
    pub const fn on_change(mut self, f: fn(usize) -> Msg) -> Self {
        self.on_change = Some(f);
        self
    }

    /// Binds a callback mutating `&mut State` directly when the selected option changes.
    #[must_use]
    pub const fn on_change_state(mut self, f: fn(&mut State, usize)) -> Self {
        self.on_change_state = Some(f);
        self
    }

    fn step_index(&self, cur: usize, delta: i32) -> usize {
        let len = self.options.len();
        if len == 0 {
            return 0;
        }
        let cur_clamped = cur.min(len.saturating_sub(1)) as i32;
        if self.wrap_around {
            let len_i = len as i32;
            cur_clamped.saturating_add(delta).rem_euclid(len_i) as usize
        } else {
            cur_clamped
                .saturating_add(delta)
                .clamp(0, (len.saturating_sub(1)) as i32) as usize
        }
    }

    fn apply_index(&self, state: &mut State, next: usize, ctx: &mut EventCtx<'_>) -> EventResult<Msg> {
        let cur = (self.selected_fn)(state);
        if next == cur {
            return EventResult::Consumed;
        }
        if let Some(f) = self.on_change_state {
            f(state, next);
            ctx.changed = true;
        }
        EventResult::consumed_or_emit(self.on_change.map(|f| f(next)))
    }
}

impl<'a, State, Msg> Styled for Roller<'a, State, Msg, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<'a, State, Msg, S: StyleRef> Widget<State, Msg> for Roller<'a, State, Msg, S> {
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, _state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let mut max_text_w = 60u32;
        for &opt in self.options {
            let sz = ctx.measure_text(opt, inherited.font);
            if sz.width > max_text_w {
                max_text_w = sz.width;
            }
        }
        let natural_w = max_text_w
            .saturating_add(24)
            .saturating_add(style.padding.horizontal());
        let natural_h = u32::from(self.visible_rows)
            .saturating_mul(u32::from(self.row_height))
            .saturating_add(style.padding.vertical());
        Size::new(
            style.width.resolve(available.width).unwrap_or(natural_w.min(available.width)),
            style.height.resolve(available.height).unwrap_or(natural_h.min(available.height)),
        )
    }

    fn focus_count(&self, _state: &State) -> usize {
        if self.style.as_style().disabled == Some(true) || self.options.is_empty() {
            0
        } else {
            1
        }
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        self.last_rect = CompactRect::from_rect(rect);
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        let is_focused = if !inherited.disabled && !self.options.is_empty() {
            ctx.next_focus_slot(rect)
        } else {
            false
        };

        let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
        let len = self.options.len();
        if len == 0 {
            return Ok(());
        }

        let rh = i32::from(self.row_height.max(1));
        let selected = (self.selected_fn)(state).min(len.saturating_sub(1));
        let target_px = (selected as i32).saturating_mul(rh);
        if !self.initialized {
            self.scroll_px.snap(target_px);
            self.initialized = true;
        } else if self.scroll_px.target() != target_px {
            self.scroll_px.animate_to(target_px);
        }

        let pushed = ctx.renderer.push_clip(content);
        let center_y = content
            .top()
            .saturating_add((content.size.height / 2) as i32);
        let band_top = center_y.saturating_sub(rh / 2);
        let highlight_rect = Rect::new(content.left(), band_top, content.size.width, rh as u32);
        let is_editing = is_focused && ctx.focus.is_editing();

        // Center selection highlight bar
        let accent = ctx.theme.color(ColorToken::Primary);
        let band_fill = Color::rgba(accent.r, accent.g, accent.b, if is_editing { 48 } else { 28 });
        ctx.renderer.fill_rect_alpha(highlight_rect, band_fill)?;
        let rule_col = if is_editing {
            accent
        } else {
            ctx.theme.color(ColorToken::Border)
        };
        ctx.renderer
            .fill_rect(Rect::new(content.left(), band_top, content.size.width, 1), rule_col)?;
        ctx.renderer.fill_rect(
            Rect::new(
                content.left(),
                band_top.saturating_add(rh).saturating_sub(1),
                content.size.width,
                1,
            ),
            rule_col,
        )?;

        let cur_px = self.scroll_px.current();
        let center_idx = (cur_px + rh / 2).div_euclid(rh);
        let half_rows = i32::from(self.visible_rows / 2).saturating_add(1);
        let active_col = if is_editing {
            accent
        } else {
            inherited.resolved_text_color(ctx.theme)
        };
        let muted_col = ctx.theme.color(ColorToken::TextMuted);

        let mut draw_res = Ok(());
        for offset in -half_rows..=half_rows {
            let virtual_idx = center_idx.saturating_add(offset);
            let actual_idx = if self.wrap_around {
                virtual_idx.rem_euclid(len as i32) as usize
            } else if virtual_idx < 0 || virtual_idx >= len as i32 {
                continue;
            } else {
                virtual_idx as usize
            };
            let Some(&label) = self.options.get(actual_idx) else {
                continue;
            };
            let row_center_y = center_y
                .saturating_add(virtual_idx.saturating_mul(rh))
                .saturating_sub(cur_px);
            let row_top = row_center_y.saturating_sub(rh / 2);
            if row_top >= content.bottom() || row_top.saturating_add(rh) <= content.top() {
                continue;
            }
            let text_sz = ctx.measure_text(label, inherited.font);
            let tx = content
                .left()
                .saturating_add((content.size.width.saturating_sub(text_sz.width) / 2) as i32);
            let ty = row_center_y.saturating_sub((text_sz.height / 2) as i32);
            let dist = row_center_y.abs_diff(center_y);
            let col = if dist < (rh as u32 / 2) {
                active_col
            } else {
                muted_col
            };
            if let Err(e) = ctx.draw_text(Point::new(tx, ty), label, inherited.font, col) {
                draw_res = Err(e);
                break;
            }
        }

        if pushed {
            ctx.renderer.pop_clip();
        }
        draw_res
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let style = self.style.as_style();
        let inherited = ctx.inherited.inherit(style);
        if inherited.disabled || self.options.is_empty() {
            return EventResult::Ignored;
        }
        let (slot, is_focused) = ctx.next_focus_slot();

        match ctx.handle_edit_nav(is_focused, event) {
            EditNavAction::Handled => return EventResult::Consumed,
            EditNavAction::Adjust(delta) => {
                let cur = (self.selected_fn)(state);
                let next = self.step_index(cur, i32::from(delta));
                return self.apply_index(state, next, ctx);
            }
            EditNavAction::Ignored => {}
        }

        let content = rect.inset(style.padding);
        let rh = i32::from(self.row_height.max(1));

        match event {
            UiEvent::Pointer(PointerEvent::Scroll(delta)) if is_focused && delta != 0 => {
                let step = if delta > 0 { 1 } else { -1 };
                let cur = (self.selected_fn)(state);
                let next = self.step_index(cur, step);
                self.apply_index(state, next, ctx)
            }
            UiEvent::Pointer(PointerEvent::DragStart { start, .. }) if content.contains(start) => {
                self.dragging = true;
                self.drag_accum_y = 0;
                ctx.focus.set_current(slot);
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::DragMove { delta, .. }) if self.dragging => {
                let accum = i32::from(self.drag_accum_y).saturating_add(delta.y);
                let step_px = (rh / 2).max(8);
                let steps = -(accum / step_px);
                self.drag_accum_y = (accum % step_px).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                if steps != 0 {
                    let cur = (self.selected_fn)(state);
                    let next = self.step_index(cur, steps);
                    return self.apply_index(state, next, ctx);
                }
                EventResult::Consumed
            }
            UiEvent::Pointer(PointerEvent::DragEnd { .. } | PointerEvent::Cancel) => {
                if self.dragging {
                    self.dragging = false;
                    self.drag_accum_y = 0;
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            UiEvent::Pointer(PointerEvent::Click(pos)) if content.contains(pos) => {
                ctx.focus.set_current(slot);
                let center_y = content
                    .top()
                    .saturating_add((content.size.height / 2) as i32);
                let dy = pos.y.saturating_sub(center_y);
                let row_delta = if dy >= 0 {
                    (dy + rh / 2) / rh
                } else {
                    (dy - rh / 2) / rh
                };
                if row_delta == 0 {
                    ctx.changed = true;
                    return EventResult::Consumed;
                }
                let cur = (self.selected_fn)(state);
                let next = self.step_index(cur, row_delta);
                self.apply_index(state, next, ctx)
            }
            _ => EventResult::Ignored,
        }
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.scroll_px.tick(dt_ms)
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        if self.scroll_px.tick(dt_ms) {
            if self.last_rect.is_empty() {
                dirty.mark_full();
            } else {
                dirty.mark_rect(self.last_rect.to_rect());
            }
            true
        } else {
            false
        }
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        self.scroll_px.next_tick_in_ms()
    }
}
