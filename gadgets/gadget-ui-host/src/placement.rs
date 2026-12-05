// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where each kind of the tree may stand, as the contract file lists it:
//! the places it may be used (`content`, `view`, `inline`, `results`,
//! `stats`), how many of it a tree may hold, whether it needs a key and how
//! many children it takes. The validator holds these rules as literals in
//! its arms; `placement_tests` builds the tree that puts each kind in each
//! place and compares the outcome with this table.

/// The placement of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub kind: &'static str,
    /// The places the kind may stand in.
    pub contexts: &'static [&'static str],
    /// The most of this kind one tree holds; `None` for any number.
    pub max_per_tree: Option<u32>,
    pub needs_key: bool,
    pub min_children: u32,
    /// The most children; `None` for any number.
    pub max_children: Option<u32>,
}

/// The placement of every kind, in the order of the vocabulary.
pub const PLACEMENT: &[Placement] = &[
    Placement {
        kind: "ts.stack",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: None,
    },
    Placement {
        kind: "ts.group",
        contexts: &["view"],
        max_per_tree: None,
        needs_key: false,
        min_children: 1,
        max_children: None,
    },
    Placement {
        kind: "ts.divider",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.spacer",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.text",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.icon",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.badge",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.facts",
        contexts: &["content", "view", "inline", "stats"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.progress",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.time",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.inline",
        contexts: &["view", "inline"],
        max_per_tree: Some(1),
        needs_key: true,
        min_children: 1,
        max_children: Some(1),
    },
    Placement {
        kind: "ts.results",
        contexts: &["results"],
        max_per_tree: Some(1),
        needs_key: false,
        min_children: 0,
        max_children: None,
    },
    Placement {
        kind: "ts.item",
        contexts: &["view", "results"],
        max_per_tree: None,
        needs_key: true,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.collection",
        contexts: &["view"],
        max_per_tree: Some(1),
        needs_key: false,
        min_children: 0,
        max_children: None,
    },
    Placement {
        kind: "ts.empty",
        contexts: &["view"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.status",
        contexts: &["view"],
        max_per_tree: Some(1),
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.split",
        contexts: &["view"],
        max_per_tree: Some(1),
        needs_key: false,
        min_children: 2,
        max_children: Some(2),
    },
    Placement {
        kind: "ts.detail",
        contexts: &["view"],
        max_per_tree: Some(1),
        needs_key: false,
        min_children: 0,
        max_children: Some(1),
    },
    Placement {
        kind: "ts.scroll",
        contexts: &["view"],
        max_per_tree: None,
        needs_key: true,
        min_children: 1,
        max_children: Some(1),
    },
    Placement {
        kind: "ts.code",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.markdown",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
    Placement {
        kind: "ts.image",
        contexts: &["content", "view", "inline"],
        max_per_tree: None,
        needs_key: false,
        min_children: 0,
        max_children: Some(0),
    },
];
