// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The virtual collections: a list and a grid that draw only the lines in
//! view. Every row of a list is `row_height` high, every row of a grid
//! one cell plus its share of the viewport's spare height, and every
//! section header `section_height`, so the place of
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
use crate::text::label::ScaleStyled;
use torchsnap_ui_kit::tokens::TextSize;

// =========================================================
// Lines and their places
// =========================================================

/// The lines drawn above and below the viewport, so a fast scroll does
/// not show an empty gap before the next frame.
const OVERSCAN: f32 = 200.0;

/// Offsets closer than this, in points, are the same place: line tops
/// come from `f32` heights.
const SAME_PLACE: f32 = 0.5;

/// How many rows of `natural` points a viewport `viewport` high shows
/// whole, and at least one so a viewport shorter than a row still shows
/// the first row.
pub(crate) fn whole_rows(natural: f32, viewport: f32) -> u32 {
    if natural <= 0.0 {
        return 1;
    }
    // Row heights come from a width divided into columns, so a viewport
    // that fits N rows by design can fall a hair short of N of them.
    let fitting = ((viewport + SAME_PLACE) / natural).floor();
    (fitting as u32).max(1)
}

/// The distance from one grid row's top to the next: the viewport divided
/// among the whole rows it shows, so the rows fill its height and none is
/// cut at the bottom. A viewport shorter than a row leaves the row at its
/// natural height.
pub(crate) fn grid_pitch(natural: f32, viewport: f32) -> f32 {
    (viewport / whole_rows(natural, viewport) as f32).max(natural)
}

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

/// The part of a collection from one section start to the next: the
/// header of the section that opens it, if one does, and its rows.
#[derive(Debug, Clone, PartialEq)]
struct Stretch {
    /// Its items, by their index in the whole collection.
    items: Range<u32>,
    /// The section whose header opens it.
    header: Option<usize>,
    /// The index of its first line among the lines of the collection.
    first_line: usize,
    /// Where its first line starts, in points from the top of the content.
    top: f64,
}

impl Stretch {
    fn rows(&self, per_row: u32) -> usize {
        (self.items.end - self.items.start).div_ceil(per_row) as usize
    }

    fn lines(&self, per_row: u32) -> usize {
        usize::from(self.header.is_some()) + self.rows(per_row)
    }
}

/// The lines of a collection and where each starts, computed from the
/// line's place in its stretch rather than kept line by line: a
/// collection of any length costs as much as its sections, and finding the
/// line at an offset or of an item searches the stretches and then the
/// rows of one.
///
/// A top is its row's index times the row height, plus the headers above
/// it, in `f64`, so it does not drift as a sum of `f32` heights would. The
/// layout's offsets are `f32` points, which miss whole points past 2^24;
/// the host refuses a taller collection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Lines {
    stretches: Vec<Stretch>,
    per_row: u32,
    row_height: f64,
    header_height: f64,
    count: usize,
    /// Where the last line ends.
    end: f64,
    /// How high the content is, in points.
    pub(crate) height: f32,
}

/// The lines of `total` items in rows of `per_row` items, each
/// `row_height` high, with a header of `header_height` above the first
/// item of each section. Only a list has sections: the host refuses them
/// in a grid. A section that starts past the end, or not after the one
/// before it, which the host refuses too, has no header.
pub(crate) fn lines(
    total: u32,
    per_row: u32,
    sections: &[Section],
    row_height: f32,
    header_height: f32,
) -> Lines {
    let per_row = per_row.max(1);
    let (row_height, header_height) = (f64::from(row_height), f64::from(header_height));
    // The first item of each stretch, with the section it opens. The
    // stretch before the first section has no header, and no items when
    // a section starts at 0.
    let mut starts: Vec<(u32, Option<usize>)> = vec![(0, None)];
    for (index, section) in sections.iter().enumerate() {
        let last = starts.len() - 1;
        match section.first {
            first if first >= total => {}
            first if first == starts[last].0 && starts[last].1.is_none() => {
                starts[last].1 = Some(index);
            }
            first if first > starts[last].0 => starts.push((first, Some(index))),
            _ => {}
        }
    }
    let mut stretches = Vec::with_capacity(starts.len());
    let (mut first_line, mut top) = (0, 0.0);
    for (at, &(start, header)) in starts.iter().enumerate() {
        let end = starts.get(at + 1).map_or(total, |(next, _)| *next);
        let stretch = Stretch {
            items: start..end,
            header,
            first_line,
            top,
        };
        let count = stretch.lines(per_row);
        if count == 0 {
            continue;
        }
        first_line += count;
        top += if header.is_some() { header_height } else { 0.0 }
            + stretch.rows(per_row) as f64 * row_height;
        stretches.push(stretch);
    }
    Lines {
        stretches,
        per_row,
        row_height,
        header_height,
        count: first_line,
        end: top,
        height: top as f32,
    }
}

