// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the selection rests in a view and how it moves: the stops of a
//! tree in order, the stop a new tree or query selects, the arrows and
//! the page keys, and the scroll that keeps the selected stop in sight.
//!
//! The inline is the first stop when the view has one, the list's items
//! follow in the order the list shows them, and an empty list's empty
//! state is a stop of its own. Section titles are no stops. The whole
//! view scrolls as one, so a stop's place is its height below the view's
//! top: the inline's as the last layout measured it, a row's from the
//! list's top and the list's geometry.

use torchsnap_gadget_ui::Slot;
use torchsnap_gadget_ui::filter::Filtered;

use crate::ports::launcher::{Action, ActionSlot, ViewTree};
use crate::shared::gadget_view::{ListLayout, SurfaceMeasure, SurfaceStop};

/// A stop by what identifies it across trees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StopKey {
    Inline(String),
    Item(String),
    /// An inert slot has no key; its place in the list stands for it.
    Inert(usize),
    Empty,
}

impl StopKey {
    /// What `selection-changed` tells the view: the key of an item or the
    /// inline, nothing for the empty state or an inert slot.
    pub(super) fn selection(&self) -> Option<String> {
        match self {
            StopKey::Inline(key) | StopKey::Item(key) => Some(key.clone()),
            StopKey::Inert(_) | StopKey::Empty => None,
        }
    }
}

/// The stops of `tree` as the list shows it for `filtered`, in order.
pub(super) fn stops(
    tree: &ViewTree,
    layout: Option<&ListLayout>,
    filtered: Option<&Filtered>,
) -> Vec<StopKey> {
    let mut stops: Vec<StopKey> = tree
        .inline()
        .map(|inline| StopKey::Inline(inline.key().to_owned()))
        .into_iter()
        .collect();
    let Some(collection) = tree.collection() else {
        return stops;
    };
    let order = layout
        .map(|layout| layout.order.as_slice())
        .unwrap_or_default();
    stops.extend(order.iter().map(|&index| {
        match collection.items().get(index).and_then(|slot| slot.item()) {
            Some(item) => StopKey::Item(item.key().to_owned()),
            None => StopKey::Inert(index),
        }
    }));
    let no_matches = collection.no_matches() || filtered.is_some_and(Filtered::no_matches);
    if order.is_empty() && (no_matches || collection.empty().is_some()) {
        stops.push(StopKey::Empty);
    }
    stops
}

/// The stop a view selects on its first tree and on each new query: the
/// inline, else the item the gadget named, else the first item, else the
/// empty state.
pub(super) fn initial_stop(tree: &ViewTree, stops: &[StopKey]) -> Option<StopKey> {
    if let Some(inline) = stops.iter().find(|stop| matches!(stop, StopKey::Inline(_))) {
        return Some(inline.clone());
    }
    let named = tree
        .collection()
        .and_then(|collection| collection.initial())
        .map(|key| StopKey::Item(key.to_owned()));
    if let Some(named) = named.filter(|named| stops.contains(named)) {
        return Some(named);
    }
    stops.first().cloned()
}

/// Where the selection goes in a new set of stops: the same key when it
/// is still there, else the stop at its old place, clamped to the end.
pub(super) fn follow(selected: &StopKey, position: usize, stops: &[StopKey]) -> Option<StopKey> {
    if stops.contains(selected) {
        return Some(selected.clone());
    }
    let last = stops.len().checked_sub(1)?;
    stops.get(position.min(last)).cloned()
}

/// The stop `delta` places from `selected`, clamped to the first and the
/// last.
pub(super) fn step(stops: &[StopKey], selected: Option<&StopKey>, delta: isize) -> Option<StopKey> {
    let last = stops.len().checked_sub(1)?;
    let from = selected
        .and_then(|selected| stops.iter().position(|stop| stop == selected))
        .unwrap_or(0);
    let to = from.saturating_add_signed(delta).min(last);
    stops.get(to).cloned()
}

/// Where the stops stand in a view's layout, in points below its top.
pub(super) struct StopGeometry<'a> {
    pub(super) stops: &'a [StopKey],
    pub(super) layout: Option<&'a ListLayout>,
    pub(super) measure: SurfaceMeasure,
}

