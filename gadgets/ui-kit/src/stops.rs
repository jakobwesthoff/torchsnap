// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The keyboard's structure of a tree, decided in one place: which nodes
//! are tab stops and in what order, which actionables a tabgroup holds,
//! which `div` the search field scrolls, and which placements the keyboard
//! cannot serve. As it knows where the actionables stand, it also refuses
//! a `div` with a `pressed` look outside every actionable, which nothing
//! presses. The host's check refuses a tree with what this walk
//! refuses, and the renderer builds its stops and hands out focus handles
//! by what it yields, so the two cannot disagree about a tree
//! (`docs/spec/gadget-ui.md`, "Tab stops").
//!
//! The walk goes down through `div`s, `animate`s, tabgroups and the
//! overlay. An actionable's child and the rows, cells and placeholder of a
//! list or grid are leaves: what stands there belongs to the actionable or
//! the collection, and nothing in a leaf is a stop. The walk still looks
//! into leaves, to refuse what only works as a stop there, and every
//! actionable but the one at the root of a row or cell. A disabled
//! actionable runs nothing, so it is no stop and no member of a group; the
//! rules a tree is refused by still count it, so a tree stays valid while
//! its buttons turn disabled.
//!
//! The renderer keeps the state of a tabgroup, a scrolling `div`, a list
//! and a grid (its selection, scroll offset and focus handle) under the
//! node's key path, so the walk refuses a second one under a key path
//! one of them already holds, across the whole tree, the overlay
//! included. A lone actionable keeps its focus under its full path and
//! stays out of the rule: two cards may each hold a button keyed `open`.
//!
//! Paths are the kit's ([`crate::path`]) below `root`, the start the
//! caller names: the empty start for the host, the renderer's root segment
//! for the renderer. Key paths leave `root` out, as the host names them.
//!
//! A stop owns what it holds, so the renderer's keyboard keeps the walk's
//! result as its list of stops: each stop carries its key path, the member
//! keys of a group and the row keys of a collection, which the keyboard
//! selects by.

use std::collections::HashSet;
use std::fmt;

use crate::path::{self, key_of};
use crate::primitives::TabgroupProps;
use crate::{Primitive, text};

// =========================================================
// What the walk yields
// =========================================================

/// The stops of a tree, what the search field scrolls, and the placements
/// the keyboard cannot serve.
#[derive(Debug, Clone)]
pub struct Stops {
    /// The stops outside the overlay, in tree order.
    pub stops: Vec<Stop>,
    /// The stops inside the overlay, when the tree shows one.
    pub overlay: Option<Vec<Stop>>,
    /// The path of what Ctrl+D and Ctrl+U scroll from the search field: the
    /// `div` marked `scrolled_by_search_field`, else the first list marked
    /// `reading`. While the tree shows an overlay, only what stands inside
    /// it counts: the scrim covers the rest.
    pub scrolled_by_search_field: Option<String>,
    /// The placements the keyboard cannot serve, in the order the walk
    /// met them; a tabgroup's own come after those inside it. A checked
    /// tree has none.
    pub refusals: Vec<Misplaced>,
}

/// One tab stop.
#[derive(Debug, Clone)]
pub enum Stop {
    /// A tabgroup, or a lone actionable outside one.
    Group(Group),
    /// A virtual list or grid, whose members are its rows or cells.
    Collection(Collection),
    /// A scrolling `div`, which the arrows scroll.
    Scroller { path: String, key_path: String },
    /// A markdown whose every link is a stop. The kit parses no markdown,
    /// so the caller counts the links ([`Stops::counting_links`]); a walk
    /// without a count finds none.
    Markdown { path: String, links: usize },
}

/// A tabgroup or a lone actionable.
#[derive(Debug, Clone)]
pub struct Group {
    pub path: String,
    /// The group's key path: the keys of its keyed ancestors and its own.
    pub key_path: String,
    /// The actionables that are not disabled, in tree order; a lone
    /// actionable is its own one. A group has at least one.
    pub members: Vec<Member>,
    /// Whether the stop is a tabgroup rather than a lone actionable.
    pub tabgroup: bool,
    /// The tabgroup is marked to take the search field's keys.
    pub active: bool,
    /// The key of the member the tabgroup starts on.
    pub initial: Option<String>,
}

/// An actionable that is a member of a group.
#[derive(Debug, Clone)]
pub struct Member {
    pub path: String,
    pub key: String,
}