impl Lines {
    /// The indexes of the lines to draw for the viewport from `top` down
    /// `height` points: those that reach into it, widened by [`OVERSCAN`]
    /// on both sides.
    pub(crate) fn in_view(&self, top: f32, height: f32) -> Range<usize> {
        self.reaching_into(top - OVERSCAN, top + height + OVERSCAN)
    }

    /// The items whose rows reach into the viewport from `top` down
    /// `height` points, without the overscan: the rows the user sees.
    pub(crate) fn visible_items(&self, top: f32, height: f32) -> Range<u32> {
        let mut rows =
            self.reaching_into(top, top + height)
                .filter_map(|line| match self.line(line) {
                    Line::Row(items) => Some(items),
                    Line::Header(_) => None,
                });
        match rows.next() {
            Some(first) => first.start..rows.next_back().map_or(first.end, |last| last.end),
            None => 0..0,
        }
    }

    /// Line `line`: a section's header or a row of items.
    pub(crate) fn line(&self, line: usize) -> Line {
        let stretch = self.stretch_of(line);
        let at = line - stretch.first_line;
        let row = match stretch.header {
            Some(section) if at == 0 => return Line::Header(section),
            Some(_) => at - 1,
            None => at,
        };
        // The row lies inside the stretch, so its first item fits a `u32`.
        let start = stretch.items.start + row as u32 * self.per_row;
        Line::Row(start..start.saturating_add(self.per_row).min(stretch.items.end))
    }

    /// The stretch that holds line `line`, which must exist.
    fn stretch_of(&self, line: usize) -> &Stretch {
        let after = self
            .stretches
            .partition_point(|stretch| stretch.first_line <= line);
        &self.stretches[after - 1]
    }

    /// Where line `at` of `stretch`, counted from the stretch's first,
    /// starts.
    fn top_in(&self, stretch: &Stretch, at: usize) -> f64 {
        match (stretch.header, at) {
            (Some(_), 0) => stretch.top,
            (Some(_), at) => stretch.top + self.header_height + (at - 1) as f64 * self.row_height,
            (None, at) => stretch.top + at as f64 * self.row_height,
        }
    }

