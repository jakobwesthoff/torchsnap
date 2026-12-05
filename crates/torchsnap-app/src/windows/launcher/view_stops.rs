// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the selection rests in a view and how it moves: the stops of a
//! tree in order, the stop a new tree or query selects, the arrows and
//! the page keys, and the scroll that keeps the selected stop in sight.
//!
//! The inline is the first stop when the view has one, the list's items
//! follow in the order the list shows them, and an empty list's empty
//! state is a stop of its own. Section titles are no stops. Only the list
//! scrolls, in a pane of its own, so a row's place is its height below the
//! top of the pane's column, from the list's geometry. An inline that
//! stands above the list does not scroll and has no place in that column;
//! one that stands in a split's pane scrolls with the list, and its place
//! is as the last layout measured it.

use torchsnap_gadget_ui::Slot;
use torchsnap_gadget_ui::filter::Filtered;

use crate::ports::launcher::{Action, ActionSlot, ViewTree};
use torchsnap_gadget_ui::ui::geometry::{
    CollectionGeometry, LayoutGeometry, Move, RowSize, SectionSpan,
};

use super::gadget_view::{self, ListLayout, ListOrder, SurfaceMeasure, SurfaceStop};

/// A stop by what identifies it across trees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StopKey {
    Inline(String),
    Item(String),
    /// An inert slot has no key; its place in the whole list stands for it.
    Inert(usize),
    /// A place of a long list the tree does not hold, by its place in the
    /// whole list: selectable, with nothing to run until a window holds it.
    Pending(usize),
    Empty,
}

impl StopKey {
    /// What `selection-changed` tells the view: the key of an item or the
    /// inline, nothing for the empty state, an inert slot or a place not
    /// held.
    pub(super) fn selection(&self) -> Option<String> {
        match self {
            StopKey::Inline(key) | StopKey::Item(key) => Some(key.clone()),
            StopKey::Inert(_) | StopKey::Pending(_) | StopKey::Empty => None,
        }
    }
}

/// The stops of a tree in order: the inline, the places of the list, the
/// empty state. A long list's places are read from its order and window
/// when asked for, so a list of 10 000 places costs no 10 000 stops.
#[derive(Debug, Clone, Default)]
pub(super) struct ViewStops {
    inline: Option<String>,
    list: Option<ListStops>,
    empty: bool,
}

/// The places of the list: their order, and the keys of the held slots by
/// their place in the window (`None` for an inert slot).
#[derive(Debug, Clone)]
struct ListStops {
    order: ListOrder,
    offset: usize,
    keys: Vec<Option<String>>,
    /// The selected item and its place when the window does not hold it:
    /// it stays the selection, not a place to load.
    known: Option<(String, usize)>,
}

impl ListStops {
    fn get(&self, position: usize) -> Option<StopKey> {
        let index = self.order.index(position)?;
        Some(
            match index
                .checked_sub(self.offset)
                .and_then(|local| self.keys.get(local))
            {
                Some(Some(key)) => StopKey::Item(key.clone()),
                Some(None) => StopKey::Inert(index),
                None => match &self.known {
                    Some((key, known)) if *known == index => StopKey::Item(key.clone()),
                    _ => StopKey::Pending(index),
                },
            },
        )
    }

    fn position(&self, stop: &StopKey) -> Option<usize> {
        let index = match stop {
            StopKey::Item(key) => match self
                .keys
                .iter()
                .position(|held| held.as_deref() == Some(key))
            {
                Some(local) => local + self.offset,
                None => match &self.known {
                    Some((known_key, index)) if known_key == key => *index,
                    _ => return None,
                },
            },
            StopKey::Inert(index) | StopKey::Pending(index) => *index,
            StopKey::Inline(_) | StopKey::Empty => return None,
        };
        self.order.position(index)
    }
}

impl ViewStops {
    fn list_len(&self) -> usize {
        self.list.as_ref().map_or(0, |list| list.order.len())
    }

    fn inline_len(&self) -> usize {
        usize::from(self.inline.is_some())
    }

    pub(super) fn len(&self) -> usize {
        self.inline_len() + self.list_len() + usize::from(self.empty)
    }