/// A virtual list or grid with what the keyboard needs of its excerpt.
#[derive(Debug, Clone)]
pub struct Collection {
    pub path: String,
    /// The collection's key path: the keys of its keyed ancestors and its
    /// own.
    pub key_path: String,
    pub grid: bool,
    /// A list of lines to read, such as code, which is never the active
    /// stop.
    pub reading: bool,
    /// The list or grid is marked to take the search field's keys.
    pub active: bool,
    /// The rows or cells of the whole collection. A collection sent whole
    /// has no `total` of its own: its rows are all of it.
    pub total: u32,
    /// The index in the whole collection of the first of `row_keys`.
    pub offset: u32,
    /// The key of each row or cell the tree holds, from `offset` on.
    pub row_keys: Vec<Option<String>>,
}

impl Collection {
    /// The key of the row at `index` in the whole collection, when the
    /// tree holds that row and it has one.
    pub fn key_at(&self, index: u32) -> Option<&str> {
        let at = index.checked_sub(self.offset)? as usize;
        self.row_keys.get(at)?.as_deref()
    }

    /// The index in the whole collection of the row keyed `key`, when the
    /// tree holds it.
    pub fn index_of(&self, key: &str) -> Option<u32> {
        let at = self
            .row_keys
            .iter()
            .position(|row| row.as_deref() == Some(key))?;
        Some(self.offset + u32::try_from(at).ok()?)
    }
}

impl Stop {
    pub fn path(&self) -> &str {
        match self {
            Stop::Group(group) => &group.path,
            Stop::Collection(collection) => &collection.path,
            Stop::Scroller { path, .. } | Stop::Markdown { path, .. } => path,
        }
    }

    /// The key path the stop keeps its state under; a markdown has none.
    pub fn key_path(&self) -> Option<&str> {
        match self {
            Stop::Group(group) => Some(&group.key_path),
            Stop::Collection(collection) => Some(&collection.key_path),
            Stop::Scroller { key_path, .. } => Some(key_path),
            Stop::Markdown { .. } => None,
        }
    }
}

/// The links a markdown has, as the caller counts them from its source.
pub type LinkCount<'c> = &'c dyn Fn(&str, &text::Block) -> usize;

/// A count that finds no link, for a walk that only checks a tree.
fn no_links(_path: &str, _source: &text::Block) -> usize {
    0
}

impl Stops {
    /// Walks `tree`, its root a child of `root`.
    pub fn of<A>(tree: &Primitive<A>, root: &str) -> Self {
        Self::counting_links(tree, root, &no_links)
    }

    /// Walks `tree` as [`Stops::of`] does, and gives each markdown stop the
    /// number of links `links` counts for the markdown's path and source.
    pub fn counting_links<A>(tree: &Primitive<A>, root: &str, links: LinkCount<'_>) -> Self {
        let mut walk = Walk::new(root, links);
        let at = path::child(root, key_of(tree), 0);
        walk.node(tree, at, &mut Within::Free, false);
        let scrolled = match walk.overlay {
            Some(_) => walk.in_overlay_field,
            None => walk.field,
        };
        Stops {
            stops: walk.stops,
            overlay: walk.overlay,
            scrolled_by_search_field: scrolled.marked.or(scrolled.first_reading),
            refusals: walk.refusals,
        }
    }

    /// The stops Tab moves between: while the tree shows an overlay, which
    /// keeps the focus inside, only the overlay's.
    pub fn reachable(&self) -> &[Stop] {
        self.overlay.as_deref().unwrap_or(&self.stops)
    }

    /// The stops behind the overlay while the tree shows one, and none
    /// otherwise. Tab does not reach them, but their selections stay for
    /// when the overlay goes.
    pub fn behind_overlay(&self) -> &[Stop] {
        match self.overlay {
            Some(_) => &self.stops,
            None => &[],
        }
    }
}

impl Default for Stops {
    /// The stops of no tree: none.
    fn default() -> Self {
        Stops {
            stops: Vec::new(),
            overlay: None,
            scrolled_by_search_field: None,
            refusals: Vec::new(),
        }
    }
}

/// Whether the tabgroup `props` is a stop: it holds an actionable that is
/// not disabled. The renderer gives the group a focus handle by this, as
/// the walk makes it a stop.
pub fn tabgroup_is_stop<A>(props: &TabgroupProps<Primitive<A>>) -> bool {
    let mut gathered = Gathered::default();
    Walk::new("", &no_links).only_child(&props.child, "", &mut Within::Group(&mut gathered), true);
    !gathered.members.is_empty()
}

