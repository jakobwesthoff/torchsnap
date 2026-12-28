// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The virtual collections: a list and a grid that draw only the lines in
//! view. Where each line lies is computed in [`super::lines`].

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    ScrollDelta, ScrollEvent, ScrollHandle, SharedString, Styled, Window, div, point, px, relative,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::Section;
use torchsnap_ui_kit::tokens::OverflowMode;

use super::lines::{Line, Lines, Rest, SAME_PLACE, grid_pitch, lines};
use super::report::CollectionFrame;
use super::{Context, TreeOwner, draw};
use crate::scroll::{RowSteps, ScrollView};
use crate::text::label::ScaleStyled;
use torchsnap_ui_kit::tokens::TextSize;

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
