// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The keyboard's state over the trees an owner draws one after another:
//! the stops of the tree on screen as the kit's walk yields them
//! (`torchsnap_ui_kit::stops`), the stop that takes the search field's
//! keys, and the selected member of every tabgroup and the selected row of
//! every list or grid.
//!
//! A selection lives under its stop's key path, which the walk computes
//! once per stop: the keys of the stop's keyed ancestors and its own, so
//! it survives a new tree that moves unkeyed nodes around the stop. Within the stop it
//! follows its member's key; when that key is gone it keeps its place,
//! clamped to the members left. The moves read the last frame's layout
//! from a [`FrameReport`]: where the members of a group stand, how many
//! columns a grid has and how many rows are in view.
//!
//! While the tree shows an overlay, Tab and the field's keys reach only
//! the overlay's stops. The stops behind it stay known, hidden: they keep
//! their selections through the trees the overlay shows in, so the view is
//! where it was once the overlay goes.
//!
//! Every tabgroup, list and grid has a reveal generation, which the
//! renderer scrolls the selection into view on (`TreeOwner::reveal`). It
//! changes when the selection moves by key: an arrow or page key, a
//! `select` effect, a restored item, a reset, and a new tree whose rows
//! moved the selected key to another place. The pointer selects without
//! changing it, so pointing at a row the edge cuts scrolls nothing.
//!
//! What an owner reads each frame, the selected members and rows and the
//! reveal generations, is built once after each change and handed out
//! shared. The walk also tells what the search field scrolls and whether the
//! tree shows an overlay, so nothing walks the tree a second time.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::SharedString;
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::path;
use torchsnap_ui_kit::stops::{Collection, Group, Stop, Stops};

use super::report::FrameReport;
use super::stops::{
    Arrow, Arrows, Documents, active_stop, collection_arrows, count_links, group_arrows,
    index_neighbour, neighbour,
};

/// The selected member of a tabgroup or lone actionable.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Member {
    key: String,
    position: usize,
}

/// The selected row or cell of a list or grid.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    /// In the whole collection.
    index: u32,
    /// The row's key, once a tree held the row.
    key: Option<String>,
}

/// What a stop has selected, for the owner to act on and to tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    /// The key path of the stop, which the owner remembers it by.
    pub stop_key_path: String,
    /// The path of the selected actionable, or of the list's or grid's
    /// row, as the renderer names it.
    pub path: SharedString,
    /// The selected actionable's key; `None` for a row the tree does not
    /// hold yet.
    pub key: Option<String>,
}

/// What the owner of a frame reads of the selections of every stop, which
/// stays the same until a selection or a reveal changes. Each part is
/// shared, so a frame that changes nothing hands out the same maps.
#[derive(Debug, Clone)]
struct Snapshot {
    members: Rc<HashSet<SharedString>>,
    rows: Rc<HashMap<SharedString, u32>>,
    reveals: Rc<HashMap<SharedString, u64>>,
}

/// The keyboard's state for the trees of one owner, drawn under one root
/// segment.
#[derive(Debug, Clone)]
pub struct Keyboard {
    root: SharedString,
    /// The walk of the tree on screen: the stops Tab reaches and, while
    /// the tree shows an overlay, the hidden ones behind it.
    walked: Stops,
    active: Option<usize>,
    groups: HashMap<String, Member>,
    rows: HashMap<String, Row>,
    /// The reveal generation of every group and collection, by the stop's
    /// key path.
    reveals: HashMap<String, u64>,
    /// The last generation handed out; each reveal takes the next, so a
    /// generation never comes back.
    last_reveal: u64,
    /// The maps the owner reads each frame, built when first asked after
    /// a change.
    snapshot: RefCell<Option<Snapshot>>,
}

impl Keyboard {
    pub fn new(root: impl Into<SharedString>) -> Self {
        Self {
            root: root.into(),
            walked: Stops::default(),
            active: None,
            groups: HashMap::new(),
            rows: HashMap::new(),
            reveals: HashMap::new(),
            last_reveal: 0,
            snapshot: RefCell::new(None),
        }
    }