// =========================================================
// Refusals
// =========================================================

/// A placement the keyboard cannot serve, at the node's path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misplaced {
    pub path: String,
    pub placement: Placement,
}

/// What is wrong with where a node stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    /// A list, grid, overlay or tabgroup inside a tabgroup: each keeps
    /// stops of its own, so the group would not hold what stands in it.
    InTabgroup(Kind),
    /// A scrolling `div` as the element a tabgroup draws as: the `div` is
    /// a stop of its own and cannot be the group's too.
    ScrollingGroupChild,
    /// What only works as a stop, inside a leaf the walk does not take
    /// stops from; an actionable inside an actionable; and an actionable
    /// in a row or cell anywhere but at its root.
    InLeaf { kind: Kind, leaf: Leaf },
    /// A tabgroup without an actionable, disabled ones counted.
    EmptyTabgroup,
    /// A tabgroup's `initial` names none of its actionables, disabled ones
    /// counted.
    UnknownInitial(String),
    /// A second overlay: one is open at a time.
    SecondOverlay,
    /// A second `div` marked `scrolled_by_search_field`.
    SecondScrolledBySearchField,
    /// A tabgroup, scrolling `div`, list or grid under the key path, the
    /// one named, of an earlier one: the two would share their state.
    SharedKeyPath(String),
    /// A `div` with a `pressed` look outside every actionable: only an
    /// actionable is pressed, and the `div`'s look follows its press.
    PressedOutsideActionable,
}

/// A kind of node a placement rule names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Actionable,
    Tabgroup,
    List,
    Grid,
    Overlay,
    ScrollingDiv,
}

/// A leaf of the walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaf {
    /// The child of an actionable.
    Actionable,
    /// A row or cell of a list or grid, or its placeholder.
    Item,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Kind::Actionable => "an actionable",
            Kind::Tabgroup => "a tabgroup",
            Kind::List => "a virtual list",
            Kind::Grid => "a virtual grid",
            Kind::Overlay => "an overlay",
            Kind::ScrollingDiv => "a scrolling div",
        })
    }
}

impl fmt::Display for Placement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Placement::InTabgroup(Kind::Tabgroup) => f.write_str("a tabgroup inside a tabgroup"),
            Placement::InTabgroup(kind) => write!(
                f,
                "{kind} inside a tabgroup: it keeps stops of its own, so the group would not hold what stands in it"
            ),
            Placement::ScrollingGroupChild => f.write_str(
                "a scrolling div as a tabgroup's child: the div is a stop of its own, so the group takes a div around it",
            ),
            Placement::InLeaf {
                kind: Kind::Actionable,
                leaf: Leaf::Actionable,
            } => f.write_str("an actionable inside an actionable: a click would run both"),
            Placement::InLeaf {
                kind,
                leaf: Leaf::Actionable,
            } => write!(
                f,
                "{kind} inside an actionable: the keyboard takes no stop from inside an actionable"
            ),
            Placement::InLeaf {
                kind: Kind::Actionable,
                leaf: Leaf::Item,
            } => f.write_str(
                "an actionable below the root of a row or cell: a selectable row is an actionable at its root, and its further actions are slots",
            ),
            Placement::InLeaf {
                kind,
                leaf: Leaf::Item,
            } => write!(
                f,
                "{kind} in a row or cell of a list or grid: the keyboard takes no stop from inside a row"
            ),
            Placement::EmptyTabgroup => f.write_str("a tabgroup holds no actionable"),
            Placement::UnknownInitial(initial) => {
                write!(f, "initial: {initial:?} names no member of the tabgroup")
            }
            Placement::SecondOverlay => f.write_str("a second overlay: one is open at a time"),
            Placement::SecondScrolledBySearchField => {
                f.write_str("a second div with scrolled_by_search_field: the search field scrolls one div per layer, the view's base or an overlay")
            }
            Placement::PressedOutsideActionable => f.write_str(
                "a div with a pressed look outside an actionable: only an actionable is pressed, so the look would never show",
            ),
            Placement::SharedKeyPath(key_path) => write!(
                f,
                "the key path {key_path:?} names an earlier tabgroup, scrolling div, list or grid: the two would share their selection, scroll offset and focus"
            ),
        }
    }
}

