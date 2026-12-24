//! Zero-allocation fixed-column `Grid` container for dashboards, tile launchers, and keypads.

use crate::geometry::{Px, Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{Style, StyleRef, Styled, Visibility};
use crate::widget::children::{ChildList, ChildPair, EmptyChildren};
use crate::widget::traits::Widget;

/// Zero-allocation fixed-column grid layout container over static child tuples or chained `.child(...)`.
#[derive(Clone, Debug)]
pub struct Grid<Children = EmptyChildren, S: StyleRef = Style> {
    cols: u16,
    col_gap: u16,
    row_gap: u16,
    cell_height: Option<u16>,
    children: Children,
    style: S,
}

impl Grid<EmptyChildren, Style> {
    /// Creates an empty fixed-column grid container (`cols` is clamped to at least 1).
    #[must_use]
    pub const fn new(cols: u16) -> Self {
        Self {
            cols: if cols == 0 { 1 } else { cols },
            col_gap: 0,
            row_gap: 0,
            cell_height: None,
            children: EmptyChildren,
            style: Style::new(),
        }
    }
}

impl<Children, S: StyleRef> Grid<Children, S> {
    /// Replaces this grid's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Grid<Children, &'static Style> {
        Grid {
            cols: self.cols,
            col_gap: self.col_gap,
            row_gap: self.row_gap,
            cell_height: self.cell_height,
            children: self.children,
            style,
        }
    }

    /// Sets uniform horizontal and vertical gap between grid cells.
    #[must_use]
    pub const fn gap(mut self, gap: Px) -> Self {
        self.col_gap = gap.0;
        self.row_gap = gap.0;
        self
    }

    /// Sets the horizontal gap between columns.
    #[must_use]
    pub const fn col_gap(mut self, gap: Px) -> Self {
        self.col_gap = gap.0;
        self
    }

    /// Sets the vertical gap between rows.
    #[must_use]
    pub const fn row_gap(mut self, gap: Px) -> Self {
        self.row_gap = gap.0;
        self
    }

    /// Sets an explicit uniform row height (skips child height measurement pass when set).
    #[must_use]
    pub const fn cell_height(mut self, height: Px) -> Self {
        self.cell_height = Some(height.0);
        self
    }

    /// Appends a child widget to the next grid cell (row-major order).
    #[must_use]
    pub fn child<W>(self, widget: W) -> Grid<ChildPair<Children, W>, S> {
        Grid {
            cols: self.cols,
            col_gap: self.col_gap,
            row_gap: self.row_gap,
            cell_height: self.cell_height,
            children: ChildPair {
                head: self.children,
                tail: widget,
            },
            style: self.style,
        }
    }

    /// Sets a static tuple of grid cell children (`.children((a, b, c, d))`).
    #[must_use]
    pub fn children<C>(self, children: C) -> Grid<C, S> {
        Grid {
            cols: self.cols,
            col_gap: self.col_gap,
            row_gap: self.row_gap,
            cell_height: self.cell_height,
            children,
            style: self.style,
        }
    }

    #[inline]
    fn compute_cell_geometry<State, Msg>(
        &self,
        state: &State,
        content_size: Size,
        child_ctx: &LayoutCtx<'_>,
    ) -> (usize, u32, u32, usize)
    where
        Children: ChildList<State, Msg>,
    {
        let cols = usize::from(self.cols.max(1));
        let total_col_gaps = (cols.saturating_sub(1) as u32).saturating_mul(u32::from(self.col_gap));
        let cell_w = content_size.width.saturating_sub(total_col_gaps) / (cols as u32);
        if let Some(fixed_h) = self.cell_height {
            let count = self.children.child_len();
            return (cols, cell_w, u32::from(fixed_h), count);
        }
        let cell_avail = Size::new(cell_w, content_size.height);
        let (count, _max_w, max_h) = self
            .children
            .measure_grid_cells(state, cell_avail, child_ctx);
        let rows = count.div_ceil(cols) as u32;
        let cell_h = if max_h > 0 {
            max_h
        } else if rows > 0 {
            let total_row_gaps = rows.saturating_sub(1).saturating_mul(u32::from(self.row_gap));
            content_size.height.saturating_sub(total_row_gaps) / rows
        } else {
            0
        };
        (cols, cell_w, cell_h, count)
    }
}