    /// Takes up `tree`, a new tree on screen: its stops, and in each stop
    /// the member selected before, by key, else at its old place. A stop
    /// new to the keyboard, and with `reset` every stop, as after a query
    /// changed what the view lists, starts on its first member instead, or
    /// on the tabgroup's `initial` one. A new stop, a reset and a selected
    /// key found at another place reveal the selection.
    pub fn settle<A>(&mut self, tree: &Primitive<A>, documents: Documents<'_>, reset: bool) {
        let links = |path: &str, source: &torchsnap_ui_kit::text::Block| {
            documents(path, source).map_or(0, |document| count_links(&document.blocks))
        };
        self.walked = Stops::counting_links(tree, &self.root, &links);
        self.active = active_stop(self.walked.reachable());
        let mut groups = HashMap::new();
        let mut rows = HashMap::new();
        let mut revealed = Vec::new();
        let mut kept = HashMap::new();
        for stop in self.all_stops() {
            match stop {
                Stop::Group(group) => {
                    let before = (!reset).then(|| self.groups.get(&group.key_path)).flatten();
                    let member = settle_group(group, before);
                    let moved = before.zip(member.as_ref()).is_some_and(|(before, member)| {
                        before.key == member.key && before.position != member.position
                    });
                    self.keep_or_reveal(
                        &group.key_path,
                        before.is_some() && !moved,
                        &mut kept,
                        &mut revealed,
                    );
                    if let Some(member) = member {
                        groups.insert(group.key_path.clone(), member);
                    }
                }
                Stop::Collection(collection) => {
                    let before = (!reset)
                        .then(|| self.rows.get(&collection.key_path))
                        .flatten();
                    let row = settle_rows(collection, before);
                    let moved = before.zip(row.as_ref()).is_some_and(|(before, row)| {
                        before.key.is_some() && before.key == row.key && before.index != row.index
                    });
                    self.keep_or_reveal(
                        &collection.key_path,
                        before.is_some() && !moved,
                        &mut kept,
                        &mut revealed,
                    );
                    if let Some(row) = row {
                        rows.insert(collection.key_path.clone(), row);
                    }
                }
                Stop::Scroller { .. } | Stop::Markdown { .. } => {}
            }
        }
        self.groups = groups;
        self.rows = rows;
        self.reveals = kept;
        for key_path in revealed {
            self.reveal(key_path);
        }
        self.changed();
    }

    /// Keeps the generation of the stop at `key_path` in `kept` when
    /// `keep` and it has one, and else lists it in `revealed`.
    fn keep_or_reveal(
        &self,
        key_path: &str,
        keep: bool,
        kept: &mut HashMap<String, u64>,
        revealed: &mut Vec<String>,
    ) {
        match self.reveals.get(key_path).filter(|_| keep) {
            Some(&generation) => {
                kept.insert(key_path.to_owned(), generation);
            }
            None => revealed.push(key_path.to_owned()),
        }
    }

    /// Gives the stop at `key_path` the next reveal generation.
    fn reveal(&mut self, key_path: impl Into<String>) {
        self.last_reveal += 1;
        self.reveals.insert(key_path.into(), self.last_reveal);
        self.changed();
    }

    /// Drops the maps the owner reads, which a change of a selection or a
    /// reveal makes stale.
    fn changed(&self) {
        self.snapshot.borrow_mut().take();
    }

    /// Every stop of the tree on screen: the ones Tab reaches, then the
    /// hidden ones behind an overlay. A stop's index in this order is the
    /// `stop` the methods below take.
    fn all_stops(&self) -> impl Iterator<Item = &Stop> {
        self.walked
            .reachable()
            .iter()
            .chain(self.walked.behind_overlay())
    }

    fn stop(&self, stop: usize) -> Option<&Stop> {
        self.all_stops().nth(stop)
    }

    /// The stops of the tree on screen that Tab reaches, in tree order:
    /// while it shows an overlay, the overlay's. A markdown is one stop
    /// that stands for its links, `links` of them, each a stop of its own
    /// in the Tab order.
    pub fn stops(&self) -> &[Stop] {
        self.walked.reachable()
    }

    /// The stop that takes the search field's keys.
    pub fn active(&self) -> Option<usize> {
        self.active
    }

    /// The stop at `path` that Tab reaches.
    pub fn stop_at(&self, path: &str) -> Option<usize> {
        self.stops().iter().position(|stop| stop.path() == path)
    }

    /// The path of what Ctrl+D and Ctrl+U scroll from the search field:
    /// the scrolling `div` marked `scrolled_by_search_field`, such as a detail
    /// pane, which the host lets a tree have one of, or without one the
    /// first list of lines to read (`reading`), such as unwrapped code.
    /// While the tree shows an overlay, only what stands inside it counts.
    pub fn scrolled_by_search_field(&self) -> Option<&str> {
        self.walked.scrolled_by_search_field.as_deref()
    }

