// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The second pane of a view's split: the detail of the list's selected
//! item, or content of the view's own.
//!
//! A detail belongs to one item, the one its `for` key names. It shows
//! only while that item is selected; while the selection rests elsewhere,
//! on an item the tree does not hold or an inert one, the pane draws its
//! loading state once the wait has lasted as long as the debounce, as the
//! view answers the selection with the detail it asks for. An empty list stands as its empty state in this pane. The state
//! the detail's nodes keep, such as a scroll area's offset, belongs to its
//! item, so another item's detail starts at its top.

use std::cell::RefCell;
use std::hash::Hash;

use gpui::{AnyElement, App, ElementId, ScrollHandle, SharedString, Window, div, prelude::*, px};
use torchsnap_gadget_ui::model::{
    ValidCollection, ValidDetail, ValidKind, ValidNode, ValidPane, ValidSplit,
};
use torchsnap_gadget_ui::ui::layout::HOST;
use torchsnap_gadget_ui::ui::{Axis, Share};
use torchsnap_ui::layout::detail_pane::DetailPane;
use torchsnap_ui::layout::split_pane::{SplitPane, SplitShare};
use torchsnap_ui::loading::Loading;

use super::collection::{held, shown};
use super::content::{Drawer, facts_grid_height};
use super::{LIST_WIDTH, SurfaceStop, ViewSurface};

/// Room between a pane's edge and its content, as the display nodes have.
pub(super) const PANE_PADDING: f32 = 16.0;

/// The width of what a detail pane's content spans, for a split whose list
/// pane is `list_width` points wide, which is `share` of the split's width.
/// The detail pane is what the list pane and the divider leave.
pub(super) fn detail_inner_width(list_width: f32, share: Share) -> f32 {
    let split_width = list_width / split_share(share).fraction();
    let pane = split_width - list_width - SplitPane::DIVIDER;
    pane - 2.0 * DetailPane::BORDER - 2.0 * PANE_PADDING
}

/// The facts at the end of a detail's root stack, which the pane keeps at
/// its bottom at their natural height while the rest of the detail takes
/// the room that is left.
pub(super) struct Tail {
    /// Where in the stack's children the body ends: before the facts, or
    /// before the divider that precedes them.
    body_end: usize,
    /// Where the facts stand in the stack's children.
    facts: usize,
    /// The root stack's gap, which also separates the body from the tail
    /// and the hairline from the facts.
    gap: f32,
    /// What the tail takes: the hairline, the facts, the gap between them
    /// and the space below.
    pub(super) height: f32,
}

/// The tail of `content` in a pane whose content is `inner_width` points
/// wide: the root is a vertical stack whose last child is
/// facts, optionally after a divider, and something stands before them.
/// Any other detail has none and is drawn as one.
pub(super) fn tail<I>(content: &ValidNode<I>, inner_width: f32) -> Option<Tail> {
    let ValidKind::Stack {
        axis: Axis::Vertical,
        gap,
        children,
        ..
    } = content.kind()
    else {
        return None;
    };
    let last = children.len().checked_sub(1)?;
    if !matches!(children[last].kind(), ValidKind::Facts { .. }) {
        return None;
    }
    // The footer draws its own hairline above the facts, so a divider the
    // gadget put there stays out of the body and is not drawn twice.
    let body_end = match last.checked_sub(1) {
        Some(before) if matches!(children[before].kind(), ValidKind::Divider { .. }) => before,
        _ => last,
    };
    if body_end == 0 {
        return None;
    }
    let ValidKind::Facts { facts, .. } = children[last].kind() else {
        return None;
    };
    Some(Tail {
        body_end,
        facts: last,
        gap: gap.points(),
        height: HOST.divider
            + gap.points()
            + facts_grid_height(facts.len(), inner_width)
            + PANE_PADDING,
    })
}

/// The ui crate's share of the first pane for the model's.
pub(super) fn split_share(share: Share) -> SplitShare {
    match share {
        Share::Third => SplitShare::Third,
        Share::Half => SplitShare::Half,
        // A share of a later level splits as the default does.
        _ => SplitShare::TwoFifths,
    }
}