    /// The stop at `position`.
    pub(super) fn get(&self, position: usize) -> Option<StopKey> {
        if let Some(inline) = &self.inline
            && position == 0
        {
            return Some(StopKey::Inline(inline.clone()));
        }
        let position = position.checked_sub(self.inline_len())?;
        if position < self.list_len() {
            return self.list.as_ref()?.get(position);
        }
        (self.empty && position == self.list_len()).then_some(StopKey::Empty)
    }

    /// Where `stop` stands, when these stops hold it.
    pub(super) fn position(&self, stop: &StopKey) -> Option<usize> {
        let position = match stop {
            StopKey::Inline(key) => return (self.inline.as_ref() == Some(key)).then_some(0),
            StopKey::Empty => return self.empty.then(|| self.inline_len() + self.list_len()),
            _ => self.list.as_ref()?.position(stop)?,
        };
        // A place that now holds an item is no longer the same stop.
        let at = self.inline_len() + position;
        (self.get(at).as_ref() == Some(stop)).then_some(at)
    }

    pub(super) fn contains(&self, stop: &StopKey) -> bool {
        self.position(stop).is_some()
    }

    pub(super) fn first(&self) -> Option<StopKey> {
        self.get(0)
    }

    /// The stop whose selection key is `key`: the inline's or an item's.
    pub(super) fn find_key(&self, key: &str) -> Option<(usize, StopKey)> {
        [
            StopKey::Inline(key.to_owned()),
            StopKey::Item(key.to_owned()),
        ]
        .into_iter()
        .find_map(|stop| self.position(&stop).map(|at| (at, stop)))
    }

    /// The same stops, with `key` the selected item at `index` of the whole
    /// list although the window does not hold it.
    pub(super) fn knowing(mut self, key: &str, index: usize) -> Self {
        if let Some(list) = &mut self.list {
            list.known = Some((key.to_owned(), index));
        }
        self
    }

    /// The place of the whole list `stop` stands at, for a stop of the
    /// list.
    pub(super) fn place(&self, stop: &StopKey) -> Option<usize> {
        let list = self.list.as_ref()?;
        list.order.index(self.list_position(stop)?)
    }

    /// The stop at place `index` of the whole list.
    pub(super) fn at_place(&self, index: usize) -> Option<StopKey> {
        let position = self.list.as_ref()?.order.position(index)?;
        self.get(self.inline_len() + position)
    }

    /// The place of the list at `stop`'s position in the list, the inline
    /// and the empty state not counted.
    pub(super) fn list_position(&self, stop: &StopKey) -> Option<usize> {
        match stop {
            StopKey::Inline(_) | StopKey::Empty => None,
            _ => self.position(stop).map(|at| at - self.inline_len()),
        }
    }

    /// Every stop in order; for tests and short lists.
    #[cfg(test)]
    pub(super) fn to_vec(&self) -> Vec<StopKey> {
        (0..self.len()).filter_map(|at| self.get(at)).collect()
    }

    /// The stops of an inline and a whole list of items `keys`.
    #[cfg(test)]
    pub(super) fn listed(inline: Option<&str>, keys: &[&str]) -> Self {
        Self {
            inline: inline.map(str::to_owned),
            list: Some(ListStops {
                order: ListOrder::Whole(keys.len()),
                offset: 0,
                keys: keys.iter().map(|key| Some((*key).to_owned())).collect(),
                known: None,
            }),
            empty: false,
        }
    }
}

/// The stops of `tree` as the list shows it for `filtered`, in order.
pub(super) fn stops(
    tree: &ViewTree,
    layout: Option<&ListLayout>,
    filtered: Option<&Filtered>,
) -> ViewStops {
    let inline = tree.inline().map(|inline| inline.key().to_owned());
    let Some(collection) = tree.collection() else {
        return ViewStops {
            inline,
            ..ViewStops::default()
        };
    };
    let order = layout.map_or(ListOrder::Filtered(Vec::new()), |layout| {
        layout.order.clone()
    });
    let no_matches = collection.no_matches() || filtered.is_some_and(Filtered::no_matches);
    let empty = order.is_empty() && (no_matches || collection.empty().is_some());
    let keys = collection
        .items()
        .iter()
        .map(|slot| slot.item().map(|item| item.key().to_owned()))
        .collect();
    ViewStops {
        inline,
        list: Some(ListStops {
            order,
            offset: collection.offset() as usize,
            keys,
            known: None,
        }),
        empty,
    }
}