    /// While the tree shows an overlay, what the stop behind it that takes
    /// the field's keys once the overlay goes has selected; `None` without
    /// an overlay.
    pub fn behind_overlay(&self) -> Option<Current> {
        let behind = active_stop(self.walked.behind_overlay())?;
        self.current(self.walked.reachable().len() + behind)
    }

    /// Whether the tree on screen shows an overlay.
    pub fn overlay_shows(&self) -> bool {
        self.walked.overlay.is_some()
    }

    /// What stop `stop` has selected: a group's member or a list's row.
    /// The stops past [`Keyboard::stops`] are the hidden ones behind an
    /// overlay.
    pub fn current(&self, stop: usize) -> Option<Current> {
        match self.stop(stop)? {
            Stop::Group(group) => {
                let member = self.groups.get(&group.key_path)?;
                Some(Current {
                    path: group.members.get(member.position)?.path.clone().into(),
                    key: Some(member.key.clone()),
                    stop_key_path: group.key_path.clone(),
                })
            }
            Stop::Collection(collection) => {
                let row = self.rows.get(&collection.key_path)?;
                let key = collection.key_at(row.index);
                Some(Current {
                    path: path::child(&collection.path, key, row.index as usize).into(),
                    key: key.map(str::to_owned),
                    stop_key_path: collection.key_path.clone(),
                })
            }
            Stop::Scroller { .. } | Stop::Markdown { .. } => None,
        }
    }

    /// The key selected in the list or grid at `key_path`, also one hidden
    /// behind an overlay, such as the item an excerpt asked for centres on.
    pub fn selected_key_in(&self, key_path: &str) -> Option<String> {
        let stop = self.all_stops().position(|stop| match stop {
            Stop::Collection(collection) => collection.key_path == key_path,
            _ => false,
        })?;
        self.current(stop)?.key
    }

    /// The paths of the selected members of every group, the hidden ones
    /// too, which draw selected.
    pub fn selected_members(&self) -> Rc<HashSet<SharedString>> {
        self.snapshot().members
    }

    /// The selected row of every list and grid, the hidden ones too, by
    /// the collection's path.
    pub fn selected_rows(&self) -> Rc<HashMap<SharedString, u32>> {
        self.snapshot().rows
    }

    /// The reveal generation of every tabgroup, list and grid, the hidden
    /// ones too, by the stop's path: see [`super::TreeOwner::reveal`].
    pub fn reveals(&self) -> Rc<HashMap<SharedString, u64>> {
        self.snapshot().reveals
    }

    /// The maps the owner reads, built once after each change.
    fn snapshot(&self) -> Snapshot {
        if let Some(snapshot) = &*self.snapshot.borrow() {
            return snapshot.clone();
        }
        let members = self
            .all_stops()
            .enumerate()
            .filter(|(_, stop)| matches!(stop, Stop::Group(_)))
            .filter_map(|(index, _)| self.current(index).map(|current| current.path))
            .collect();
        let rows = self
            .all_stops()
            .filter_map(|stop| match stop {
                Stop::Collection(collection) => {
                    let row = self.rows.get(&collection.key_path)?;
                    Some((collection.path.clone().into(), row.index))
                }
                _ => None,
            })
            .collect();
        let reveals = self
            .all_stops()
            .filter_map(|stop| match stop {
                Stop::Group(Group { path, key_path, .. })
                | Stop::Collection(Collection { path, key_path, .. }) => {
                    let generation = self.reveals.get(key_path)?;
                    Some((path.clone().into(), *generation))
                }
                Stop::Scroller { .. } | Stop::Markdown { .. } => None,
            })
            .collect();
        let snapshot = Snapshot {
            members: Rc::new(members),
            rows: Rc::new(rows),
            reveals: Rc::new(reveals),
        };
        *self.snapshot.borrow_mut() = Some(snapshot.clone());
        snapshot
    }

    /// The arrows stop `stop` takes, by the last frame's layout.
    pub fn takes(&self, stop: usize, report: &FrameReport) -> Arrows {
        match self.stop(stop) {
            Some(Stop::Group(group)) => report
                .bounds_of(group.members.iter().map(|member| member.path.as_str()))
                .map_or_else(Arrows::default, |bounds| group_arrows(&bounds)),
            Some(Stop::Collection(collection)) => {
                let columns = report
                    .collection(&collection.path)
                    .map_or(1, |frame| frame.columns);
                collection_arrows(collection.grid, columns as usize)
            }
            _ => Arrows::default(),
        }
    }