impl<I: Eq + Hash + Clone + 'static> ViewSurface<I> {
    /// Whether `collection` shows no place: it has none, or the query left
    /// none.
    pub(super) fn shows_nothing(&self, collection: &ValidCollection<I>) -> bool {
        shown(collection, self.filtered.as_deref())
            .iter()
            .all(|section| section.rows.is_empty())
    }

    /// What stands beside the list.
    pub(super) fn second_pane(
        &self,
        split: &ValidSplit<I>,
        drawer: &Drawer<'_, I>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        match split.second() {
            ValidPane::Detail(detail) => {
                let list_width = self
                    .list_width
                    .unwrap_or_else(|| LIST_WIDTH * split_share(split.share()).fraction());
                let inner = detail_inner_width(list_width, split.share());
                self.detail(detail, inner, drawer, window, cx)
            }
            ValidPane::Content(node) => {
                // The pane is a stop of Tab and scrolls like a detail, also
                // from the field with Ctrl+D and Ctrl+U.
                let state = format!("view-split-content:{}:{}", self.state, node.path());
                let focus = window
                    .use_keyed_state(
                        ElementId::from(SharedString::from(format!("{state}:focus"))),
                        cx,
                        |_, cx| cx.focus_handle().tab_stop(true),
                    )
                    .read(cx)
                    .clone();
                let scroll = window
                    .use_keyed_state(
                        ElementId::from(SharedString::from(format!("{state}:scroll"))),
                        cx,
                        |_, _| ScrollHandle::new(),
                    )
                    .read(cx)
                    .clone();
                if let Some(detail_scroll) = &self.detail_scroll {
                    detail_scroll.borrow_mut().handle = Some(scroll.clone());
                }
                div()
                    .debug_selector(|| "view-split-content".into())
                    .size_full()
                    .child(
                        DetailPane::new(
                            ElementId::from(SharedString::from(state)),
                            "Content",
                            &focus,
                            &scroll,
                        )
                        .child(
                            div().p(px(PANE_PADDING)).child(drawer.node(
                                node,
                                Axis::Vertical,
                                window,
                                cx,
                            )),
                        ),
                    )
                    .into_any_element()
            }
            // A pane of a later level holds nothing this host draws.
            _ => div().into_any_element(),
        }
    }

    /// The detail pane, whose content is `inner_width` points wide: the
    /// detail when it belongs to the selected item, else the loading state; the list's empty state when it shows none.
    fn detail(
        &self,
        detail: &ValidDetail<I>,
        inner_width: f32,
        drawer: &Drawer<'_, I>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let collection = self.view.collection();
        if let Some(collection) = collection.filter(|collection| self.shows_nothing(collection)) {
            return div()
                .debug_selector(|| "view-empty".into())
                .size_full()
                .child(self.empty(collection))
                .into_any_element();
        }
        let selected_key = match self.selected {
            Some(SurfaceStop::Item(index)) => collection
                .and_then(|collection| held(collection, index))
                .and_then(|slot| slot.item())
                .map(|item| item.key()),
            _ => None,
        };
        let for_key = detail.for_key();
        let content = detail
            .content()
            .filter(|_| for_key.is_some() && for_key == selected_key);
        let item = for_key.unwrap_or_default();
        let focus = window
            .use_keyed_state(
                ElementId::from(SharedString::from(format!(
                    "view-detail-focus:{}",
                    self.state
                ))),
                cx,
                |_, cx| cx.focus_handle().tab_stop(true),
            )
            .read(cx)
            .clone();
        // Kept per item, so another item's detail starts at its top.
        let scroll = window
            .use_keyed_state(
                ElementId::from(SharedString::from(format!(
                    "view-detail-scroll:{}:{item}",
                    self.state
                ))),
                cx,
                |_, _| ScrollHandle::new(),
            )
            .read(cx)
            .clone();
        let label = collection.map_or_else(
            || "Detail".to_owned(),
            |collection| format!("{} detail", collection.label()),
        );
        let pane = DetailPane::new(
            ElementId::from(SharedString::from(format!("view-detail:{}", self.state))),
            label,
            &focus,
            &scroll,
        );
        if content.is_some()
            && let Some(detail_scroll) = &self.detail_scroll
        {
            detail_scroll.borrow_mut().handle = Some(scroll.clone());
        }
        match content {
            Some(node) => {
                let code_lists = RefCell::new(Vec::new());
                let keyed = drawer
                    .keyed(SharedString::from(format!("{}:detail:{item}", self.state)))
                    .in_detail_column(true)
                    .collecting_code(&code_lists);
                let pane = match tail(node, inner_width) {
                    Some(tail) => {
                        // The body is drawn for the room the tail leaves,
                        // so a picture or a text that takes the room it is
                        // given fits above the facts.
                        let room = (keyed.room
                            - self.above
                            - 2.0 * DetailPane::BORDER
                            - PANE_PADDING
                            - tail.gap
                            - tail.height)
                            .max(HOST.text_body);
                        let keyed = keyed.with_room(room);
                        let (body, facts) = keyed
                            .stack_parts(
                                &keyed.with_fact_cells(),
                                node,
                                tail.body_end,
                                tail.facts,
                                window,
                                cx,
                            )
                            .expect("a tail exists only in a vertical stack");
                        pane.footer(
                            div()
                                .w_full()
                                .px(px(PANE_PADDING))
                                .pb(px(PANE_PADDING))
                                .flex()
                                .flex_col()
                                .gap(px(tail.gap))
                                .child(
                                    div()
                                        .debug_selector(|| "view-detail-hairline".into())
                                        .w_full()
                                        .h(px(HOST.divider))
                                        .flex_none()
                                        .bg(keyed.palette.border),
                                )
                                .child(facts),
                        )
                        .child(
                            div()
                                .debug_selector(|| "view-detail-content".into())
                                .w_full()
                                .min_h_full()
                                .px(px(PANE_PADDING))
                                .pt(px(PANE_PADDING))
                                .pb(px(tail.gap))
                                .flex()
                                .flex_col()
                                .child(body),
                        )
                    }
                    None => pane.child(
                        div()
                            .debug_selector(|| "view-detail-content".into())
                            .w_full()
                            .min_h_full()
                            .p(px(PANE_PADDING))
                            .flex()
                            .flex_col()
                            .child(keyed.node(node, Axis::Vertical, window, cx)),
                    ),
                };
                if let Some(detail_scroll) = &self.detail_scroll {
                    detail_scroll.borrow_mut().code = code_lists.take().into_iter().next();
                }
                pane.into_any_element()
            }
            // The wait is counted per selected item, so a move of the
            // selection starts it again even while the view sends no detail
            // with a key of its own.
            None => div()
                .debug_selector(|| "view-detail-loading".into())
                .size_full()
                .child(
                    pane.child(div().size_full().p(px(PANE_PADDING)).child(Loading::ghost(
                        ElementId::from(SharedString::from(format!(
                            "view-detail-loading:{}:{}",
                            self.state,
                            selected_key.unwrap_or("-")
                        ))),
                    ))),
                )
                .into_any_element(),
        }
    }
}