/// The stop a view selects on its first tree and on each new query: the
/// inline, else the item the gadget named, else the first item, else the
/// empty state.
pub(super) fn initial_stop(tree: &ViewTree, stops: &ViewStops) -> Option<StopKey> {
    if let Some(inline) = stops.inline.as_ref() {
        return Some(StopKey::Inline(inline.clone()));
    }
    let named = tree
        .collection()
        .and_then(|collection| collection.initial())
        .map(|key| StopKey::Item(key.to_owned()));
    if let Some(named) = named.filter(|named| stops.contains(named)) {
        return Some(named);
    }
    // A long list names its initial item by its place, which the window
    // may not hold: the place is selected and loads.
    let initial_index = tree
        .collection()
        .and_then(|collection| collection.initial_index());
    if let Some(stop) = initial_index.and_then(|index| stops.at_place(index as usize)) {
        return Some(stop);
    }
    stops.first()
}

/// Where the selection goes in a new set of stops: the same key when it
/// is still there, else the stop at its old place, clamped to the end.
pub(super) fn follow(selected: &StopKey, position: usize, stops: &ViewStops) -> Option<StopKey> {
    if stops.contains(selected) {
        return Some(selected.clone());
    }
    let last = stops.len().checked_sub(1)?;
    stops.get(position.min(last))
}

/// The stop `delta` places from `selected`, clamped to the first and the
/// last.
pub(super) fn step(stops: &ViewStops, selected: Option<&StopKey>, delta: isize) -> Option<StopKey> {
    let last = stops.len().checked_sub(1)?;
    let from = selected
        .and_then(|selected| stops.position(selected))
        .unwrap_or(0);
    let to = from.saturating_add_signed(delta).min(last);
    stops.get(to)
}

/// Where the stops stand in a view's layout, in points below its top.
pub(super) struct StopGeometry<'a> {
    pub(super) stops: &'a ViewStops,
    pub(super) layout: Option<&'a ListLayout>,
    pub(super) measure: SurfaceMeasure,
}

