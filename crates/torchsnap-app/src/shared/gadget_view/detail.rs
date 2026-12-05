// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The second pane of a view's split: the detail of the list's selected
//! item, or content of the view's own.
//!
//! A detail belongs to one item, the one its `for` key names. It shows
//! only while that item is selected; while the selection rests elsewhere,
//! on an item the tree does not hold or an inert one, the pane says it is
//! loading, as the view answers the selection with the detail it asks
//! for. An empty list stands as its empty state in this pane. The state
//! the detail's nodes keep, such as a scroll area's offset, belongs to its
//! item, so another item's detail starts at its top.

use std::hash::Hash;

use gpui::{AnyElement, App, ElementId, ScrollHandle, SharedString, Window, div, prelude::*, px};
use torchsnap_gadget_ui::ui::{Axis, Share, ValidCollection, ValidDetail, ValidPane, ValidSplit};
use torchsnap_ui::layout::detail_pane::DetailPane;
use torchsnap_ui::layout::split_pane::SplitShare;

use super::collection::{held, shown};
use super::content::Drawer;
use super::{SurfaceStop, ViewSurface};

/// Room between a pane's edge and its content, as the display nodes have.
const PANE_PADDING: f32 = 16.0;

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
            ValidPane::Detail(detail) => self.detail(detail, drawer, window, cx),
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

    /// The detail pane: the detail when it belongs to the selected item,
    /// else the loading text; the list's empty state when it shows none.
    fn detail(
        &self,
        detail: &ValidDetail<I>,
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
                let keyed =
                    drawer.keyed(SharedString::from(format!("{}:detail:{item}", self.state)));
                pane.child(
                    div()
                        .debug_selector(|| "view-detail-content".into())
                        .w_full()
                        .p(px(PANE_PADDING))
                        .child(keyed.node(node, Axis::Vertical, window, cx)),
                )
                .into_any_element()
            }
            None => div()
                .debug_selector(|| "view-detail-loading".into())
                .size_full()
                .child(pane.loading(true))
                .into_any_element(),
        }
    }
}
