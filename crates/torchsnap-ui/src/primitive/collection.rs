// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The virtual collections: a list and a grid that draw only the lines in
//! view. Every row of a list is `row_height` high, every row of a grid
//! one cell, and every section header `section_height`, so the place of
//! each line follows from the order of rows and headers alone, without
//! measuring.

use std::ops::Range;

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    ScrollDelta, ScrollEvent, ScrollHandle, SharedString, Styled, Window, div, point, px, relative,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::Section;
use torchsnap_ui_kit::tokens::OverflowMode;

use super::report::CollectionFrame;
use super::{Context, TreeOwner, draw};
use crate::scroll::{RowSteps, ScrollView};
use crate::text::label::{StepStyled, TextStep};

// =========================================================
// Lines and their places
// =========================================================

/// The lines drawn above and below the viewport, so a fast scroll does
/// not show an empty gap before the next frame.
const OVERSCAN: f32 = 200.0;

/// Offsets closer than this, in points, are the same place: line tops are
/// sums of `f32` heights.
const SAME_PLACE: f32 = 0.5;

/// One line of a collection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Line {
    /// The header of the section at this index of the sections.
    Header(usize),
    /// A row of items, from the first item's index in the whole
    /// collection to the end of the row.
    Row(Range<u32>),
}

/// Where a collection last came to rest, in a viewport how high: the
/// offset a wheel step, a revealed row or the snap to a line top left.
/// The draw keeps an offset that is this rest, so a rest between two line
/// tops outlives the frames after it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rest {
    pub(crate) offset: f32,
    pub(crate) viewport: f32,
}

/// The lines of a collection and the top of each in points.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Lines {
    pub(crate) lines: Vec<(Line, f32)>,
    pub(crate) height: f32,
}

/// The lines of `total` items in rows of `per_row` items, each
/// `row_height` high, with a header of `header_height` above the first
/// item of each section. A section starts a new row, so a grid's row
/// never holds items of two sections.
pub(crate) fn lines(
    total: u32,
    per_row: u32,
    sections: &[Section],
    row_height: f32,
    header_height: f32,
) -> Lines {
    let per_row = per_row.max(1);
    let mut lines = Vec::new();
    let mut top = 0.0;
    let mut next = 0;
    // The starts of the stretches between section starts, each with the
    // section it opens.
    let mut stretches: Vec<(u32, Option<usize>)> = vec![(0, None)];
    for (index, section) in sections.iter().enumerate() {
        if section.first < total {
            stretches.push((section.first, Some(index)));
        }
    }
    stretches.push((total, None));
    for pair in stretches.windows(2) {
        let ((start, section), (end, _)) = (pair[0], pair[1]);
        if let Some(index) = section {
            lines.push((Line::Header(index), top));
            top += header_height;
        }
        next = next.max(start);
        while next < end {
            let row_end = (next + per_row).min(end);
            lines.push((Line::Row(next..row_end), top));
            top += row_height;
            next = row_end;
        }
    }
    Lines { lines, height: top }
}

impl Lines {
    /// The indexes of the lines to draw for the viewport from `top` down
    /// `height` points: those that reach into it, widened by [`OVERSCAN`]
    /// on both sides.
    pub(crate) fn in_view(
        &self,
        top: f32,
        height: f32,
        line_height: impl Fn(&Line) -> f32,
    ) -> Range<usize> {
        self.reaching_into(top - OVERSCAN, top + height + OVERSCAN, line_height)
    }

    /// The items whose rows reach into the viewport from `top` down
    /// `height` points, without the overscan: the rows the user sees.
    pub(crate) fn visible_items(
        &self,
        top: f32,
        height: f32,
        line_height: impl Fn(&Line) -> f32,
    ) -> Range<u32> {
        let lines = &self.lines[self.reaching_into(top, top + height, line_height)];
        let mut rows = lines.iter().filter_map(|(line, _)| match line {
            Line::Row(items) => Some(items.clone()),
            Line::Header(_) => None,
        });
        match rows.next() {
            Some(first) => first.start..rows.next_back().map_or(first.end, |last| last.end),
            None => 0..0,
        }
    }

    // ---- The lines as places ----
    //
    // The rests below read the lines only through these methods, so how
    // the lines are kept can change behind them.

    /// How many lines there are.
    fn count(&self) -> usize {
        self.lines.len()
    }

    /// Where line `line` starts, in points from the top of the content.
    fn top(&self, line: usize) -> f32 {
        self.lines[line].1
    }