impl StopGeometry<'_> {
    /// The top and the height of `stop` in the scrolling column. An inline
    /// that does not scroll with the list is at the column's top.
    pub(super) fn span(&self, stop: &StopKey) -> (f32, f32) {
        let list_top = self.measure.list_top;
        match stop {
            StopKey::Inline(_) => self.measure.inline.unwrap_or((0.0, 0.0)),
            StopKey::Empty => (list_top, (self.measure.height - list_top).max(0.0)),
            _ => match (self.layout, self.stops.list_position(stop)) {
                (Some(layout), Some(position)) => (
                    list_top
                        + layout
                            .geometry
                            .item_top(u32::try_from(position).unwrap_or(u32::MAX)),
                    layout.geometry.row_height(),
                ),
                _ => (list_top, 0.0),
            },
        }
    }

    /// The stop at list position `position` of the geometry.
    fn list_stop(&self, position: u32) -> Option<StopKey> {
        self.stops.get(self.stops.inline_len() + position as usize)
    }

    /// PageDown from `from`: the last stop that still ends within one room
    /// below `from`'s top, at least the next stop. Within the list the
    /// geometry pages by rows, crossing section headers by their height.
    pub(super) fn page_down(&self, from: &StopKey, window_height: f32) -> Option<StopKey> {
        let at = self.stops.position(from)?;
        let next = || self.stops.get((at + 1).min(self.stops.len() - 1));
        let Some(layout) = self.layout else {
            return next();
        };
        match self.stops.list_position(from) {
            Some(position) => match layout
                .geometry
                .page_down(u32::try_from(position).unwrap_or(u32::MAX), window_height)
            {
                Move::To(to) => self.list_stop(to),
                // At the list's end, PageDown goes to the stop below it.
                Move::Above | Move::Stay => next(),
            },
            None => {
                // From the inline, the last row that ends within the room
                // below the inline's top.
                let (top, _) = self.span(from);
                let reach = top + window_height - self.measure.list_top;
                let rows = layout.geometry.items_in(0.0..reach.max(0.0));
                let ends_within = |row: u32| {
                    layout.geometry.item_top(row) + layout.geometry.row_height() <= reach
                };
                // The last row the range touches may end past the room.
                let fits = rows
                    .end
                    .checked_sub(1)
                    .filter(|&last| ends_within(last))
                    .or_else(|| rows.end.checked_sub(2).filter(|&last| ends_within(last)));
                fits.and_then(|last| self.list_stop(last))
                    .filter(|stop| self.stops.position(stop) > Some(at))
                    .or_else(next)
            }
        }
    }

    /// Down from `from` in a grid: the cell below in its column, nothing
    /// from the last row; from a stop outside the list the next stop.
    pub(super) fn down(&self, from: &StopKey) -> Option<StopKey> {
        match (self.layout, self.stops.list_position(from)) {
            (Some(layout), Some(position)) => {
                match layout
                    .geometry
                    .down(u32::try_from(position).unwrap_or(u32::MAX))
                {
                    Move::To(to) => self.list_stop(to),
                    Move::Above | Move::Stay => None,
                }
            }
            _ => step(self.stops, Some(from), 1),
        }
    }

    /// Up from `from` in a grid: the cell above in its column, the inline
    /// from the first row, nothing without one.
    pub(super) fn up(&self, from: &StopKey) -> Option<StopKey> {
        match (self.layout, self.stops.list_position(from)) {
            (Some(layout), Some(position)) => {
                match layout
                    .geometry
                    .up(u32::try_from(position).unwrap_or(u32::MAX))
                {
                    Move::To(to) => self.list_stop(to),
                    Move::Above => self
                        .stops
                        .get(0)
                        .filter(|stop| matches!(stop, StopKey::Inline(_))),
                    Move::Stay => None,
                }
            }
            _ => step(self.stops, Some(from), -1),
        }
    }

    /// Left (`forward` false) or right from `from` in a grid: the cell
    /// before or after, across rows and sections; nothing past either end
    /// or outside the list.
    pub(super) fn beside(&self, from: &StopKey, forward: bool) -> Option<StopKey> {
        let layout = self.layout?;
        let position = u32::try_from(self.stops.list_position(from)?).unwrap_or(u32::MAX);
        let to = if forward {
            layout.geometry.right(position)
        } else {
            layout.geometry.left(position)
        };
        match to {
            Move::To(to) => self.list_stop(to),
            Move::Above | Move::Stay => None,
        }
    }

    /// PageUp from `from`: the first stop that starts within one room above
    /// `from`'s bottom, at least the previous stop.
    pub(super) fn page_up(&self, from: &StopKey, window_height: f32) -> Option<StopKey> {
        let at = self.stops.position(from)?;
        let previous = || self.stops.get(at.saturating_sub(1));
        let (Some(layout), Some(position)) = (self.layout, self.stops.list_position(from)) else {
            return previous();
        };
        match layout
            .geometry
            .page_up(u32::try_from(position).unwrap_or(u32::MAX), window_height)
        {
            Move::To(to) => self.list_stop(to),
            Move::Above => self.stops.get(0),
            Move::Stay => previous(),
        }
    }

    /// The scroll that shows `stop` in a room of `room` points, moving
    /// `scroll` as little as it takes. The first stop shows the view from
    /// its top, so a header above it is in sight too.
    pub(super) fn scroll_to_show(&self, stop: &StopKey, scroll: f32, window_height: f32) -> f32 {
        if self.stops.first().as_ref() == Some(stop) {
            return 0.0;
        }
        let (top, height) = self.span(stop);
        let scroll = if top < scroll {
            top
        } else if top + height > scroll + window_height {
            top + height - window_height
        } else {
            scroll
        };
        scroll.clamp(0.0, self.max_scroll(window_height))
    }

    /// The furthest the view scrolls in a room of `room` points. The list's
    /// geometry knows its height before a frame measured the surface, so a
    /// place of a list that just arrived scrolls into view at once.
    pub(super) fn max_scroll(&self, window_height: f32) -> f32 {
        let list_bottom = self.layout.map_or(0.0, |layout| {
            self.measure.list_top + layout.geometry.total_height()
        });
        (self.measure.height.max(list_bottom) - window_height).max(0.0)
    }
}