impl StopGeometry<'_> {
    /// The top and the height of `stop`.
    pub(super) fn span(&self, stop: &StopKey) -> (f32, f32) {
        let list_top = self.measure.list_top;
        let row = |position: usize| -> (f32, f32) {
            match self.layout {
                Some(layout) => (
                    list_top
                        + layout
                            .geometry
                            .item_top(u32::try_from(position).unwrap_or(u32::MAX)),
                    layout.geometry.row_height(),
                ),
                None => (list_top, 0.0),
            }
        };
        match stop {
            StopKey::Inline(_) => self.measure.inline.unwrap_or((0.0, 0.0)),
            StopKey::Item(_) | StopKey::Inert(_) => {
                let position = self
                    .stops
                    .iter()
                    .filter(|stop| matches!(stop, StopKey::Item(_) | StopKey::Inert(_)))
                    .position(|candidate| candidate == stop)
                    .unwrap_or(0);
                row(position)
            }
            StopKey::Empty => (list_top, (self.measure.height - list_top).max(0.0)),
        }
    }

    /// PageDown from `from`: the last stop that still ends within one room
    /// below `from`'s top, at least the next stop.
    pub(super) fn page_down(&self, from: &StopKey, room: f32) -> Option<StopKey> {
        let (top, _) = self.span(from);
        let at = self.stops.iter().position(|stop| stop == from)?;
        let reach = self.stops[at..]
            .iter()
            .rposition(|stop| {
                let (stop_top, height) = self.span(stop);
                stop_top + height <= top + room
            })
            .map_or(at, |offset| at + offset);
        let to = reach.max(at + 1).min(self.stops.len() - 1);
        self.stops.get(to).cloned()
    }

    /// PageUp from `from`: the first stop that starts within one room above
    /// `from`'s bottom, at least the previous stop.
    pub(super) fn page_up(&self, from: &StopKey, room: f32) -> Option<StopKey> {
        let (top, height) = self.span(from);
        let at = self.stops.iter().position(|stop| stop == from)?;
        let reach = self.stops[..=at]
            .iter()
            .position(|stop| self.span(stop).0 >= top + height - room)
            .unwrap_or(at);
        let to = reach.min(at.saturating_sub(1));
        self.stops.get(to).cloned()
    }

    /// The scroll that shows `stop` in a room of `room` points, moving
    /// `scroll` as little as it takes. The first stop shows the view from
    /// its top, so a header above it is in sight too.
    pub(super) fn scroll_to_show(&self, stop: &StopKey, scroll: f32, room: f32) -> f32 {
        if self.stops.first() == Some(stop) {
            return 0.0;
        }
        let (top, height) = self.span(stop);
        let scroll = if top < scroll {
            top
        } else if top + height > scroll + room {
            top + height - room
        } else {
            scroll
        };
        scroll.clamp(0.0, self.max_scroll(room))
    }

    /// The furthest the view scrolls in a room of `room` points.
    pub(super) fn max_scroll(&self, room: f32) -> f32 {
        (self.measure.height - room).max(0.0)
    }
}

/// The surface's stop for `stop` at its place in the list.
pub(super) fn surface_stop(stop: &StopKey, tree: &ViewTree) -> Option<SurfaceStop> {
    match stop {
        StopKey::Inline(_) => Some(SurfaceStop::Inline),
        StopKey::Item(key) => tree.collection().and_then(|collection| {
            collection
                .items()
                .iter()
                .position(|slot| slot.item().is_some_and(|item| item.key() == key))
                .map(SurfaceStop::Item)
        }),
        StopKey::Inert(index) => Some(SurfaceStop::Item(*index)),
        StopKey::Empty => Some(SurfaceStop::Empty),
    }
}

/// The stop for a stop of the surface.
pub(super) fn stop_of(stop: SurfaceStop, tree: &ViewTree) -> Option<StopKey> {
    match stop {
        SurfaceStop::Inline => tree
            .inline()
            .map(|inline| StopKey::Inline(inline.key().to_owned())),
        SurfaceStop::Item(index) => {
            let collection = tree.collection()?;
            match collection.items().get(index)?.item() {
                Some(item) => Some(StopKey::Item(item.key().to_owned())),
                None => Some(StopKey::Inert(index)),
            }
        }
        SurfaceStop::Empty => Some(StopKey::Empty),
    }
}