    /// Where line `line` ends: where the next one starts, or the end of
    /// the content after the last.
    fn bottom(&self, line: usize) -> f32 {
        self.lines
            .get(line + 1)
            .map_or(self.height, |(_, top)| *top)
    }

    /// The line at `y` points: the last one that starts there or above,
    /// and above the first line the first. There must be a line.
    fn line_at(&self, y: f32) -> usize {
        self.lines
            .partition_point(|(_, top)| *top <= y + SAME_PLACE)
            .saturating_sub(1)
    }

    /// The line that holds item `index`.
    fn line_of_item(&self, index: u32) -> Option<usize> {
        self.lines
            .iter()
            .position(|(line, _)| matches!(line, Line::Row(items) if items.contains(&index)))
    }

    fn is_header(&self, line: usize) -> bool {
        matches!(self.lines[line].0, Line::Header(_))
    }

    // ---- Where a list rests ----
    //
    // A list scrolls by lines: a line is a row, a grid row or a section
    // title. Where it rests depends on the way it moved. Moved down, it
    // rests with the bottom line whole and flush with the viewport's
    // bottom, and the top line may be cut. Moved up, it rests with the top
    // line whole and flush with the top, and the bottom line may be cut.
    // Moved without a way, by a dragged scrollbar, a viewport of another
    // height or lines that changed, it goes to the nearest line top.
    //
    // Every rest lies between 0 and the end, where the last line is flush
    // with the viewport's bottom: the content is as high as its lines and
    // no higher.

    /// The last offset in a viewport `viewport` high, or 0 when the lines
    /// fit.
    fn end(&self, viewport: f32) -> f32 {
        (self.height - viewport).max(0.0)
    }

    /// The scroll offset that brings the row of item `index` into the
    /// viewport scrolled to `top` and `height` points high, or `None` when
    /// it is in view already or no row holds the item. A row above comes
    /// in at the top, with its section's header when it is the section's
    /// first; a row below comes in with its bottom flush with the
    /// viewport's bottom, or at its own top when it is taller than the
    /// viewport.
    pub(crate) fn scroll_to_show(&self, index: u32, top: f32, height: f32) -> Option<f32> {
        let at = self.line_of_item(index)?;
        let row_top = self.top(at);
        if row_top < top - SAME_PLACE {
            let header_above = at.checked_sub(1).filter(|above| self.is_header(*above));
            return Some(self.top(header_above.unwrap_or(at)));
        }
        let row_bottom = self.bottom(at);
        if row_bottom <= top + height + SAME_PLACE {
            return None;
        }
        Some((row_bottom - height).min(row_top).min(self.end(height)))
    }

    /// The offset `lines` lines from `from` towards the end, or towards
    /// the start when negative, in a viewport `viewport` high.
    ///
    /// A step down brings in whole the line at the viewport's bottom edge,
    /// the one the edge cuts or the one that starts at it, and rests with
    /// that line's bottom at the edge. A line taller than the viewport
    /// whose top lies below the viewport's top rests with that top at the
    /// top first, and with its bottom at the bottom on the next step.
    ///
    /// A step up brings in whole the line at the viewport's top edge, the
    /// one the edge cuts, or else the line above the one that starts at
    /// it, and rests with that line's top at the top.
    ///
    /// So from a rest with the top line whole, the first step down only
    /// completes the cut bottom line, and from a rest with the bottom line
    /// whole, the first step up only completes the cut top line. In a
    /// viewport a whole number of lines high, both kinds of rest are the
    /// same. `lines` lines are that many steps, which stop at 0 and at the
    /// end.
    pub(crate) fn step(&self, from: f32, lines: i32, viewport: f32) -> f32 {
        let end = self.end(viewport);
        if self.count() == 0 || end <= 0.0 {
            return 0.0;
        }
        let mut at = from.clamp(0.0, end);
        for _ in 0..lines.unsigned_abs() {
            let next = if lines > 0 {
                self.step_down(at, viewport)
            } else {
                self.step_up(at)
            }
            .clamp(0.0, end);
            if (next - at).abs() <= SAME_PLACE {
                break;
            }
            at = next;
        }
        at
    }

    /// One step down from `from`, as [`step`](Self::step) defines it.
    fn step_down(&self, from: f32, viewport: f32) -> f32 {
        let edge = from + viewport;
        if edge >= self.height - SAME_PLACE {
            return from;
        }
        let next = self.line_at(edge);
        let (top, bottom) = (self.top(next), self.bottom(next));
        if bottom - top > viewport + SAME_PLACE && top > from + SAME_PLACE {
            top
        } else {
            bottom - viewport
        }
    }

