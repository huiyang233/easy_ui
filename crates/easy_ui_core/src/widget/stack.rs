//! Zero-allocation Z-layered `Stack` container (children overlap inside the container's content rect,
//! with optional `Position::Absolute` anchoring and top-down pointer hit-testing).

use crate::geometry::{Rect, Size};
use crate::input::{EventResult, UiEvent};
use crate::layout::{EventCtx, LayoutCtx, RenderCtx};
use crate::render::{DirtyRegion, Renderer, render_box};
use crate::style::{Style, StyleRef, Styled, Visibility};
use crate::widget::children::{ChildList, ChildPair, EmptyChildren};
use crate::widget::traits::Widget;

/// Zero-allocation Z-layered container rendering children in order (first = bottom, last = top).
///
/// Children with `Position::Flow` fill the stack's content rect (or honor explicit width/height);
/// children with `Position::Absolute { anchor, x, y }` anchor relative to any corner/edge/center.
/// Pointer events are hit-tested from top-most child down so overlays/badges intercept touches cleanly.
#[derive(Clone, Debug)]
pub struct Stack<Children = EmptyChildren, S: StyleRef = Style> {
    children: Children,
    style: S,
}

impl Stack<EmptyChildren, Style> {
    /// Creates an empty Z-layered stack container.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            children: EmptyChildren,
            style: Style::new(),
        }
    }
}

impl Default for Stack<EmptyChildren, Style> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Children, S: StyleRef> Stack<Children, S> {
    /// Replaces this stack's style with a Flash-resident `&'static Style` pointer.
    #[must_use]
    pub fn static_style(self, style: &'static Style) -> Stack<Children, &'static Style> {
        Stack {
            children: self.children,
            style,
        }
    }

    /// Appends a child widget on top of existing layers (last added = top-most Z layer).
    #[must_use]
    pub fn child<W>(self, widget: W) -> Stack<ChildPair<Children, W>, S> {
        Stack {
            children: ChildPair {
                head: self.children,
                tail: widget,
            },
            style: self.style,
        }
    }

    /// Sets a static tuple of layered children (`.children((bg, content, badge))`).
    #[must_use]
    pub fn children<C>(self, children: C) -> Stack<C, S> {
        Stack {
            children,
            style: self.style,
        }
    }
}

impl<Children> Styled for Stack<Children, Style> {
    #[inline]
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    #[inline]
    fn style_ref(&self) -> &Style {
        &self.style
    }
}

impl<State, Msg, Children, S> Widget<State, Msg> for Stack<Children, S>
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
        let inner_avail = Size::new(
            style
                .width
                .resolve(available.width)
                .unwrap_or(available.width)
                .saturating_sub(style.padding.horizontal()),
            style
                .height
                .resolve(available.height)
                .unwrap_or(available.height)
                .saturating_sub(style.padding.vertical()),
        );
        let child_ctx = ctx.child(style);
        let max_child = self.children.measure_stack(state, inner_avail, &child_ctx);
        let natural_w = max_child.width.saturating_add(style.padding.horizontal());
        let natural_h = max_child.height.saturating_add(style.padding.vertical());
        Size::new(
            style.width.resolve(available.width).unwrap_or(natural_w),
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
        let pushed = ctx.renderer.push_clip(content);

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
        let res = self
            .children
            .render_children_stack(state, content, &mut child_ctx);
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
        let mut child_ctx = EventCtx {
            theme: ctx.theme,
            inherited: ctx.inherited.inherit(style),
            fonts: ctx.fonts,
            focus: ctx.focus,
            focus_cursor: ctx.focus_cursor,
            changed: false,
        };
        let res = self
            .children
            .handle_children_stack_event(state, content, event, &mut child_ctx);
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