/// The launcher's slot for a slot of the model.
pub(super) fn launcher_slot(slot: Slot) -> ActionSlot {
    match slot {
        Slot::Primary => ActionSlot::Primary,
        Slot::Secondary => ActionSlot::Secondary,
        Slot::Copy => ActionSlot::Copy,
        Slot::Reveal => ActionSlot::Reveal,
        Slot::Delete => ActionSlot::Delete,
        Slot::OpenSettings => ActionSlot::OpenSettings,
    }
}

/// The filled slots of `stop` and the title the footer names them by.
pub(super) fn stop_actions(stop: &StopKey, tree: &ViewTree) -> Option<(Vec<Action>, String)> {
    let filled = |actions: &torchsnap_gadget_ui::Actions<String>| -> Vec<Action> {
        actions
            .iter()
            .map(|(slot, action)| Action {
                slot: launcher_slot(slot),
                label: action.label.clone(),
            })
            .collect()
    };
    match stop {
        StopKey::Inline(_) => tree
            .inline()
            .map(|inline| (filled(inline.actions()), inline.title().to_owned())),
        StopKey::Item(key) => tree.collection().and_then(|collection| {
            collection
                .items()
                .iter()
                .filter_map(|slot| slot.item())
                .find(|item| item.key() == key)
                .map(|item| (filled(item.actions()), item.title().to_owned()))
        }),
        StopKey::Inert(_) => None,
        StopKey::Empty => tree.collection().and_then(|collection| {
            let empty = collection.empty()?;
            let action = empty.action()?;
            Some((
                vec![Action {
                    slot: ActionSlot::Primary,
                    label: action.label.clone(),
                }],
                empty.title().to_owned(),
            ))
        }),
    }
}

/// The action in `slot` of a stop: where it runs and whether it asks for
/// a confirmation first.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StopAction {
    pub(super) path: String,
    pub(super) destructive: bool,
}

/// The action in `slot` of `stop` in `tree`, when the stop fills the
/// slot. An empty state has only its Enter action.
pub(super) fn stop_action(stop: &StopKey, tree: &ViewTree, slot: ActionSlot) -> Option<StopAction> {
    let destructive = |actions: &torchsnap_gadget_ui::Actions<String>| {
        actions
            .iter()
            .find(|(filled, _)| launcher_slot(*filled) == slot)
            .map(|(_, action)| action.destructive)
    };
    match stop {
        StopKey::Inline(key) => {
            let inline = tree.inline().filter(|inline| inline.key() == key)?;
            Some(StopAction {
                path: inline.path().to_owned(),
                destructive: destructive(inline.actions())?,
            })
        }
        StopKey::Item(key) => tree.collection().and_then(|collection| {
            let item = collection
                .items()
                .iter()
                .filter_map(|slot| slot.item())
                .find(|item| item.key() == key)?;
            Some(StopAction {
                path: item.path().to_owned(),
                destructive: destructive(item.actions())?,
            })
        }),
        StopKey::Inert(_) => None,
        StopKey::Empty => tree.collection().and_then(|collection| {
            let action = collection.empty()?.action()?;
            (slot == ActionSlot::Primary).then(|| StopAction {
                path: collection.empty_path(),
                destructive: action.destructive,
            })
        }),
    }
}

/// What the user reads and runs on `stop` in `tree`, as one number; `None`
/// when the tree does not hold the stop. Two trees with the same number
/// for a stop show the user the same stop.
pub(super) fn stop_fingerprint(stop: &StopKey, tree: &ViewTree) -> Option<u64> {
    match stop {
        StopKey::Inline(key) => tree
            .inline()
            .filter(|inline| inline.key() == key)
            .map(|inline| inline.fingerprint()),
        StopKey::Item(key) => tree.collection().and_then(|collection| {
            collection
                .items()
                .iter()
                .filter_map(|slot| slot.item())
                .find(|item| item.key() == key)
                .map(|item| item.fingerprint())
        }),
        StopKey::Inert(_) => None,
        StopKey::Empty => tree
            .collection()
            .and_then(|collection| collection.empty())
            .map(|empty| empty.fingerprint()),
    }
}

#[cfg(test)]
#[path = "view_stops_tests.rs"]
mod tests;