    /// One step up from `from`, as [`step`](Self::step) defines it.
    fn step_up(&self, from: f32) -> f32 {
        let at = self.line_at(from);
        let starts_at_the_edge = self.top(at) >= from - SAME_PLACE;
        if starts_at_the_edge {
            self.top(at.saturating_sub(1))
        } else {
            self.top(at)
        }
    }

    /// Where the list rests in the frame scrolled to `offset` in a
    /// viewport `viewport` high, after it last rested at `rest`. The
    /// offset stays when it is that rest, in a viewport as high, and the
    /// lines still have a rest there: a rest with the bottom line whole
    /// lies between line tops. Any other offset goes to the nearest line
    /// top.
    pub(crate) fn rest_at(&self, offset: f32, viewport: f32, rest: Option<Rest>) -> f32 {
        let same_rest = rest.is_some_and(|rest| {
            (rest.offset - offset).abs() <= SAME_PLACE
                && (rest.viewport - viewport).abs() <= SAME_PLACE
        });
        if same_rest && self.is_rest(offset, viewport) {
            offset
        } else {
            self.nearest_stop(offset, viewport)
        }
    }

    /// Whether the list can rest at `offset` in a viewport `viewport`
    /// high: at the start or the end, with a line's top at the top, or
    /// with a line's bottom at the bottom.
    fn is_rest(&self, offset: f32, viewport: f32) -> bool {
        let end = self.end(viewport);
        if offset < -SAME_PLACE || offset > end + SAME_PLACE {
            return false;
        }
        let on_a_line_edge = |y: f32| {
            let at = self.line_at(y);
            (self.top(at) - y).abs() <= SAME_PLACE || (self.bottom(at) - y).abs() <= SAME_PLACE
        };
        offset.abs() <= SAME_PLACE
            || (offset - end).abs() <= SAME_PLACE
            || (self.count() > 0 && (on_a_line_edge(offset) || on_a_line_edge(offset + viewport)))
    }

    /// The line top nearest to `offset` in a viewport `viewport` high, or
    /// the end when that top lies past it.
    pub(crate) fn nearest_stop(&self, offset: f32, viewport: f32) -> f32 {
        let end = self.end(viewport);
        if self.count() == 0 || end <= 0.0 {
            return 0.0;
        }
        let at = self.line_at(offset);
        let (above, below) = (self.top(at), self.bottom(at));
        let nearest = if offset - above <= below - offset {
            above
        } else {
            below
        };
        nearest.clamp(0.0, end)
    }

    /// The indexes of the lines that reach into the band from `from` to
    /// `to` points.
    fn reaching_into(
        &self,
        from: f32,
        to: f32,
        line_height: impl Fn(&Line) -> f32,
    ) -> Range<usize> {
        let start = self
            .lines
            .partition_point(|(line, line_top)| line_top + line_height(line) <= from);
        let end = self.lines.partition_point(|(_, line_top)| *line_top < to);
        start..end.max(start)
    }
}

// =========================================================
// The element
// =========================================================

/// How a collection lays out its items.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Shape {
    List { row_height: f32 },
    Grid { min_cell_width: f32, aspect: f32 },
}

/// A virtual list or grid as one scrolling element. The scroll offset
/// lives under the collection's path while it is drawn.
pub(super) struct Collection<'a, A> {
    pub(super) shape: Shape,
    pub(super) header_height: f32,
    pub(super) total: u32,
    pub(super) offset: u32,
    /// The items the owner sent, from `offset` on.
    pub(super) items: &'a [Primitive<A>],
    pub(super) sections: &'a [Section],
    /// Drawn for every item the owner has not sent.
    pub(super) placeholder: &'a Primitive<A>,
    /// The rows scroll sideways together, the content as wide as the
    /// widest row drawn so far; otherwise each cell cuts its item.
    pub(super) scroll_x: bool,
}

impl<A: Clone + 'static> Collection<'_, A> {
    /// The item at `index` of the whole collection, when the owner sent it.
    fn sent(&self, index: u32) -> Option<&Primitive<A>> {
        index
            .checked_sub(self.offset)
            .and_then(|at| self.items.get(at as usize))
    }