/// The stops of the result list in the terms of a view's: its inline view
/// when one is live, then one stop per row, so the page keys and the rows
/// that fit a room come from the same [`StopGeometry`] as a view's.
///
/// A row has no key of its own; its place in the list stands for it, as for
/// a view's inert slot. The inline stands outside the geometry's heights:
/// it is pinned above the rows and takes its height from the room the rows
/// get, so the geometry starts at the first row.
pub(super) struct ResultStops {
    stops: ViewStops,
    layout: ListLayout,
    count: usize,
}

impl ResultStops {
    /// The height of one result row.
    pub(super) fn row_height() -> f32 {
        RowSize::Single.points()
    }

    /// How many rows fit `room` points, and at least one.
    pub(super) fn rows_in(window_height: f32) -> usize {
        Self::new(None, 0)
            .layout
            .geometry
            .page_items(window_height.max(0.0)) as usize
    }

    pub(super) fn new(inline: Option<&str>, count: usize) -> Self {
        let geometry = CollectionGeometry::new(
            &[SectionSpan {
                titled: false,
                count: u32::try_from(count).unwrap_or(u32::MAX),
            }],
            LayoutGeometry::Rows(RowSize::Single),
        );
        Self {
            stops: ViewStops {
                inline: inline.map(str::to_owned),
                list: Some(ListStops {
                    order: ListOrder::Whole(count),
                    offset: 0,
                    keys: vec![None; count],
                    known: None,
                }),
                empty: false,
            },
            layout: ListLayout {
                order: ListOrder::Whole(count),
                geometry,
            },
            count,
        }
    }

    pub(super) fn geometry(&self) -> StopGeometry<'_> {
        StopGeometry {
            stops: &self.stops,
            layout: Some(&self.layout),
            measure: SurfaceMeasure {
                list_top: 0.0,
                inline: None,
                height: self.count as f32 * Self::row_height(),
                above: 0.0,
                list_viewport: None,
            },
        }
    }

    pub(super) fn inline(&self) -> Option<StopKey> {
        self.stops
            .first()
            .filter(|stop| matches!(stop, StopKey::Inline(_)))
    }

    /// The stop of row `index`.
    pub(super) fn row(&self, index: usize) -> StopKey {
        StopKey::Inert(index)
    }

    /// The row a stop of these stops stands for.
    pub(super) fn row_of(&self, stop: &StopKey) -> Option<usize> {
        self.stops.place(stop)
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
                .map(|local| SurfaceStop::Item(collection.offset() as usize + local))
        }),
        StopKey::Inert(index) | StopKey::Pending(index) => Some(SurfaceStop::Item(*index)),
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
            if index >= collection.total() as usize {
                return None;
            }
            Some(match gadget_view::held(collection, index) {
                Some(slot) => match slot.item() {
                    Some(item) => StopKey::Item(item.key().to_owned()),
                    None => StopKey::Inert(index),
                },
                None => StopKey::Pending(index),
            })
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
        // The model crate may grow slots; the host is built with the one
        // it reads, so a slot here is one of the above.
        _ => unreachable!("the host knows every slot of the model crate it is built with"),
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
                destructive: action.destructive,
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
        StopKey::Inert(_) | StopKey::Pending(_) => None,
        StopKey::Empty => tree.collection().and_then(|collection| {
            let empty = collection.empty()?;
            let action = empty.action()?;
            Some((
                vec![Action {
                    slot: ActionSlot::Primary,
                    label: action.label.clone(),
                    destructive: action.destructive,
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
        StopKey::Inert(_) | StopKey::Pending(_) => None,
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
        StopKey::Inert(_) | StopKey::Pending(_) => None,
        StopKey::Empty => tree
            .collection()
            .and_then(|collection| collection.empty())
            .map(|empty| empty.fingerprint()),
    }
}

#[cfg(test)]
#[path = "view_stops_tests.rs"]
mod tests;
