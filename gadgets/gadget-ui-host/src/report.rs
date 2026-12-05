// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The limits a tree is checked against, and what the check reports.

use std::fmt;

/// The limits of a tree. The fields are private and the only value is
/// [`Caps::HOST`], so a validated tree proves it fits the host's limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caps {
    /// The most bytes of JSON one tree may take. A transport guard above
    /// anything the data caps below allow: their text alone is at most
    /// 2 MiB, which JSON escaping makes at most 6 times longer, and the
    /// structure around it takes about 1 MiB more.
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
    pub(crate) facts: usize,
    pub(crate) tree_text_bytes: usize,
    pub(crate) line_graphemes: usize,
    pub(crate) block_chars: usize,
    pub(crate) items: usize,
    pub(crate) action_payload: usize,
    /// Sections of one collection; later ones join the last.
    pub(crate) sections: usize,
    /// The most markdown links one tree opens. Each link is a stop of the
    /// launcher's Tab walk, which has room for 256 with the launcher's
    /// own stops.
    pub(crate) markdown_links: usize,
}

impl Caps {
    /// The limits the host enforces.
    pub const HOST: Caps = Caps {
        json_bytes: 16 * 1024 * 1024,
        nodes: torchsnap_gadget_ui::limits::TREE_NODES,
        depth: 24,
        container_children: 256,
        key_bytes: 128,
        raw_key_bytes: 512,
        list_elements: 4_096,
        tree_list_elements: 16_384,
        facts: 64,
        tree_text_bytes: 2 * 1024 * 1024,
        line_graphemes: torchsnap_gadget_ui::limits::LINE_GRAPHEMES,
        block_chars: 128_000,
        items: torchsnap_gadget_ui::limits::LIST_ITEMS,
        action_payload: 4 * 1024,
        sections: torchsnap_gadget_ui::limits::SECTIONS,
        markdown_links: 200,
    };

    /// How many sections one collection keeps; later ones join the last.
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
    RootUnusable,
    WrongRoot,
    BlankTitle,
    MissingKey,
    InlineContent,
    LaterStep,
    MisplacedKind,
    ActionTooLarge,
    ActionNotEncodable,
    /// A collection or the action of its empty state has no label a
    /// screen reader can name it by.
    MissingLabel,
    /// A collection's section table does not fit its items: titles and
    /// first indices differ in number, or a first index goes back or lies
    /// past the items.
    SectionTable,
    /// A collection's window does not fit its list: an offset without a
    /// total, or more items from the offset on than the total holds.
    Window,
    /// An image has neither an alt text nor the decorative flag.
    MissingAlt,
    /// A value of a primitive lies outside its bounds, such as a fraction
    /// above 1 or a row height of 2 points.
    BadValue,
    /// A key is used by an earlier sibling.
    DuplicateKey,
    /// A tree shows more images than the host draws.
    TooManyImages,
    /// A text holds control characters, or is longer than a line or a
    /// block may be. The SDK's text functions make text from data fit.
    UnfitText,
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

/// What the validator repaired or noticed in a tree it accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagnosticKind {
    BadPropertyValue,
    MissingProperty,
    KeyRejected,
    DuplicateKey,
    ChildrenCut,
    TextCut,
    HighlightsDropped,
    FractionClamped,
    TimeOutOfRange,
    FactsCut,
    MisplacedKind,
    ActionTooLarge,
    /// The estimate puts the content above the tallest frame; what
    /// does not fit is clipped.
    TallerThanFrame,
    /// A property only a view's list draws, such as an accessory or a
    /// destructive flag, given outside a view; it is ignored.
    ViewOnly,
    /// A section of a view's list holds no item; it is dropped.
    EmptySection,
    /// A view's list has more sections than the host keeps; the later ones
    /// join the last section kept, with their items.
    SectionsMerged,
    /// A group holds no child the validator kept; it is dropped.
    EmptyGroup,
    /// An author's check only: an accessory icon has no label, so a
    /// screen reader says nothing for it.
    UnlabelledIcon,
    /// An author's check only: the content above a view's split is
    /// estimated taller than half the view's area, so the list pane
    /// shows few rows, or the content is clipped on a small screen.
    TallAboveSplit,
    /// A scroll, code or markdown node has the key path of an earlier one,
    /// so the host keeps no state for it.
    StateKeyTaken,
    /// An author's check only: a code node, or markdown with links, has no
    /// key and follows a sibling without one, so its state resets when
    /// such a sibling comes or goes.
    UnkeyedState,
    /// The tree names more images than the host takes; the rest show its
    /// placeholder.
    ImagesCut,
    /// The tree holds over 1 000 nodes besides a collection's items, so a
    /// long collection gets a shorter window than it asks for.
    CrowdedWindow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    /// Where in the tree: keys and child positions below the root.
    pub path: String,
    pub detail: String,
}

/// The most diagnostics a result keeps. A tree of thousands of bad
/// nodes would otherwise make a log line of its own.
pub(crate) const MAX_DIAGNOSTICS: usize = 16;

/// A value the validator accepted, with what it repaired on the way.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked<T> {
    pub value: T,
    /// The first 16 diagnostics (`MAX_DIAGNOSTICS`).
    pub diagnostics: Vec<Diagnostic>,
    /// How many further diagnostics were not kept.
    pub omitted: usize,
}

impl<T> Checked<T> {
    /// The same report around what `change` makes of the value.
    pub(crate) fn map<U>(self, change: impl FnOnce(T) -> U) -> Checked<U> {
        Checked {
            value: change(self.value),
            diagnostics: self.diagnostics,
            omitted: self.omitted,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Diagnostics {
    kept: Vec<Diagnostic>,
    omitted: usize,
}

impl Diagnostics {
    pub(crate) fn push(&mut self, kind: DiagnosticKind, path: &str, detail: impl Into<String>) {
        if self.kept.len() < MAX_DIAGNOSTICS {
            self.kept.push(Diagnostic {
                kind,
                path: path.to_owned(),
                detail: detail.into(),
            });
        } else {
            self.omitted += 1;
        }
    }

    pub(crate) fn finish<T>(self, value: T) -> Checked<T> {
        Checked {
            value,
            diagnostics: self.kept,
            omitted: self.omitted,
        }
    }
}