    /// Moves the selection of stop `stop` one step along `arrow`. Returns
    /// whether it moved.
    pub fn move_in(&mut self, stop: usize, arrow: Arrow, report: &FrameReport) -> bool {
        match self.stop(stop) {
            Some(Stop::Group(group)) => {
                let Some(from) = self
                    .groups
                    .get(&group.key_path)
                    .map(|member| member.position)
                else {
                    return false;
                };
                // A member that was not laid out, such as one scrolled out
                // of a list's excerpt, leaves the selection where it is.
                let Some(bounds) =
                    report.bounds_of(group.members.iter().map(|member| member.path.as_str()))
                else {
                    return false;
                };
                let Some(to) = neighbour(&bounds, from, arrow) else {
                    return false;
                };
                let (key_path, key) = (group.key_path.clone(), group.members[to].key.clone());
                self.select_member_by_key(&key_path, to, &key)
            }
            Some(Stop::Collection(collection)) => {
                let columns = report
                    .collection(&collection.path)
                    .map_or(1, |frame| frame.columns);
                let key_path = collection.key_path.clone();
                self.step_rows(stop, &key_path, |index, total| {
                    index_neighbour(index as usize, total as usize, columns as usize, arrow)
                        .map(|to| to as u32)
                })
            }
            _ => false,
        }
    }

    /// Moves the selection of stop `stop` by a page: a list or grid by the
    /// rows in view, a group to its last or first member. Returns whether
    /// it moved.
    pub fn page(&mut self, stop: usize, down: bool, report: &FrameReport) -> bool {
        match self.stop(stop) {
            Some(Stop::Group(group)) => {
                let to = if down {
                    group.members.len().saturating_sub(1)
                } else {
                    0
                };
                let (key_path, key) = (group.key_path.clone(), group.members[to].key.clone());
                self.select_member_by_key(&key_path, to, &key)
            }
            Some(Stop::Collection(collection)) => {
                let frame = report.collection(&collection.path);
                let columns = frame.as_ref().map_or(1, |frame| frame.columns.max(1));
                let visible = frame.map_or(0, |frame| frame.visible.len() as u32);
                // A page is the rows in view, in whole rows of the grid, and
                // at least one row.
                let page = (visible / columns).max(1) * columns;
                let key_path = collection.key_path.clone();
                self.step_rows(stop, &key_path, |index, total| {
                    Some(if down {
                        index.saturating_add(page).min(total.saturating_sub(1))
                    } else {
                        index.saturating_sub(page)
                    })
                })
            }
            _ => false,
        }
    }

    /// Selects the member or row keyed `key` in the stop at the key path
    /// `in_stop`, or without one in the first stop in tree order that holds
    /// it, as a `select` effect asks, or an owner restores the item it
    /// remembered for a view it opens again. The active stop stays. Returns
    /// whether a stop held the key.
    pub fn select_key(&mut self, in_stop: Option<&str>, key: &str) -> bool {
        let found = self.stops().iter().find_map(|stop| {
            if in_stop.is_some_and(|key_path| stop.key_path() != Some(key_path)) {
                return None;
            }
            match stop {
                Stop::Group(group) => {
                    let to = group.members.iter().position(|member| member.key == key)?;
                    Some(Found::Member(group.key_path.clone(), to))
                }
                Stop::Collection(collection) => {
                    let index = collection.index_of(key)?;
                    Some(Found::Row(collection.key_path.clone(), index))
                }
                Stop::Scroller { .. } | Stop::Markdown { .. } => None,
            }
        });
        let Some(found) = found else {
            return false;
        };
        match found {
            Found::Member(key_path, to) => {
                self.select_member(&key_path, to, key);
                self.reveal(key_path);
            }
            Found::Row(key_path, index) => {
                self.set_row(
                    key_path.clone(),
                    Row {
                        index,
                        key: Some(key.to_owned()),
                    },
                );
                self.reveal(key_path);
            }
        }
        true
    }