// =========================================================
// The walk
// =========================================================

/// Where the walk stands.
enum Within<'m, 't> {
    /// Outside every tabgroup and leaf: an actionable is a stop of its own.
    Free,
    /// Inside a tabgroup, whose members the walk gathers.
    Group(&'m mut Gathered<'t>),
    /// Inside a leaf: nothing is a stop.
    Leaf(Leaf),
}

/// What the walk gathers inside a tabgroup.
#[derive(Default)]
struct Gathered<'t> {
    /// The actionables that are not disabled: the group's members.
    members: Vec<Member>,
    /// The key of every actionable, the disabled ones too, which the
    /// refusals of a tabgroup go by.
    keys: Vec<&'t str>,
}

/// What the search field may scroll in one part of the tree.
#[derive(Default)]
struct FieldScroll {
    /// The first `div` marked `scrolled_by_search_field`.
    marked: Option<String>,
    /// The first list marked `reading`, which the field scrolls without a
    /// marked `div`.
    first_reading: Option<String>,
}

struct Walk<'t> {
    /// The start the paths go below, which key paths leave out.
    root: String,
    /// Counts the links of a markdown.
    links: LinkCount<'t>,
    /// The key paths of the tabgroups, scrolling `div`s, lists and grids
    /// met so far.
    key_paths: HashSet<String>,
    stops: Vec<Stop>,
    overlay: Option<Vec<Stop>>,
    /// The overlays met so far.
    overlays: usize,
    /// Set while the walk is inside the overlay.
    in_overlay: bool,
    /// What the field may scroll outside the overlay, and inside it.
    field: FieldScroll,
    in_overlay_field: FieldScroll,
    refusals: Vec<Misplaced>,
}

impl<'t> Walk<'t> {
    fn new(root: &str, links: LinkCount<'t>) -> Self {
        Self {
            root: root.to_owned(),
            links,
            key_paths: HashSet::new(),
            stops: Vec::new(),
            overlay: None,
            overlays: 0,
            in_overlay: false,
            field: FieldScroll::default(),
            in_overlay_field: FieldScroll::default(),
            refusals: Vec::new(),
        }
    }

    /// What the field may scroll in the part of the tree the walk is in.
    fn field_here(&mut self) -> &mut FieldScroll {
        if self.in_overlay {
            &mut self.in_overlay_field
        } else {
            &mut self.field
        }
    }

    fn refuse(&mut self, path: &str, placement: Placement) {
        self.refusals.push(Misplaced {
            path: path.to_owned(),
            placement,
        });
    }

    /// Takes the key path of the tabgroup, scrolling `div`, list or grid
    /// at `path`, refusing it when an earlier one holds it. Returns the
    /// key path.
    fn claim_key_path(&mut self, path: &str) -> String {
        let key_path = path::key_path_of(path, &self.root);
        if !self.key_paths.insert(key_path.clone()) {
            self.refuse(path, Placement::SharedKeyPath(key_path.clone()));
        }
        key_path
    }

