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
    AnyElement, App, IntoElement, ParentElement, ScrollHandle, SharedString, Styled, Window, div,
    point, px, relative,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::Section;
use torchsnap_ui_kit::tokens::{Color, OverflowMode};

use super::report::CollectionFrame;
use super::{Context, TreeOwner, child_key, draw, style};
use crate::scroll::ScrollView;
use crate::text::label::TextStep;
use crate::theme::Theme;

// =========================================================
// Lines and their places
// =========================================================

/// The lines drawn above and below the viewport, so a fast scroll does
/// not show an empty gap before the next frame.
const OVERSCAN: f32 = 200.0;

/// One line of a collection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Line {
    /// The header of the section at this index of the sections.
    Header(usize),
    /// A row of items, from the first item's index in the whole
    /// collection to the end of the row.
    Row(Range<u32>),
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

    /// The scroll offset that brings the row of item `index` into the
    /// viewport scrolled to `top` and `height` points high, or `None` when
    /// it is in view already or no row holds the item. A row above comes
    /// in at the top, with its section's header when it is the section's
    /// first; a row below comes in at the bottom.
    pub(crate) fn scroll_to_show(
        &self,
        index: u32,
        top: f32,
        height: f32,
        row_height: f32,
    ) -> Option<f32> {
        let at = self
            .lines
            .iter()
            .position(|(line, _)| matches!(line, Line::Row(items) if items.contains(&index)))?;
        let row_top = self.lines[at].1;
        if row_top < top {
            let header_above = at
                .checked_sub(1)
                .filter(|above| matches!(self.lines[*above].0, Line::Header(_)));
            return Some(header_above.map_or(row_top, |above| self.lines[above].1));
        }
        let row_bottom = row_top + row_height;
        (row_bottom > top + height).then_some(row_bottom - height)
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
    /// The item at `index` of the whole collection: the one sent, or the
    /// placeholder.
    fn item(&self, index: u32) -> &Primitive<A> {
        index
            .checked_sub(self.offset)
            .and_then(|at| self.items.get(at as usize))
            .unwrap_or(self.placeholder)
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
        let lines = lines(
            self.total,
            per_row,
            self.sections,
            row_height,
            self.header_height,
        );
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
        if width > 0.0 && *followed.read(cx) != selected {
            if let Some(to) =
                selected.and_then(|index| lines.scroll_to_show(index, scrolled, height, row_height))
            {
                scrolled = to;
                handle.set_offset(point(px(0.0), px(-to)));
            }
            followed.update(cx, |followed, _| *followed = selected);
        }

        if let Some(report) = &context.report {
            report.collection_drawn(
                context.path.clone(),
                CollectionFrame {
                    columns: per_row,
                    visible: lines.visible_items(scrolled, height, line_height),
                },
            );
        }
        let visible = lines.in_view(scrolled, height, line_height);

        // A row the list has not drawn has no width yet, so the content is
        // as wide as the widest row drawn under this key, and grows when a
        // wider one comes into view.
        let widest = self
            .scroll_x
            .then(|| window.use_keyed_state(context.part("widest"), cx, |_, _| 0.0_f32));
        let content_width = widest.as_ref().map(|widest| width.max(*widest.read(cx)));

        let theme = Theme::of(cx);
        let header_step = TextStep::Xs.of(&theme.metrics);
        let header_colour = style::colour(Color::TextSecondary, &theme);
        let mut drawn = Vec::with_capacity(visible.len());
        for (line, top) in &lines.lines[visible] {
            let place = div().absolute().left_0().w_full().top(px(*top));
            let element = match line {
                Line::Header(index) => place
                    .h(px(header_height))
                    .flex()
                    .items_end()
                    .text_size(header_step.size)
                    .line_height(header_step.line_height)
                    .text_color(header_colour)
                    .child(SharedString::from(
                        self.sections[*index].title.clone().into_string(),
                    )),
                Line::Row(items) => {
                    let share = relative(1.0 / per_row as f32);
                    let mut cells = Vec::with_capacity(items.len());
                    for index in items.clone() {
                        let item = self.item(index);
                        // An item's path is its key, or its index in the
                        // whole collection, so it keeps its state as the
                        // window moves.
                        let mut item_context = context.child(child_key(item), index as usize);
                        item_context.selected_item = selected == Some(index);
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
        let extent = px(lines.height);
        let content = div().relative().h(extent).children(drawn);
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
        ScrollView::new(context.id())
            .overflow(x, OverflowMode::Auto)
            .track(&handle)
            .size_full()
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "collection_tests.rs"]
mod tests;