    /// Selects the actionable at `path`: a group's member, or a row or
    /// cell of a list or grid, by the path the renderer names it by, such
    /// as the one a click or the pointer reports. It reveals nothing: the
    /// pointer is on what it selects. Returns whether it moved the
    /// selection.
    pub fn select_path(&mut self, path: &str) -> bool {
        for stop in self.walked.reachable() {
            match stop {
                Stop::Group(group) => {
                    if let Some(to) = group.members.iter().position(|member| member.path == path) {
                        let (key_path, key) =
                            (group.key_path.clone(), group.members[to].key.clone());
                        return self.select_member(&key_path, to, &key);
                    }
                }
                Stop::Collection(collection) => {
                    // A row's path is the collection's and one segment more:
                    // its key, or its index in the whole collection.
                    let Some(segment) = path
                        .strip_prefix(collection.path.as_str())
                        .and_then(|rest| rest.strip_prefix('/'))
                        .filter(|segment| !segment.contains('/'))
                    else {
                        continue;
                    };
                    let index = match segment.strip_prefix('#') {
                        Some(index) => index.parse().ok(),
                        None => (0..collection.row_keys.len()).find_map(|at| {
                            let key = collection.row_keys[at].as_deref()?;
                            let at = u32::try_from(at).ok()?;
                            (path::segment(key) == segment).then_some(collection.offset + at)
                        }),
                    };
                    let Some(index) = index.filter(|&index| index < collection.total) else {
                        continue;
                    };
                    let key_path = collection.key_path.clone();
                    let row = Row {
                        index,
                        key: collection.key_at(index).map(str::to_owned),
                    };
                    let moved = self.rows.get(&key_path) != Some(&row);
                    self.set_row(key_path, row);
                    return moved;
                }
                Stop::Scroller { .. } | Stop::Markdown { .. } => {}
            }
        }
        false
    }

    /// Selects member `to` as a key does, which reveals it when it moved.
    fn select_member_by_key(&mut self, key_path: &str, to: usize, key: &str) -> bool {
        let moved = self.select_member(key_path, to, key);
        if moved {
            self.reveal(key_path);
        }
        moved
    }

    /// Selects member `to`, which is keyed `key`.
    fn select_member(&mut self, key_path: &str, to: usize, key: &str) -> bool {
        let member = Member {
            key: key.to_owned(),
            position: to,
        };
        let moved = self.groups.get(key_path) != Some(&member);
        self.groups.insert(key_path.to_owned(), member);
        self.changed();
        moved
    }

    fn set_row(&mut self, key_path: String, row: Row) {
        self.rows.insert(key_path, row);
        self.changed();
    }

    /// Moves the row of the collection at stop `stop`, under `key_path`, to
    /// where `step` takes it from its index in the `total`, as a key does,
    /// which reveals it.
    fn step_rows(
        &mut self,
        stop: usize,
        key_path: &str,
        step: impl Fn(u32, u32) -> Option<u32>,
    ) -> bool {
        let Some(Stop::Collection(collection)) = self.stop(stop) else {
            return false;
        };
        let Some(from) = self.rows.get(key_path).map(|row| row.index) else {
            return false;
        };
        let Some(to) = step(from, collection.total).filter(|&to| to != from) else {
            return false;
        };
        let key = collection.key_at(to).map(str::to_owned);
        self.set_row(key_path.to_owned(), Row { index: to, key });
        self.reveal(key_path);
        true
    }
}

/// What `select_key` found: a member of a group, or a row of a collection,
/// under the stop's key path.
enum Found {
    Member(String, usize),
    Row(String, u32),
}

/// The member of `group` that stays selected in a new tree: the one with
/// the key `before` had, else its place clamped to the members left, and
/// for a group new to the keyboard its `initial` member or the first.
fn settle_group(group: &Group, before: Option<&Member>) -> Option<Member> {
    let position_of = |key: &str| group.members.iter().position(|member| member.key == key);
    let last = group.members.len().checked_sub(1)?;
    let position = match before {
        Some(member) => position_of(&member.key).unwrap_or(member.position.min(last)),
        // The host check refuses an `initial` that names no member; a
        // tree drawn unchecked starts on the first one then.
        None => group.initial.as_deref().and_then(position_of).unwrap_or(0),
    };
    Some(Member {
        key: group.members[position].key.clone(),
        position,
    })
}

/// The row of `collection` that stays selected in a new tree, as
/// `settle_group` does for a member.
fn settle_rows(collection: &Collection, before: Option<&Row>) -> Option<Row> {
    let last = collection.total.checked_sub(1)?;
    let index = match before {
        Some(row) => row
            .key
            .as_deref()
            .and_then(|key| collection.index_of(key))
            .unwrap_or(row.index.min(last)),
        None => 0,
    };
    Some(Row {
        index,
        key: collection.key_at(index).map(str::to_owned),
    })
}

#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod tests;