impl<Children> Styled for Grid<Children, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, Children, S> Widget<State, Msg> for Grid<Children, S>
where
    Children: ChildList<State, Msg>,
    S: StyleRef,
{
    fn widget_style(&self) -> &Style {
        self.style.as_style()
    }

    fn measure(&self, state: &State, available: Size, ctx: &LayoutCtx<'_>) -> Size {
        let style = self.style.as_style();
        if style.visibility == Visibility::Gone {
            return Size::ZERO;
        }
        let inner_w = style
            .width
            .resolve(available.width)
            .unwrap_or(available.width)
            .saturating_sub(style.padding.horizontal());
        let inner_h = style
            .height
            .resolve(available.height)
            .unwrap_or(available.height)
            .saturating_sub(style.padding.vertical());
        let child_ctx = ctx.child(style);
        let (cols, _cell_w, cell_h, count) =
            self.compute_cell_geometry(state, Size::new(inner_w, inner_h), &child_ctx);
        let rows = count.div_ceil(cols) as u32;
        let natural_h = if rows == 0 {
            style.padding.vertical()
        } else {
            rows.saturating_mul(cell_h)
                .saturating_add(rows.saturating_sub(1).saturating_mul(u32::from(self.row_gap)))
                .saturating_add(style.padding.vertical())
        };
        Size::new(
            style.width.resolve(available.width).unwrap_or(available.width),
            style.height.resolve(available.height).unwrap_or(natural_h),
        )
    }

    fn focus_count(&self, state: &State) -> usize {
        if self.style.as_style().visibility != Visibility::Visible {
            return 0;
        }
        self.children.focus_count(state)
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let style = self.style.as_style();
        if style.visibility != Visibility::Visible {
            return Ok(());
        }
        let content = render_box(ctx.renderer, rect, style, ctx.theme)?;
        let inherited = ctx.inherited.inherit(style);
        let layout_ctx = LayoutCtx {
            theme: ctx.theme,
            inherited,
            fonts: ctx.fonts,
        };
        let (cols, cell_w, cell_h, _count) =
            self.compute_cell_geometry(state, content.size, &layout_ctx);

        let pushed = ctx.renderer.push_clip(content);
        let mut cell_idx = 0usize;
        let mut child_ctx = RenderCtx {
            theme: ctx.theme,
            inherited,
            fonts: ctx.fonts,
            renderer: ctx.renderer,
            focus: ctx.focus,
            focus_cursor: ctx.focus_cursor,
            frame_id: ctx.frame_id,
            is_subsequent_band: ctx.is_subsequent_band,
        };
        let res = self.children.render_children_grid(
            state,
            content,
            cols,
            cell_w,
            cell_h,
            u32::from(self.col_gap),
            u32::from(self.row_gap),
            &mut cell_idx,
            &mut child_ctx,
        );
        ctx.focus_cursor = child_ctx.focus_cursor;
        if pushed {
            ctx.renderer.pop_clip();
        }
        res
    }

    fn handle_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        let style = self.style.as_style();
        if style.visibility != Visibility::Visible {
            return EventResult::Ignored;
        }
        let content = rect.inset(style.padding);
        let inherited = ctx.inherited.inherit(style);
        let layout_ctx = LayoutCtx {
            theme: ctx.theme,
            inherited,
            fonts: ctx.fonts,
        };
        let (cols, cell_w, cell_h, _count) =
            self.compute_cell_geometry(state, content.size, &layout_ctx);

        let mut cell_idx = 0usize;
        let mut child_ctx = EventCtx {
            theme: ctx.theme,
            inherited,
            fonts: ctx.fonts,
            focus: ctx.focus,
            focus_cursor: ctx.focus_cursor,
            changed: false,
        };
        let res = self.children.handle_children_grid_event(
            state,
            content,
            cols,
            cell_w,
            cell_h,
            u32::from(self.col_gap),
            u32::from(self.row_gap),
            &mut cell_idx,
            event,
            &mut child_ctx,
        );
        ctx.focus_cursor = child_ctx.focus_cursor;
        ctx.changed |= child_ctx.changed;
        res
    }

    fn tick(&mut self, dt_ms: u32) -> bool {
        self.children.tick_children(dt_ms)
    }

    fn tick_dirty(&mut self, dt_ms: u32, dirty: &mut DirtyRegion<8>) -> bool {
        self.children.tick_children_dirty(dt_ms, dirty)
    }

    fn next_tick_in_ms(&self) -> Option<u32> {
        self.children.next_tick_children_ms()
    }

    fn render_overlay<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        if self.style.as_style().visibility != Visibility::Visible {
            return Ok(());
        }
        self.children.render_children_overlay(state, rect, ctx)
    }

    fn handle_overlay_event(
        &mut self,
        state: &mut State,
        rect: Rect,
        event: UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if self.style.as_style().visibility != Visibility::Visible {
            return EventResult::Ignored;
        }
        self.children
            .handle_children_overlay_event(state, rect, event, ctx)
    }
}
