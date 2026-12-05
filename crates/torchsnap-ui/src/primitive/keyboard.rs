// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The keyboard's state over the trees an owner draws one after another:
//! the tab stops of the tree on screen, the stop that takes the search
//! field's keys, and the selected member of every tabgroup and the
//! selected row of every list or grid.
//!
//! A selection lives under its stop's key path (see [`stops::key_path_of`]),
//! the keys of the stop's keyed ancestors and its own, so it survives a new
//! tree that moves unkeyed nodes around the stop. Within the stop it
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

use std::collections::{HashMap, HashSet};

use gpui::SharedString;
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::path::{self, key_of};
use torchsnap_ui_kit::stops::{Stop, Stops};

use super::report::FrameReport;
use super::stops::{
    self, Arrow, Arrows, Documents, TabStop, active_stop, collection_arrows, group_arrows,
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

/// A list or grid of the tree on screen.
#[derive(Debug, Clone, Default)]
struct Collection {
    total: u32,
    offset: u32,
    /// The keys of the rows the tree holds, from `offset` on.
    keys: Vec<Option<String>>,
}

impl Collection {
    fn key_at(&self, index: u32) -> Option<&str> {
        let at = index.checked_sub(self.offset)? as usize;
        self.keys.get(at)?.as_deref()
    }

    fn index_of(&self, key: &str) -> Option<u32> {
        let at = self
            .keys
            .iter()
            .position(|row| row.as_deref() == Some(key))?;
        Some(self.offset + u32::try_from(at).ok()?)
    }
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

/// The keyboard's state for the trees of one owner, drawn under one root
/// segment.
#[derive(Debug, Clone)]
pub struct Keyboard {
    root: SharedString,
    /// The stops of the tree on screen: first the ones Tab reaches, then,
    /// while the tree shows an overlay, the hidden ones behind it.
    stops: Vec<TabStop>,
    /// How many of `stops` Tab reaches.
    reachable: usize,
    /// Whether the tree on screen shows an overlay.
    overlay: bool,
    active: Option<usize>,
    groups: HashMap<String, Member>,
    rows: HashMap<String, Row>,
    /// The key of each member of the stops on screen, by path.
    keys: HashMap<SharedString, String>,
    collections: HashMap<SharedString, Collection>,
    /// The reveal generation of every group and collection, by the stop's
    /// key path.
    reveals: HashMap<String, u64>,
    /// The last generation handed out; each reveal takes the next, so a
    /// generation never comes back.
    last_reveal: u64,
}

impl Keyboard {
    pub fn new(root: impl Into<SharedString>) -> Self {
        Self {
            root: root.into(),
            stops: Vec::new(),
            reachable: 0,
            overlay: false,
            active: None,
            groups: HashMap::new(),
            rows: HashMap::new(),
            keys: HashMap::new(),
            collections: HashMap::new(),
            reveals: HashMap::new(),
            last_reveal: 0,
        }
    }

    /// Takes up `tree`, a new tree on screen: its stops, and in each stop
    /// the member selected before, by key, else at its old place. A stop
    /// new to the keyboard, and with `reset` every stop, as after a query
    /// changed what the view lists, starts on its first member instead, or
    /// on the tabgroup's `initial` one. A new stop, a reset and a selected
    /// key found at another place reveal the selection.
    pub fn settle<A>(&mut self, tree: &Primitive<A>, documents: Documents<'_>, reset: bool) {
        let walked = Stops::of(tree, &self.root);
        self.stops = stops::tab_stops_of(walked.reachable(), documents);
        self.reachable = self.stops.len();
        self.overlay = walked.overlay.is_some();
        self.active = active_stop(&self.stops);
        self.stops
            .extend(stops::tab_stops_of(walked.behind_overlay(), documents));
        self.keys.clear();
        self.collections.clear();
        for stop in walked.reachable().iter().chain(walked.behind_overlay()) {
            match stop {
                Stop::Group(group) => {
                    for member in &group.members {
                        self.keys
                            .insert(member.path.clone().into(), member.key.to_owned());
                    }
                }
                Stop::Collection(walked) => {
                    self.collections.insert(
                        walked.path.clone().into(),
                        collection(walked.total, walked.offset, walked.items),
                    );
                }
                Stop::Scroller { .. } | Stop::Markdown { .. } => {}
            }
        }
        let mut groups = HashMap::new();
        let mut rows = HashMap::new();
        let mut revealed = Vec::new();
        let mut kept = HashMap::new();
        for stop in &self.stops {
            match stop {
                TabStop::Group {
                    path,
                    members,
                    initial,
                    ..
                } => {
                    let key_path = stops::key_path_of(path, &self.root);
                    let before = (!reset).then(|| self.groups.get(&key_path)).flatten();
                    let member = self.settle_group(members, before, initial.as_deref());
                    let moved = before.zip(member.as_ref()).is_some_and(|(before, member)| {
                        before.key == member.key && before.position != member.position
                    });
                    self.keep_or_reveal(
                        key_path.clone(),
                        before.is_some() && !moved,
                        &mut kept,
                        &mut revealed,
                    );
                    if let Some(member) = member {
                        groups.insert(key_path, member);
                    }
                }
                TabStop::Collection { path, .. } => {
                    let key_path = stops::key_path_of(path, &self.root);
                    let before = (!reset).then(|| self.rows.get(&key_path)).flatten();
                    let row = self.settle_rows(path, before);
                    let moved = before.zip(row.as_ref()).is_some_and(|(before, row)| {
                        before.key.is_some() && before.key == row.key && before.index != row.index
                    });
                    self.keep_or_reveal(
                        key_path.clone(),
                        before.is_some() && !moved,
                        &mut kept,
                        &mut revealed,
                    );
                    if let Some(row) = row {
                        rows.insert(key_path, row);
                    }
                }
                TabStop::Scroller { .. } | TabStop::Link { .. } => {}
            }
        }
        self.groups = groups;
        self.rows = rows;
        self.reveals = kept;
        for key_path in revealed {
            self.reveal(key_path);
        }
    }

    /// Keeps the generation of the stop at `key_path` in `kept` when
    /// `keep` and it has one, and else lists it in `revealed`.
    fn keep_or_reveal(
        &self,
        key_path: String,
        keep: bool,
        kept: &mut HashMap<String, u64>,
        revealed: &mut Vec<String>,
    ) {
        match self.reveals.get(&key_path).filter(|_| keep) {
            Some(&generation) => {
                kept.insert(key_path, generation);
            }
            None => revealed.push(key_path),
        }
    }

    /// Gives the stop at `key_path` the next reveal generation.
    fn reveal(&mut self, key_path: impl Into<String>) {
        self.last_reveal += 1;
        self.reveals.insert(key_path.into(), self.last_reveal);
    }

    fn settle_group(
        &self,
        members: &[SharedString],
        before: Option<&Member>,
        initial: Option<&str>,
    ) -> Option<Member> {
        let key = |position: usize| self.keys.get(&members[position]).cloned();
        let position_of = |key: &str| {
            members
                .iter()
                .position(|path| self.keys.get(path).map(String::as_str) == Some(key))
        };
        let last = members.len().checked_sub(1)?;
        let position = match before {
            Some(member) => position_of(&member.key).unwrap_or(member.position.min(last)),
            // The host check refuses an `initial` that names no member; a
            // tree drawn unchecked starts on the first one then.
            None => initial.and_then(position_of).unwrap_or(0),
        };
        Some(Member {
            key: key(position)?,
            position,
        })
    }

    fn settle_rows(&self, path: &SharedString, before: Option<&Row>) -> Option<Row> {
        let collection = self.collections.get(path)?;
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

    /// The tab stops of the tree on screen that Tab reaches, in tree order:
    /// while it shows an overlay, the overlay's.
    pub fn stops(&self) -> &[TabStop] {
        &self.stops[..self.reachable]
    }

    /// The stop that takes the search field's keys.
    pub fn active(&self) -> Option<usize> {
        self.active
    }

    /// The stop at `path` that Tab reaches.
    pub fn stop_at(&self, path: &str) -> Option<usize> {
        self.stops().iter().position(|stop| stop_path(stop) == path)
    }

    /// While the tree shows an overlay, what the stop behind it that takes
    /// the field's keys once the overlay goes has selected; `None` without
    /// an overlay.
    pub fn behind_overlay(&self) -> Option<Current> {
        if !self.overlay {
            return None;
        }
        let behind = active_stop(&self.stops[self.reachable..])?;
        self.current(self.reachable + behind)
    }

    /// Whether the tree on screen shows an overlay.
    pub fn overlay_shows(&self) -> bool {
        self.overlay
    }

    /// What stop `stop` has selected: a group's member or a list's row.
    /// The stops past [`Keyboard::stops`] are the hidden ones behind an
    /// overlay.
    pub fn current(&self, stop: usize) -> Option<Current> {
        match self.stops.get(stop)? {
            TabStop::Group { path, members, .. } => {
                let stop_key_path = stops::key_path_of(path, &self.root);
                let member = self.groups.get(&stop_key_path)?;
                Some(Current {
                    path: members.get(member.position)?.clone(),
                    key: Some(member.key.clone()),
                    stop_key_path,
                })
            }
            TabStop::Collection { path, .. } => {
                let stop_key_path = stops::key_path_of(path, &self.root);
                let row = self.rows.get(&stop_key_path)?;
                let collection = self.collections.get(path)?;
                let key = collection.key_at(row.index);
                Some(Current {
                    path: path::child(path, key, row.index as usize).into(),
                    key: key.map(str::to_owned),
                    stop_key_path,
                })
            }
            TabStop::Scroller { .. } | TabStop::Link { .. } => None,
        }
    }

    /// The key selected in the list or grid at `key_path`, also one hidden
    /// behind an overlay, such as the item an excerpt asked for centres on.
    pub fn selected_key_in(&self, key_path: &str) -> Option<String> {
        let stop = self.stops.iter().position(|stop| match stop {
            TabStop::Collection { path, .. } => stops::key_path_of(path, &self.root) == key_path,
            _ => false,
        })?;
        self.current(stop)?.key
    }

    /// The paths of the selected members of every group, the hidden ones
    /// too, which draw selected.
    pub fn selected_members(&self) -> HashSet<SharedString> {
        (0..self.stops.len())
            .filter(|&stop| matches!(self.stops[stop], TabStop::Group { .. }))
            .filter_map(|stop| self.current(stop).map(|current| current.path))
            .collect()
    }

    /// The selected row of every list and grid, the hidden ones too, by
    /// the collection's path.
    pub fn selected_rows(&self) -> HashMap<SharedString, u32> {
        self.stops
            .iter()
            .filter_map(|stop| match stop {
                TabStop::Collection { path, .. } => {
                    let row = self.rows.get(&stops::key_path_of(path, &self.root))?;
                    Some((path.clone(), row.index))
                }
                _ => None,
            })
            .collect()
    }

    /// The reveal generation of every tabgroup, list and grid, the hidden
    /// ones too, by the stop's path: see [`super::TreeOwner::reveal`].
    pub fn reveals(&self) -> HashMap<SharedString, u64> {
        self.stops
            .iter()
            .filter_map(|stop| match stop {
                TabStop::Group { path, .. } | TabStop::Collection { path, .. } => {
                    let generation = self.reveals.get(&stops::key_path_of(path, &self.root))?;
                    Some((path.clone(), *generation))
                }
                TabStop::Scroller { .. } | TabStop::Link { .. } => None,
            })
            .collect()
    }

    /// The arrows stop `stop` takes, by the last frame's layout.
    pub fn takes(&self, stop: usize, report: &FrameReport) -> Arrows {
        match self.stops.get(stop) {
            Some(TabStop::Group { members, .. }) => report
                .bounds_of(members)
                .map_or_else(Arrows::default, |bounds| group_arrows(&bounds)),
            Some(TabStop::Collection { path, grid, .. }) => {
                let columns = report.collection(path).map_or(1, |frame| frame.columns);
                collection_arrows(*grid, columns as usize)
            }
            _ => Arrows::default(),
        }
    }

    /// Moves the selection of stop `stop` one step along `arrow`. Returns
    /// whether it moved.
    pub fn move_in(&mut self, stop: usize, arrow: Arrow, report: &FrameReport) -> bool {
        match self.stops.get(stop).cloned() {
            Some(TabStop::Group { path, members, .. }) => {
                let key_path = stops::key_path_of(&path, &self.root);
                let Some(from) = self.groups.get(&key_path).map(|member| member.position) else {
                    return false;
                };
                // A member that was not laid out, such as one scrolled out
                // of a list's excerpt, leaves the selection where it is.
                let Some(bounds) = report.bounds_of(&members) else {
                    return false;
                };
                let Some(to) = neighbour(&bounds, from, arrow) else {
                    return false;
                };
                self.select_member_by_key(&key_path, &members, to)
            }
            Some(TabStop::Collection { path, .. }) => {
                let columns = report.collection(&path).map_or(1, |frame| frame.columns);
                self.step_rows(&path, |index, total| {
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
        match self.stops.get(stop).cloned() {
            Some(TabStop::Group { path, members, .. }) => {
                let key_path = stops::key_path_of(&path, &self.root);
                let to = if down {
                    members.len().saturating_sub(1)
                } else {
                    0
                };
                self.select_member_by_key(&key_path, &members, to)
            }
            Some(TabStop::Collection { path, .. }) => {
                let frame = report.collection(&path);
                let columns = frame.as_ref().map_or(1, |frame| frame.columns.max(1));
                let visible = frame.map_or(0, |frame| frame.visible.len() as u32);
                // A page is the rows in view, in whole rows of the grid, and
                // at least one row.
                let page = (visible / columns).max(1) * columns;
                self.step_rows(&path, |index, total| {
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
    /// it, as a `select` effect asks. The active stop stays. Returns whether
    /// a stop held the key.
    pub fn select_key(&mut self, in_stop: Option<&str>, key: &str) -> bool {
        for stop in self.stops().to_vec() {
            let named = |path: &str| {
                in_stop.is_none_or(|key_path| stops::key_path_of(path, &self.root) == key_path)
            };
            match stop {
                TabStop::Group { path, .. } | TabStop::Collection { path, .. } if !named(&path) => {
                }
                TabStop::Group { path, members, .. } => {
                    if let Some(to) = members
                        .iter()
                        .position(|member| self.keys.get(member).map(String::as_str) == Some(key))
                    {
                        let key_path = stops::key_path_of(&path, &self.root);
                        self.select_member(&key_path, &members, to);
                        self.reveal(key_path);
                        return true;
                    }
                }
                TabStop::Collection { path, .. } => {
                    let Some(index) = self
                        .collections
                        .get(&path)
                        .and_then(|collection| collection.index_of(key))
                    else {
                        continue;
                    };
                    let key_path = stops::key_path_of(&path, &self.root);
                    self.rows.insert(
                        key_path.clone(),
                        Row {
                            index,
                            key: Some(key.to_owned()),
                        },
                    );
                    self.reveal(key_path);
                    return true;
                }
                TabStop::Scroller { .. } | TabStop::Link { .. } => {}
            }
        }
        false
    }

    /// Selects the actionable at `path`: a group's member, or a row or
    /// cell of a list or grid, by the path the renderer names it by, such
    /// as the one a click or the pointer reports. It reveals nothing: the
    /// pointer is on what it selects. Returns whether it moved the
    /// selection.
    pub fn select_path(&mut self, path: &str) -> bool {
        for stop in self.stops().to_vec() {
            match stop {
                TabStop::Group {
                    path: stop_path,
                    members,
                    ..
                } => {
                    if let Some(to) = members.iter().position(|member| member.as_ref() == path) {
                        let key_path = stops::key_path_of(&stop_path, &self.root);
                        return self.select_member(&key_path, &members, to);
                    }
                }
                TabStop::Collection {
                    path: stop_path, ..
                } => {
                    // A row's path is the collection's and one segment more:
                    // its key, or its index in the whole collection.
                    let Some(segment) = path
                        .strip_prefix(stop_path.as_ref())
                        .and_then(|rest| rest.strip_prefix('/'))
                        .filter(|segment| !segment.contains('/'))
                    else {
                        continue;
                    };
                    let Some(collection) = self.collections.get(&stop_path) else {
                        continue;
                    };
                    let index = match segment.strip_prefix('#') {
                        Some(index) => index.parse().ok(),
                        None => (0..collection.keys.len()).find_map(|at| {
                            let key = collection.keys[at].as_deref()?;
                            let at = u32::try_from(at).ok()?;
                            (path::segment(key) == segment).then_some(collection.offset + at)
                        }),
                    };
                    let Some(index) = index.filter(|&index| index < collection.total) else {
                        continue;
                    };
                    let key_path = stops::key_path_of(&stop_path, &self.root);
                    let row = Row {
                        index,
                        key: collection.key_at(index).map(str::to_owned),
                    };
                    let moved = self.rows.get(&key_path) != Some(&row);
                    self.rows.insert(key_path, row);
                    return moved;
                }
                TabStop::Scroller { .. } | TabStop::Link { .. } => {}
            }
        }
        false
    }

    /// Selects `key` in the stop at `key_path`, such as the item an owner
    /// remembered for a view it opens again. Returns whether the stop held
    /// the key.
    pub fn restore(&mut self, key_path: &str, key: &str) -> bool {
        let Some(stop) = self
            .stops()
            .iter()
            .position(|stop| stops::key_path_of(stop_path(stop), &self.root) == key_path)
        else {
            return false;
        };
        match self.stops[stop].clone() {
            TabStop::Group { members, .. } => {
                let Some(to) = members
                    .iter()
                    .position(|member| self.keys.get(member).map(String::as_str) == Some(key))
                else {
                    return false;
                };
                self.select_member(key_path, &members, to);
                self.reveal(key_path);
                true
            }
            TabStop::Collection { path, .. } => {
                let Some(index) = self
                    .collections
                    .get(&path)
                    .and_then(|collection| collection.index_of(key))
                else {
                    return false;
                };
                self.rows.insert(
                    key_path.to_owned(),
                    Row {
                        index,
                        key: Some(key.to_owned()),
                    },
                );
                self.reveal(key_path);
                true
            }
            TabStop::Scroller { .. } | TabStop::Link { .. } => false,
        }
    }

    /// Selects member `to` as a key does, which reveals it when it moved.
    fn select_member_by_key(
        &mut self,
        key_path: &str,
        members: &[SharedString],
        to: usize,
    ) -> bool {
        let moved = self.select_member(key_path, members, to);
        if moved {
            self.reveal(key_path);
        }
        moved
    }

    fn select_member(&mut self, key_path: &str, members: &[SharedString], to: usize) -> bool {
        let Some(key) = members
            .get(to)
            .and_then(|path| self.keys.get(path))
            .cloned()
        else {
            return false;
        };
        let member = Member { key, position: to };
        let moved = self.groups.get(key_path) != Some(&member);
        self.groups.insert(key_path.to_owned(), member);
        moved
    }

    /// Moves the row of the collection at `path` to where `step` takes it
    /// from its index in the `total`, as a key does, which reveals it.
    fn step_rows(&mut self, path: &SharedString, step: impl Fn(u32, u32) -> Option<u32>) -> bool {
        let key_path = stops::key_path_of(path, &self.root);
        let Some(collection) = self.collections.get(path) else {
            return false;
        };
        let Some(from) = self.rows.get(&key_path).map(|row| row.index) else {
            return false;
        };
        let Some(to) = step(from, collection.total).filter(|&to| to != from) else {
            return false;
        };
        let key = collection.key_at(to).map(str::to_owned);
        self.rows.insert(key_path.clone(), Row { index: to, key });
        self.reveal(key_path);
        true
    }
}

fn stop_path(stop: &TabStop) -> &str {
    match stop {
        TabStop::Group { path, .. }
        | TabStop::Collection { path, .. }
        | TabStop::Scroller { path }
        | TabStop::Link { path, .. } => path,
    }
}

/// A list or grid sent whole has no `total`; its rows are all of it.
fn collection<A>(total: Option<u32>, offset: u32, rows: &[Primitive<A>]) -> Collection {
    let sent = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    Collection {
        total: total.unwrap_or(sent),
        offset,
        keys: rows
            .iter()
            .map(|row| key_of(row).map(str::to_owned))
            .collect(),
    }
}

#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod tests;