    pub(super) fn render(
        &self,
        context: &Context,
        owner: &Rc<dyn TreeOwner<A>>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let handle = window
            .use_keyed_state(context.part("scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        // The collection is a tab stop, whose rows the arrows walk.
        let focus = context.stop_handle(window, cx);
        // The viewport of the last frame. The first frame has none yet, so
        // it draws one more frame once the layout gave it one.
        let viewport = handle.bounds();
        let width = f32::from(viewport.size.width);
        let height = f32::from(viewport.size.height);
        if width == 0.0 {
            window.request_animation_frame();
        }
        let (per_row, row_height) = match self.shape {
            Shape::List { row_height } => (1, row_height),
            Shape::Grid {
                min_cell_width,
                aspect,
            } => {
                let columns = (width / min_cell_width).floor().max(1.0);
                (columns as u32, width / columns / aspect)
            }
        };
        let lines = Rc::new(lines(
            self.total,
            per_row,
            self.sections,
            row_height,
            self.header_height,
        ));
        let header_height = self.header_height;
        let line_height = |line: &Line| match line {
            Line::Header(_) => header_height,
            Line::Row(_) => row_height,
        };
        let mut scrolled = -f32::from(handle.offset().y);

        // The owner's selection moves the list when it changes, not in
        // every frame, so the user can scroll away from the selected row.
        // It waits for a viewport, without which no row is out of view.
        let selected = owner.selected_index(&context.path);
        let followed = window.use_keyed_state(context.part("followed"), cx, |_, _| None::<u32>);
        let rest = window.use_keyed_state(context.part("rest"), cx, |_, _| None::<Rest>);
        if width > 0.0 && *followed.read(cx) != selected {
            if let Some(to) =
                selected.and_then(|index| lines.scroll_to_show(index, scrolled, height))
            {
                scrolled = to;
                handle.set_offset(point(px(0.0), px(-to)));
                remember_rest(&rest, to, height, cx);
            }
            followed.update(cx, |followed, _| *followed = selected);
        }
        // The list stays where the wheel or a revealed row left it; any
        // other offset goes to the nearest line top (`Lines::rest_at`).
        if width > 0.0 {
            let to = lines.rest_at(scrolled, height, *rest.read(cx));
            if (to - scrolled).abs() > SAME_PLACE {
                scrolled = to;
                handle.set_offset(point(handle.offset().x, px(-to)));
            }
            remember_rest(&rest, to, height, cx);
        }

        if let Some(report) = &context.report {
            report.collection_drawn(
                context.path.clone(),
                CollectionFrame {
                    columns: per_row,
                    visible: lines.visible_items(scrolled, height, line_height),
                },
            );
            // The owner scrolls a list of lines to read from the search
            // field, as it scrolls a detail pane.
            report.scroller_drawn(context.path.clone(), handle.clone());
        }
        let visible = lines.in_view(scrolled, height, line_height);

        // A row the list has not drawn has no width yet, so the content is
        // as wide as the widest row drawn under this key, and grows when a
        // wider one comes into view.
        let widest = self
            .scroll_x
            .then(|| window.use_keyed_state(context.part("widest"), cx, |_, _| 0.0_f32));
        let content_width = widest.as_ref().map(|widest| width.max(*widest.read(cx)));

        let mut drawn = Vec::with_capacity(visible.len());
        for (line, top) in &lines.lines[visible] {
            let place = div().absolute().left_0().w_full().top(px(*top));
            let element = match line {
                Line::Header(index) => style_title(place.h(px(header_height)), cx).child(
                    SharedString::from(self.sections[*index].title.clone().into_string()),
                ),
                Line::Row(items) => {
                    let share = relative(1.0 / per_row as f32);
                    let mut cells = Vec::with_capacity(items.len());
                    for index in items.clone() {
                        let sent = self.sent(index);
                        let item = sent.unwrap_or(self.placeholder);
                        // An item's path is its key, or its index in the
                        // whole collection, so it keeps its state as the
                        // excerpt moves.
                        let mut item_context =
                            context.child(torchsnap_ui_kit::path::key_of(item), index as usize);
                        item_context.selected_item = selected == Some(index);
                        // The placeholder holds no actionable to take the
                        // selection, so it is drawn in the selected state
                        // itself: the selection shows on a row on its way.
                        if sent.is_none() {
                            item_context.state.selected = selected == Some(index);
                        }
                        // The collection is the tab stop of its items,
                        // which are leaves.
                        item_context.leaf = true;
                        item_context.fills_cell = true;
                        let cell = draw(item, &item_context, owner, window, cx);
                        let frame = div().w(share).h_full();
                        let frame = match &widest {
                            Some(widest) => {
                                let widest = widest.clone();
                                frame.on_children_prepainted(move |bounds, window, cx| {
                                    let Some(bounds) = bounds.first() else {
                                        return;
                                    };
                                    let row = f32::from(bounds.size.width);
                                    if row > *widest.read(cx) {
                                        widest.update(cx, |widest, _| *widest = row);
                                        window.refresh();
                                    }
                                })
                            }
                            None => frame.overflow_hidden(),
                        };
                        cells.push(frame.child(cell));
                    }
                    place.h(px(row_height)).flex().children(cells)
                }
            };
            drawn.push(element);
        }
        let steps = window.use_keyed_state(context.part("wheel"), cx, |_, _| RowSteps::default());
        let wheel = {
            let (lines, handle, scroll_x) = (lines.clone(), handle.clone(), self.scroll_x);
            move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
                let Some(delta) = rows_delta(event.delta, scroll_x) else {
                    return;
                };
                let viewport = f32::from(handle.bounds().size.height);
                if lines.height <= viewport {
                    return;
                }
                // The list scrolls itself, so the scroll area around it
                // must not move by the event's pixels too.
                cx.stop_propagation();
                let rows = steps.update(cx, |steps, _| {
                    steps.take(delta, row_height, event.touch_phase)
                });
                let from = -f32::from(handle.offset().y);
                let to = lines.step(from, rows, viewport);
                if (to - from).abs() > SAME_PLACE {
                    handle.set_offset(point(handle.offset().x, px(-to)));
                    remember_rest(&rest, to, viewport, cx);
                    window.refresh();
                }
            }
        };
        // The wheel's listener sits on the content, a child of the scroll
        // area, so it hears the event before the area's own listener.
        let content = div()
            .relative()
            .h(px(lines.height))
            .on_scroll(wheel)
            .children(drawn);
        let content = match content_width {
            Some(content_width) => content.w(px(content_width)),
            None => content.w_full(),
        };
        // The area is a scroll view on the collection's handle, so it draws
        // the bars a scrolling `div` draws.
        let x = if self.scroll_x {
            OverflowMode::Auto
        } else {
            OverflowMode::Hidden
        };
        let view = ScrollView::new(context.id())
            .overflow(x, OverflowMode::Auto)
            .track(&handle);
        let view = match &focus {
            Some(focus) => view.track_focus(focus),
            None => view,
        };
        view.size_full().child(content).into_any_element()
    }
}

/// Keeps `offset` in a viewport `viewport` high as the rest the next
/// frames leave alone.
fn remember_rest(rest: &Entity<Option<Rest>>, offset: f32, viewport: f32, cx: &mut App) {
    let new = Some(Rest { offset, viewport });
    if *rest.read(cx) != new {
        rest.update(cx, |rest, _| *rest = new);
    }
}

/// Sets a section title's look on the element that holds it: the title
/// sits on the element's bottom edge, next to the rows it heads, and
/// starts where a kit entry's icon starts, as the rows of a list are
/// mostly kit entries. The height is the one the tree declares.
fn style_title(header: Div, cx: &App) -> Div {
    let palette = crate::theme::palette(cx);
    header
        .flex()
        .items_end()
        .pl(px(torchsnap_ui_kit::components::ENTRY_INSET))
        .pr(px(20.))
        .pb(px(4.))
        .text_step(TextStep::Sm, &crate::theme::metrics(cx))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.text_secondary)
        .truncate()
}

/// The part of `delta` that scrolls the rows, as a vertical delta, or
/// `None` for an event the scroll area handles itself: one that is mostly
/// sideways in a list that scrolls sideways. A list that does not scroll
/// sideways takes a sideways delta for its rows, as GPUI's scroll area does.
fn rows_delta(delta: ScrollDelta, scroll_x: bool) -> Option<ScrollDelta> {
    let (x, y) = match delta {
        ScrollDelta::Pixels(pixels) => (f32::from(pixels.x), f32::from(pixels.y)),
        ScrollDelta::Lines(lines) => (lines.x, lines.y),
    };
    let along = if scroll_x {
        if y.abs() < x.abs() {
            return None;
        }
        y
    } else if y == 0.0 {
        x
    } else {
        y
    };
    if along == 0.0 {
        return None;
    }
    Some(match delta {
        ScrollDelta::Pixels(_) => ScrollDelta::Pixels(point(px(0.0), px(along))),
        ScrollDelta::Lines(_) => ScrollDelta::Lines(point(0.0, along)),
    })
}

#[cfg(test)]
#[path = "collection_tests.rs"]
mod tests;
