// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The limits a tree is checked against, and what a refusal reports.

use std::fmt;

/// The limits of a tree. The fields are private and the only values are
/// [`Caps::HOST`], [`Caps::ANSWER`] and [`Caps::CATALOG`], so a validated
/// tree proves it fits the host's limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caps {
    /// The most bytes of JSON one tree may take, a transport guard. For
    /// [`Self::HOST`] and [`Self::ANSWER`] it lies above anything the data
    /// caps below allow: their text is at most `tree_text_bytes`, which
    /// JSON escaping makes at most 6 times longer, and the structure around
    /// it takes a few MiB
    /// (`the_byte_cap_is_above_what_the_data_caps_allow`). A catalog whose
    /// text is mostly escapes meets it before its text cap.
    pub(crate) json_bytes: usize,
    pub(crate) nodes: usize,
    pub(crate) depth: usize,
    pub(crate) container_children: usize,
    pub(crate) key_bytes: usize,
    /// A key longer than this is refused before it is cleaned, so
    /// cleaning never runs over megabytes.
    pub(crate) raw_key_bytes: usize,
    pub(crate) list_elements: usize,
    /// The elements of every list property of the tree together. Empty
    /// strings cost no text bytes, so without this a tree of a few
    /// thousand nodes could carry millions of empty facts.
    pub(crate) tree_list_elements: usize,
    /// The bytes of all the strings of one tree together: of a tree of
    /// primitives every string, of rows their texts, of which a list draws
    /// only the rows on screen. A frame lays out all the text a view's tree
    /// shows; on a 3.6 GHz Intel i3-9100 a frame
    /// of 512 KiB took 7.4 ms as wrapped code and 9.1 ms as text nodes of
    /// 1 KiB, and every frame of 1 MiB took over 15 ms.
    pub(crate) tree_text_bytes: usize,
    pub(crate) items: usize,
    pub(crate) action_payload: usize,
    /// Sections of one collection. The host refuses a collection with
    /// more; the SDK sends a list's sections as the view gave them.
    pub(crate) sections: usize,
    /// The most points a list or grid is high: its rows and section
    /// headers together, a grid's cells at their largest. GPUI's scroll
    /// offsets are `f32` points, which hit every whole point up to 2^24
    /// and miss them beyond.
    pub(crate) collection_points: u32,
    /// The most markdown links one tree opens. Each link is a stop of the
    /// launcher's Tab walk, which has room for 256 with the launcher's
    /// own stops.
    pub(crate) markdown_links: usize,
}

impl Caps {
    /// The limits of a view, an inline view and a stats page.
    pub const HOST: Caps = Caps {
        json_bytes: 16 * 1024 * 1024,
        nodes: torchsnap_gadget_ui::limits::MAX_TREE_NODES,
        depth: 24,
        container_children: 256,
        key_bytes: 128,
        raw_key_bytes: 512,
        list_elements: 4_096,
        tree_list_elements: 16_384,
        tree_text_bytes: 512 * 1024,
        items: torchsnap_gadget_ui::limits::MAX_LIST_ITEMS,
        action_payload: 4 * 1024,
        sections: torchsnap_gadget_ui::limits::MAX_SECTIONS,
        collection_points: torchsnap_gadget_ui::limits::MAX_COLLECTION_POINTS,
        markdown_links: 200,
    };

    /// The limits of the rows that answer a query.
    pub const ANSWER: Caps = Caps {
        // Above the rows and their root, so that an answer with too many
        // rows is told the limit on rows.
        nodes: 2 * torchsnap_gadget_ui::limits::MAX_QUERY_ROWS,
        items: torchsnap_gadget_ui::limits::MAX_QUERY_ROWS,
        // 1 KiB a row at the most rows.
        tree_text_bytes: 1024 * 1024,
        ..Caps::HOST
    };

    /// The limits of a published catalog.
    pub const CATALOG: Caps = Caps {
        // As for `ANSWER`.
        nodes: 2 * torchsnap_gadget_ui::limits::MAX_CATALOG_ENTRIES,
        items: torchsnap_gadget_ui::limits::MAX_CATALOG_ENTRIES,
        // An application entry with its path, keywords and commands takes
        // about 300 bytes.
        tree_text_bytes: 8 * 1024 * 1024,
        // Ten keywords an entry.
        tree_list_elements: 10 * torchsnap_gadget_ui::limits::MAX_CATALOG_ENTRIES,
        ..Caps::HOST
    };

    /// How many sections one collection may have; the host refuses more.
    pub const fn sections(&self) -> usize {
        self.sections
    }

    /// The most markdown links one tree opens; later links keep their
    /// text without a target.
    pub const fn markdown_links(&self) -> usize {
        self.markdown_links
    }
}

/// The rule a refused tree broke. Tests and logs name the rule, not a
/// sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefusalKind {
    /// The text of the tree is longer than the byte cap.
    TooLarge,
    /// The text of the tree does not read as the typed tree: malformed
    /// JSON, a wrong type, a missing field, a value outside a closed set or
    /// an unknown kind. The detail names the path and the reason.
    Decode,
    TooManyNodes,
    TooMuchText,
    KeyTooLong,
    ListTooLong,
    TooManyListElements,
    TooDeep,
    WrongRoot,
    BlankTitle,
    MissingKey,
    MisplacedKind,
    ActionTooLarge,
    ActionNotEncodable,
    /// A value of a primitive lies outside its bounds, such as a fraction
    /// above 1 or a row height of 2 points.
    BadValue,
    /// A key is used by an earlier sibling, or two tabgroups, scrolling
    /// `div`s, lists or grids share a key path.
    DuplicateKey,
    /// A tree shows more images than the host draws.
    TooManyImages,
}

/// A tree that is not shown at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: RefusalKind,
    /// The rule and the node it broke on, for the gadget's console.
    pub detail: String,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

impl std::error::Error for Refusal {}