    /// How many lines start where `starts_in` holds for the top: the
    /// lines from the first on, as `starts_in` holds up to some top and
    /// not past it.
    fn lines_starting(&self, starts_in: impl Fn(f64) -> bool) -> usize {
        let after = self
            .stretches
            .partition_point(|stretch| starts_in(stretch.top));
        let Some(stretch) = after.checked_sub(1).map(|at| &self.stretches[at]) else {
            return 0;
        };
        let (mut low, mut high) = (0, stretch.lines(self.per_row));
        while low < high {
            let middle = low + (high - low) / 2;
            if starts_in(self.top_in(stretch, middle)) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        stretch.first_line + low
    }

    // ---- The lines as places ----
    //
    // The rests below read the lines only through these methods.

    /// How many lines there are.
    fn count(&self) -> usize {
        self.count
    }

    /// Where line `line` starts, in points from the top of the content.
    pub(crate) fn line_top(&self, line: usize) -> f32 {
        let stretch = self.stretch_of(line);
        self.top_in(stretch, line - stretch.first_line) as f32
    }

    /// Where line `line` ends: where the next one starts, or the end of
    /// the content after the last.
    fn line_bottom(&self, line: usize) -> f32 {
        if line + 1 < self.count {
            self.line_top(line + 1)
        } else {
            self.height
        }
    }

    /// The line at `y` points: the last one that starts there or above,
    /// and above the first line the first. There must be a line.
    fn line_at(&self, y: f32) -> usize {
        let y = f64::from(y) + f64::from(SAME_PLACE);
        self.lines_starting(|top| top <= y).saturating_sub(1)
    }

    /// The line that holds item `index`.
    fn line_of_item(&self, index: u32) -> Option<usize> {
        let after = self
            .stretches
            .partition_point(|stretch| stretch.items.start <= index);
        let stretch = &self.stretches[after.checked_sub(1)?];
        if !stretch.items.contains(&index) {
            return None;
        }
        let row = ((index - stretch.items.start) / self.per_row) as usize;
        Some(stretch.first_line + usize::from(stretch.header.is_some()) + row)
    }

    fn is_header(&self, line: usize) -> bool {
        let stretch = self.stretch_of(line);
        stretch.header.is_some() && line == stretch.first_line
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
        let row_top = self.line_top(at);
        if row_top < top - SAME_PLACE {
            let header_above = at.checked_sub(1).filter(|above| self.is_header(*above));
            return Some(self.line_top(header_above.unwrap_or(at)));
        }
        let row_bottom = self.line_bottom(at);
        if row_bottom <= top + height + SAME_PLACE {
            return None;
        }
        Some((row_bottom - height).min(row_top).min(self.end(height)))
    }

    /// Half the rows a viewport `viewport` high holds whole, rounded down
    /// and at least one: how many lines Ctrl+D and Ctrl+U move the
    /// collection. It goes by the row height, so it is the same wherever
    /// the collection rests, and a move down and one up match.
    pub(crate) fn half_page(&self, viewport: f32) -> i32 {
        if self.row_height <= 0.0 {
            return 1;
        }
        let whole = ((f64::from(viewport) + f64::from(SAME_PLACE)) / self.row_height).floor();
        ((whole / 2.0).floor() as i32).max(1)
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
        let (top, bottom) = (self.line_top(next), self.line_bottom(next));
        if bottom - top > viewport + SAME_PLACE && top > from + SAME_PLACE {
            top
        } else {
            bottom - viewport
        }
    }

    /// One step up from `from`, as [`step`](Self::step) defines it.
    fn step_up(&self, from: f32) -> f32 {
        let at = self.line_at(from);
        let starts_at_the_edge = self.line_top(at) >= from - SAME_PLACE;
        if starts_at_the_edge {
            self.line_top(at.saturating_sub(1))
        } else {
            self.line_top(at)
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
            (self.line_top(at) - y).abs() <= SAME_PLACE
                || (self.line_bottom(at) - y).abs() <= SAME_PLACE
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
        let (above, below) = (self.line_top(at), self.line_bottom(at));
        let nearest = if offset - above <= below - offset {
            above
        } else {
            below
        };
        nearest.clamp(0.0, end)
    }

    /// The indexes of the lines that reach into the band from `from` to
    /// `to` points: from the first that ends below `from` to the last that
    /// starts above `to`.
    fn reaching_into(&self, from: f32, to: f32) -> Range<usize> {
        let (from, to) = (f64::from(from), f64::from(to));
        // The lines that start at `from` or above end there or above, all
        // but the last of them.
        let start = if from >= self.end {
            self.count
        } else {
            self.lines_starting(|top| top <= from).saturating_sub(1)
        };
        let end = self.lines_starting(|top| top < to);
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

/// A virtual list or grid as one scrolling element. Its scroll offset,
/// focus handle, rest and widest row live under the collection's key path
/// while it is drawn, so unkeyed nodes moving around it keep them.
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
    /// The rows scroll by whole rows and rest on a row. A list of lines to
    /// read scrolls by pixels instead, as the rows are no items to move a
    /// selection through.
    pub(super) snap: bool,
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
            .use_keyed_state(context.state("scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        // The collection is a tab stop, whose rows the arrows walk.
        let focus = context.stop_handle(context.state("focus"), window, cx);
        // Whether a frame laid the collection out under its path: the
        // first frame under a path has no viewport yet, so it asks for the
        // next one, which has. A collection laid out at a width or height
        // of 0 has its viewport too and asks for no more frames.
        let laid_out = window.use_keyed_state(context.state("laid-out"), cx, |_, _| false);
        let known = *laid_out.read(cx);
        if !known {
            window.request_animation_frame();
        }
        let viewport = handle.bounds();
        let width = f32::from(viewport.size.width);
        let height = f32::from(viewport.size.height);
        // A cell is `cell_height` high; its row is `row_height`, which in a
        // grid is taller when the viewport holds a fraction of a row more
        // than whole ones. The cell stays in the middle of its row.
        let (per_row, cell_height, row_height) = match self.shape {
            Shape::List { row_height } => (1, row_height, row_height),
            Shape::Grid {
                min_cell_width,
                aspect,
            } => {
                let columns = (width / min_cell_width).floor().max(1.0);
                let cell_height = width / columns / aspect;
                (columns as u32, cell_height, grid_pitch(cell_height, height))
            }
        };
        // A grid's rows take their height from its width, so a grid draws
        // no cell before it knows its width, and none at a width of 0,
        // where every row would be 0 high and every cell in view. A list
        // draws its first rows before the layout, which a list sized by
        // its content needs.
        let total = match self.shape {
            Shape::Grid { .. } if !known || cell_height <= 0.0 => 0,
            _ => self.total,
        };
        let lines = Rc::new(lines(
            total,
            per_row,
            self.sections,
            row_height,
            self.header_height,
        ));
        let header_height = self.header_height;
        let mut scrolled = -f32::from(handle.offset().y);

        // The owner's selection moves the list when it moved by key, not
        // in every frame and not under the pointer, so the user can scroll
        // away from the selected row and point at a row the edge cuts. The
        // first frame with a viewport shows the selection too, such as a
        // remembered item. Before it, no row is out of view.
        let selected = owner.selected_index(&context.path);
        let reveal = owner.reveal(&context.path);
        let followed = window.use_keyed_state(context.state("followed"), cx, |_, _| None::<u64>);
        let rest = window.use_keyed_state(context.state("rest"), cx, |_, _| None::<Rest>);
        if known {
            // An offset past the end, such as a shorter tree's, is the
            // end, before a row is revealed from it.
            let clamped = scrolled.clamp(0.0, lines.end(height));
            if clamped != scrolled {
                scrolled = clamped;
                handle.set_offset(point(handle.offset().x, px(-scrolled)));
            }
            if *followed.read(cx) != Some(reveal) {
                if let Some(to) =
                    selected.and_then(|index| lines.scroll_to_show(index, scrolled, height))
                {
                    scrolled = to;
                    handle.set_offset(point(px(0.0), px(-to)));
                    remember_rest(&rest, to, height, cx);
                }
                followed.update(cx, |followed, _| *followed = Some(reveal));
            }
            if self.snap {
                // The list stays where the wheel or a revealed row left
                // it; any other offset goes to the nearest line top
                // (`Lines::rest_at`).
                let to = lines.rest_at(scrolled, height, *rest.read(cx));
                if (to - scrolled).abs() > SAME_PLACE {
                    scrolled = to;
                    handle.set_offset(point(handle.offset().x, px(-to)));
                }
                remember_rest(&rest, to, height, cx);
            }
        }

        if let Some(report) = &context.report {
            report.collection_drawn(
                context.path.clone(),
                CollectionFrame {
                    columns: per_row,
                    visible: lines.visible_items(scrolled, height),
                },
            );
            // The owner scrolls a list from the search field: by its rows
            // when it snaps to them, else by half its height like a
            // scrolling `div`.
            report.scroller_drawn(context.path.clone(), handle.clone());
            if self.snap {
                report.rows_drawn(
                    context.path.clone(),
                    RowScroll {
                        lines: lines.clone(),
                        handle: handle.clone(),
                        rest: rest.clone(),
                    },
                );
            }
        }
        let visible = lines.in_view(scrolled, height);

        // A row the list has not drawn has no width yet, so the content is
        // as wide as the widest row drawn under this key, and grows when a
        // wider one comes into view.
        let widest = self
            .scroll_x
            .then(|| window.use_keyed_state(context.state("widest"), cx, |_, _| 0.0_f32));
        // Content that is no wider than the viewport follows it, so a
        // viewport that just narrowed, as a bar's strip does, leaves no
        // sideways scroll for a frame.
        let content_width = widest
            .as_ref()
            .map(|widest| *widest.read(cx))
            .filter(|widest| *widest > width);

        let mut drawn = Vec::with_capacity(visible.len());
        for line in visible {
            let place = div()
                .absolute()
                .left_0()
                .w_full()
                .top(px(lines.line_top(line)));
            let element = match lines.line(line) {
                Line::Header(index) => style_title(place.h(px(header_height)), cx).child(
                    SharedString::from(self.sections[index].title.clone().into_string()),
                ),
                Line::Row(items) => {
                    let share = relative(1.0 / per_row as f32);
                    let mut cells = Vec::with_capacity(items.len());
                    for index in items {
                        let sent = self.sent(index);
                        let item = sent.unwrap_or(self.placeholder);
                        // An item's path is its key, or its index in the
                        // whole collection, so it keeps its state as the
                        // excerpt moves.
                        let mut item_context = context
                            .in_element(false)
                            .child(torchsnap_ui_kit::path::key_of(item), index as usize);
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
                        let frame = div().w(share).h(px(cell_height));
                        let frame = match &widest {
                            // The cell keeps its item's whole width: the
                            // frame holds it in a column as wide as the
                            // item's content and at least as wide as the
                            // frame, which stretches a narrower item, and
                            // measures that column.
                            Some(widest) => {
                                let widest = widest.clone();
                                let whole = div()
                                    .flex()
                                    .flex_col()
                                    .flex_none()
                                    .min_w_full()
                                    .h_full()
                                    .child(cell);
                                frame.flex().child(whole).on_children_prepainted(
                                    move |bounds, window, cx| {
                                        let Some(bounds) = bounds.first() else {
                                            return;
                                        };
                                        let row = f32::from(bounds.size.width);
                                        // A row no wider than the viewport
                                        // was only stretched to it. Keeping
                                        // that width would make the content
                                        // wider than the viewport once a
                                        // bar's strip narrows it. Before the
                                        // first layout the viewport is 0, so
                                        // every row would count as wider.
                                        if !known || row <= width + SAME_PLACE {
                                            return;
                                        }
                                        // The frame is drawing, which drops a
                                        // refresh, so the next one widens the
                                        // content.
                                        if row > *widest.read(cx) {
                                            widest.update(cx, |widest, _| *widest = row);
                                            window.request_animation_frame();
                                        }
                                    },
                                )
                            }
                            None => frame.overflow_hidden().child(cell),
                        };
                        cells.push(frame);
                    }
                    place
                        .h(px(row_height))
                        .flex()
                        .items_center()
                        .children(cells)
                }
            };
            drawn.push(element);
        }
        let steps = window.use_keyed_state(context.state("wheel"), cx, |_, _| RowSteps::default());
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
        // The content prepaints after the scroll area recorded the
        // viewport on the handle, so from here on the handle holds this
        // collection's viewport.
        let content = div().relative().h(px(lines.height));
        // Without the listener the scroll area moves the list by the
        // event's own pixels.
        let content = if self.snap {
            content.on_scroll(wheel)
        } else {
            content
        };
        let content = content
            .on_children_prepainted(move |_, _, cx| {
                if !*laid_out.read(cx) {
                    laid_out.update(cx, |laid_out, _| *laid_out = true);
                }
            })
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
            .scrollbars(context.scrollbars)
            .track(&handle);
        let view = match &focus {
            Some(focus) => view.track_focus(focus),
            None => view,
        };
        view.size_full().child(content).into_any_element()
    }
}

/// What moves a list or grid by rows from outside its frame, as the
/// search field's Ctrl+D and Ctrl+U do: its lines, its scroll handle and
/// where it rests, as the last frame left them.
#[derive(Clone)]
pub(super) struct RowScroll {
    lines: Rc<Lines>,
    handle: ScrollHandle,
    rest: Entity<Option<Rest>>,
}

impl RowScroll {
    /// Moves by half the rows in view, down for `down`, through the steps
    /// the wheel takes, and keeps the offset as the rest: the move counts
    /// as scrolling that way, so after a move down the bottom row is whole
    /// and after a move up the top row.
    pub(super) fn half_page(&self, down: bool, cx: &mut App) {
        let viewport = f32::from(self.handle.bounds().size.height);
        let rows = self.lines.half_page(viewport);
        let from = -f32::from(self.handle.offset().y);
        let to = self
            .lines
            .step(from, if down { rows } else { -rows }, viewport);
        if (to - from).abs() > SAME_PLACE {
            self.handle
                .set_offset(point(self.handle.offset().x, px(-to)));
            remember_rest(&self.rest, to, viewport, cx);
        }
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
        .text_scale(TextSize::Sm, &crate::theme::metrics(cx))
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