    /// Walks `node` at `path`. `group_child` is set on the node a tabgroup
    /// draws as, through `animate`s: its element is the group's stop.
    fn node<A>(
        &mut self,
        node: &'t Primitive<A>,
        path: String,
        within: &mut Within<'_, 't>,
        group_child: bool,
    ) {
        // What only works as a stop, and an actionable, is refused in a
        // leaf; the walk goes on below it to find the rest. An actionable at
        // the root of a row or cell is the row, and `item` takes it before
        // it gets here.
        if let Within::Leaf(leaf) = *within
            && let Some(kind) = stop_kind(node)
        {
            self.refuse(&path, Placement::InLeaf { kind, leaf });
        }
        match node {
            Primitive::Actionable(props) => {
                let member = (!props.disabled).then(|| Member {
                    path: path.clone(),
                    key: props.key.clone(),
                });
                match within {
                    Within::Free => {
                        if let Some(member) = member {
                            self.stops.push(Stop::Group(Group {
                                members: vec![member],
                                key_path: path::key_path_of(&path, &self.root),
                                path: path.clone(),
                                tabgroup: false,
                                active: false,
                                initial: None,
                            }));
                        }
                    }
                    Within::Group(gathered) => {
                        gathered.keys.push(&props.key);
                        gathered.members.extend(member);
                    }
                    Within::Leaf(_) => {}
                }
                self.only_child(
                    &props.child,
                    &path,
                    &mut Within::Leaf(Leaf::Actionable),
                    false,
                );
            }
            Primitive::Tabgroup(props) => match within {
                Within::Free => self.tabgroup(props, path),
                Within::Group(_) => {
                    self.refuse(&path, Placement::InTabgroup(Kind::Tabgroup));
                    self.only_child(&props.child, &path, within, false);
                }
                Within::Leaf(_) => self.only_child(&props.child, &path, within, false),
            },
            Primitive::Div(props) => {
                // Only an actionable is pressed, so the walk, which knows
                // where actionables stand, tells a pressed look that never
                // shows.
                if props.look.pressed.is_some() && !matches!(within, Within::Leaf(Leaf::Actionable))
                {
                    self.refuse(&path, Placement::PressedOutsideActionable);
                }
                let scrolls = props.overflow.scrolls();
                if !matches!(within, Within::Leaf(_)) {
                    if scrolls {
                        if group_child {
                            self.refuse(&path, Placement::ScrollingGroupChild);
                        }
                        let key_path = self.claim_key_path(&path);
                        self.stops.push(Stop::Scroller {
                            path: path.clone(),
                            key_path,
                        });
                    }
                    if props.scrolled_by_search_field {
                        // One per layer: the base's and the overlay's count
                        // apart, as the overlay's wins while it shows.
                        if self.field_here().marked.is_some() {
                            self.refuse(&path, Placement::SecondScrolledBySearchField);
                        } else {
                            self.field_here().marked = Some(path.clone());
                        }
                    }
                }
                for (position, child) in props.children.iter().enumerate() {
                    let at = path::child(&path, key_of(child), position);
                    self.node(child, at, within, false);
                }
            }
            Primitive::VirtualList(props) => {
                if props.reading
                    && !matches!(within, Within::Leaf(_))
                    && self.field_here().first_reading.is_none()
                {
                    self.field_here().first_reading = Some(path.clone());
                }
                let shape = Shape {
                    kind: Kind::List,
                    reading: props.reading,
                    active: props.active,
                    total: props.total,
                    offset: props.offset,
                };
                self.collection(path, shape, props.rows.built(), &props.placeholder, within);
            }
            Primitive::VirtualGrid(props) => {
                let shape = Shape {
                    kind: Kind::Grid,
                    reading: false,
                    active: props.active,
                    total: props.total,
                    offset: props.offset,
                };
                self.collection(path, shape, props.cells.built(), &props.placeholder, within);
            }
            Primitive::Overlay(props) => {
                self.overlays += 1;
                if self.overlays > 1 {
                    self.refuse(&path, Placement::SecondOverlay);
                }
                match within {
                    Within::Group(_) => self.refuse(&path, Placement::InTabgroup(Kind::Overlay)),
                    Within::Leaf(_) => {
                        self.only_child(&props.child, &path, within, false);
                        return;
                    }
                    Within::Free => {}
                }
                if self.overlays > 1 {
                    self.only_child(&props.child, &path, &mut Within::Free, false);
                    return;
                }
                // The overlay's stops are gathered on their own: Tab stays
                // inside while it shows.
                let outside = std::mem::take(&mut self.stops);
                self.in_overlay = true;
                self.only_child(&props.child, &path, &mut Within::Free, false);
                self.in_overlay = false;
                self.overlay = Some(std::mem::replace(&mut self.stops, outside));
            }
            Primitive::Animate(props) => self.only_child(&props.child, &path, within, group_child),
            Primitive::Markdown(props) => {
                if !matches!(within, Within::Leaf(_)) {
                    let links = (self.links)(&path, &props.source);
                    self.stops.push(Stop::Markdown { path, links });
                }
            }
            Primitive::Text(_) | Primitive::Time(_) | Primitive::Icon(_) | Primitive::Image(_) => {}
        }
    }

    fn only_child<A>(
        &mut self,
        child: &'t Primitive<A>,
        path: &str,
        within: &mut Within<'_, 't>,
        group_child: bool,
    ) {
        self.node(
            child,
            path::child(path, key_of(child), 0),
            within,
            group_child,
        );
    }

    /// A tabgroup outside every other: one stop for the actionables below
    /// it, which goes in before the stops found inside it, such as a link,
    /// to keep tree order. A group whose actionables are all disabled is no
    /// stop, as nothing in it runs.
    fn tabgroup<A>(&mut self, props: &'t TabgroupProps<Primitive<A>>, path: String) {
        // A group of disabled actionables holds its key path too, so the
        // tree stays valid when they turn enabled.
        let key_path = self.claim_key_path(&path);
        let at = self.stops.len();
        let mut gathered = Gathered::default();
        self.only_child(&props.child, &path, &mut Within::Group(&mut gathered), true);
        if gathered.keys.is_empty() {
            self.refuse(&path, Placement::EmptyTabgroup);
        } else if let Some(initial) = &props.initial
            && !gathered.keys.contains(&initial.as_str())
        {
            self.refuse(&path, Placement::UnknownInitial(initial.clone()));
        }
        if gathered.members.is_empty() {
            return;
        }
        self.stops.insert(
            at,
            Stop::Group(Group {
                path,
                key_path,
                members: gathered.members,
                tabgroup: true,
                active: props.active,
                initial: props.initial.clone(),
            }),
        );
    }

    /// A list or grid: a stop of its own, whose rows, cells and placeholder
    /// are leaves. A row takes its index in the whole collection as its
    /// position, as the renderer names it.
    ///
    /// A row has one action (F11): a selectable row is an actionable at
    /// its root, which selection, the remembered item and frecency all go
    /// by, and its further actions are its slots. An actionable anywhere
    /// else in a row is refused; a row without one is no choice.
    fn collection<A>(
        &mut self,
        path: String,
        shape: Shape,
        items: &'t [Primitive<A>],
        placeholder: &'t Primitive<A>,
        within: &mut Within<'_, 't>,
    ) {
        if let Within::Group(_) = within {
            self.refuse(&path, Placement::InTabgroup(shape.kind));
        }
        let offset = shape.offset as usize;
        if !matches!(within, Within::Leaf(_)) {
            let key_path = self.claim_key_path(&path);
            let sent = u32::try_from(items.len()).unwrap_or(u32::MAX);
            self.stops.push(Stop::Collection(Collection {
                path: path.clone(),
                key_path,
                grid: shape.kind == Kind::Grid,
                reading: shape.reading,
                active: shape.active,
                total: shape.total.unwrap_or(sent),
                offset: shape.offset,
                row_keys: items
                    .iter()
                    .map(|item| key_of(item).map(str::to_owned))
                    .collect(),
            }));
        }
        let mut leaf = match within {
            Within::Leaf(leaf) => Within::Leaf(*leaf),
            _ => Within::Leaf(Leaf::Item),
        };
        for (index, item) in items.iter().enumerate() {
            let at = path::child(&path, key_of(item), offset + index);
            self.item(item, at, &mut leaf);
        }
        let at = path::child(&path, key_of(placeholder), 0);
        self.item(placeholder, at, &mut leaf);
    }

    /// A row, cell or placeholder at `path`: an actionable at its root is
    /// the row and walks on as an actionable's child does; anything else
    /// is a leaf node. A collection inside a leaf keeps that leaf's
    /// refusals, so its root actionables are refused there too.
    fn item<A>(&mut self, item: &'t Primitive<A>, path: String, leaf: &mut Within<'_, 't>) {
        match item {
            Primitive::Actionable(props) if matches!(leaf, Within::Leaf(Leaf::Item)) => {
                self.only_child(
                    &props.child,
                    &path,
                    &mut Within::Leaf(Leaf::Actionable),
                    false,
                );
            }
            _ => self.node(item, path, leaf, false),
        }
    }
}

/// What a list or grid says of itself, which its stop keeps.
struct Shape {
    /// `Kind::List` or `Kind::Grid`.
    kind: Kind,
    reading: bool,
    active: bool,
    total: Option<u32>,
    offset: u32,
}

/// The kind of `node` when it only works as a stop, or is an actionable.
fn stop_kind<A>(node: &Primitive<A>) -> Option<Kind> {
    match node {
        Primitive::Actionable(_) => Some(Kind::Actionable),
        Primitive::Tabgroup(_) => Some(Kind::Tabgroup),
        Primitive::VirtualList(_) => Some(Kind::List),
        Primitive::VirtualGrid(_) => Some(Kind::Grid),
        Primitive::Overlay(_) => Some(Kind::Overlay),
        Primitive::Div(props) if props.overflow.scrolls() || props.scrolled_by_search_field => {
            Some(Kind::ScrollingDiv)
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "stops_tests.rs"]
mod tests;
