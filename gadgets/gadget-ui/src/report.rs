// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The limits a tree is checked against, and what the check reports.

use std::fmt;

/// The limits of a tree. The fields are private and the only value is
/// [`Caps::HOST`], so a validated tree proves it fits the host's limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caps {
    pub(crate) nodes: usize,
    pub(crate) depth: usize,
    pub(crate) container_children: usize,
    pub(crate) key_bytes: usize,
    /// A key longer than this is refused before it is cleaned, so
    /// cleaning never runs over megabytes.
    pub(crate) raw_key_bytes: usize,
    pub(crate) kind_bytes: usize,
    pub(crate) props_per_node: usize,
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
        nodes: crate::limits::TREE_NODES,
        depth: 24,
        container_children: 256,
        key_bytes: 128,
        raw_key_bytes: 512,
        kind_bytes: 64,
        props_per_node: 64,
        list_elements: 4_096,
        tree_list_elements: 16_384,
        facts: 64,
        tree_text_bytes: 2 * 1024 * 1024,
        line_graphemes: 256,
        block_chars: 128_000,
        items: crate::limits::LIST_ITEMS,
        action_payload: 4 * 1024,
        sections: 4_096,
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
    EmptyTable,
    RootNotZero,
    TooManyNodes,
    TooMuchText,
    KeyTooLong,
    KindTooLong,
    TooManyProperties,
    ListTooLong,
    TooManyListElements,
    DataNotSupported,
    TreePropertyHoldsNodes,
    IndexOutOfRange,
    SharedReference,
    BackwardReference,
    Orphan,
    TooDeep,
    RootUnusable,
    RequiredNodeUnusable,
    WrongRoot,
    BlankTitle,
    MissingKey,
    InlineContent,
    LaterStep,
    MisplacedKind,
    ActionInContent,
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
}

#[cfg(test)]
impl RefusalKind {
    /// Every rule of this kind, in the order of the enum. The `id` match
    /// below names each variant, so a variant added without an arm does not
    /// compile; the test `the_rules_of_the_file_are_the_reports` fails
    /// until the new variant is listed here too.
    pub(crate) const ALL: &[RefusalKind] = &[
        Self::EmptyTable,
        Self::RootNotZero,
        Self::TooManyNodes,
        Self::TooMuchText,
        Self::KeyTooLong,
        Self::KindTooLong,
        Self::TooManyProperties,
        Self::ListTooLong,
        Self::TooManyListElements,
        Self::DataNotSupported,
        Self::TreePropertyHoldsNodes,
        Self::IndexOutOfRange,
        Self::SharedReference,
        Self::BackwardReference,
        Self::Orphan,
        Self::TooDeep,
        Self::RootUnusable,
        Self::RequiredNodeUnusable,
        Self::WrongRoot,
        Self::BlankTitle,
        Self::MissingKey,
        Self::InlineContent,
        Self::LaterStep,
        Self::MisplacedKind,
        Self::ActionInContent,
        Self::ActionTooLarge,
        Self::ActionNotEncodable,
        Self::MissingLabel,
        Self::SectionTable,
        Self::Window,
        Self::MissingAlt,
    ];

    /// The name the vocabulary's rule list gives the rule.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::EmptyTable => "refusal/empty-table",
            Self::RootNotZero => "refusal/root-not-zero",
            Self::TooManyNodes => "refusal/too-many-nodes",
            Self::TooMuchText => "refusal/too-much-text",
            Self::KeyTooLong => "refusal/key-too-long",
            Self::KindTooLong => "refusal/kind-too-long",
            Self::TooManyProperties => "refusal/too-many-properties",
            Self::ListTooLong => "refusal/list-too-long",
            Self::TooManyListElements => "refusal/too-many-list-elements",
            Self::DataNotSupported => "refusal/data-not-supported",
            Self::TreePropertyHoldsNodes => "refusal/tree-property-holds-nodes",
            Self::IndexOutOfRange => "refusal/index-out-of-range",
            Self::SharedReference => "refusal/shared-reference",
            Self::BackwardReference => "refusal/backward-reference",
            Self::Orphan => "refusal/orphan",
            Self::TooDeep => "refusal/too-deep",
            Self::RootUnusable => "refusal/root-unusable",
            Self::RequiredNodeUnusable => "refusal/required-node-unusable",
            Self::WrongRoot => "refusal/wrong-root",
            Self::BlankTitle => "refusal/blank-title",
            Self::MissingKey => "refusal/missing-key",
            Self::InlineContent => "refusal/inline-content",
            Self::LaterStep => "refusal/later-step",
            Self::MisplacedKind => "refusal/misplaced-kind",
            Self::ActionInContent => "refusal/action-in-content",
            Self::ActionTooLarge => "refusal/action-too-large",
            Self::ActionNotEncodable => "refusal/action-not-encodable",
            Self::MissingLabel => "refusal/missing-label",
            Self::SectionTable => "refusal/section-table",
            Self::Window => "refusal/window",
            Self::MissingAlt => "refusal/missing-alt",
        }
    }

    /// What the validator does about a broken rule: `refuse` the tree,
    /// `repair` it and report, or only `notice` for an author.
    pub(crate) fn outcome(self) -> &'static str {
        match self {
            Self::EmptyTable => "refuse",
            Self::RootNotZero => "refuse",
            Self::TooManyNodes => "refuse",
            Self::TooMuchText => "refuse",
            Self::KeyTooLong => "refuse",
            Self::KindTooLong => "refuse",
            Self::TooManyProperties => "refuse",
            Self::ListTooLong => "refuse",
            Self::TooManyListElements => "refuse",
            Self::DataNotSupported => "refuse",
            Self::TreePropertyHoldsNodes => "refuse",
            Self::IndexOutOfRange => "refuse",
            Self::SharedReference => "refuse",
            Self::BackwardReference => "refuse",
            Self::Orphan => "refuse",
            Self::TooDeep => "refuse",
            Self::RootUnusable => "refuse",
            Self::RequiredNodeUnusable => "refuse",
            Self::WrongRoot => "refuse",
            Self::BlankTitle => "refuse",
            Self::MissingKey => "refuse",
            Self::InlineContent => "refuse",
            Self::LaterStep => "refuse",
            Self::MisplacedKind => "refuse",
            Self::ActionInContent => "refuse",
            Self::ActionTooLarge => "refuse",
            Self::ActionNotEncodable => "refuse",
            Self::MissingLabel => "refuse",
            Self::SectionTable => "refuse",
            Self::Window => "refuse",
            Self::MissingAlt => "refuse",
        }
    }
}

#[cfg(test)]
impl DiagnosticKind {
    /// Every rule of this kind, in the order of the enum. The `id` match
    /// below names each variant, so a variant added without an arm does not
    /// compile; the test `the_rules_of_the_file_are_the_reports` fails
    /// until the new variant is listed here too.
    pub(crate) const ALL: &[DiagnosticKind] = &[
        Self::UnknownProperty,
        Self::WrongPropertyType,
        Self::BadPropertyValue,
        Self::DuplicateProperty,
        Self::MissingProperty,
        Self::UnknownKind,
        Self::UnusableKind,
        Self::KeyRejected,
        Self::DuplicateKey,
        Self::ChildrenCut,
        Self::TextCut,
        Self::HighlightsDropped,
        Self::FractionClamped,
        Self::TimeOutOfRange,
        Self::FactsMismatch,
        Self::FactsCut,
        Self::MisplacedKind,
        Self::ActionTooLarge,
        Self::TallerThanFrame,
        Self::ViewOnly,
        Self::EmptySection,
        Self::SectionsMerged,
        Self::EmptyGroup,
        Self::UnlabelledIcon,
        Self::TallAboveSplit,
        Self::StateKeyTaken,
        Self::UnkeyedState,
        Self::ImagesCut,
        Self::CrowdedWindow,
    ];

    /// The name the vocabulary's rule list gives the rule.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::UnknownProperty => "diagnostic/unknown-property",
            Self::WrongPropertyType => "diagnostic/wrong-property-type",
            Self::BadPropertyValue => "diagnostic/bad-property-value",
            Self::DuplicateProperty => "diagnostic/duplicate-property",
            Self::MissingProperty => "diagnostic/missing-property",
            Self::UnknownKind => "diagnostic/unknown-kind",
            Self::UnusableKind => "diagnostic/unusable-kind",
            Self::KeyRejected => "diagnostic/key-rejected",
            Self::DuplicateKey => "diagnostic/duplicate-key",
            Self::ChildrenCut => "diagnostic/children-cut",
            Self::TextCut => "diagnostic/text-cut",
            Self::HighlightsDropped => "diagnostic/highlights-dropped",
            Self::FractionClamped => "diagnostic/fraction-clamped",
            Self::TimeOutOfRange => "diagnostic/time-out-of-range",
            Self::FactsMismatch => "diagnostic/facts-mismatch",
            Self::FactsCut => "diagnostic/facts-cut",
            Self::MisplacedKind => "diagnostic/misplaced-kind",
            Self::ActionTooLarge => "diagnostic/action-too-large",
            Self::TallerThanFrame => "diagnostic/taller-than-frame",
            Self::ViewOnly => "diagnostic/view-only",
            Self::EmptySection => "diagnostic/empty-section",
            Self::SectionsMerged => "diagnostic/sections-merged",
            Self::EmptyGroup => "diagnostic/empty-group",
            Self::UnlabelledIcon => "diagnostic/unlabelled-icon",
            Self::TallAboveSplit => "diagnostic/tall-above-split",
            Self::StateKeyTaken => "diagnostic/state-key-taken",
            Self::UnkeyedState => "diagnostic/unkeyed-state",
            Self::ImagesCut => "diagnostic/images-cut",
            Self::CrowdedWindow => "diagnostic/crowded-window",
        }
    }

    /// What the validator does about a broken rule: `refuse` the tree,
    /// `repair` it and report, or only `notice` for an author.
    pub(crate) fn outcome(self) -> &'static str {
        match self {
            Self::UnknownProperty => "repair",
            Self::WrongPropertyType => "repair",
            Self::BadPropertyValue => "repair",
            Self::DuplicateProperty => "repair",
            Self::MissingProperty => "repair",
            Self::UnknownKind => "repair",
            Self::UnusableKind => "repair",
            Self::KeyRejected => "repair",
            Self::DuplicateKey => "repair",
            Self::ChildrenCut => "repair",
            Self::TextCut => "repair",
            Self::HighlightsDropped => "repair",
            Self::FractionClamped => "repair",
            Self::TimeOutOfRange => "repair",
            Self::FactsMismatch => "repair",
            Self::FactsCut => "repair",
            Self::MisplacedKind => "repair",
            Self::ActionTooLarge => "repair",
            Self::TallerThanFrame => "repair",
            Self::ViewOnly => "repair",
            Self::EmptySection => "repair",
            Self::SectionsMerged => "repair",
            Self::EmptyGroup => "repair",
            Self::UnlabelledIcon => "notice",
            Self::TallAboveSplit => "notice",
            Self::StateKeyTaken => "repair",
            Self::UnkeyedState => "notice",
            Self::ImagesCut => "repair",
            Self::CrowdedWindow => "repair",
        }
    }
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
    UnknownProperty,
    WrongPropertyType,
    BadPropertyValue,
    DuplicateProperty,
    MissingProperty,
    UnknownKind,
    UnusableKind,
    KeyRejected,
    DuplicateKey,
    ChildrenCut,
    TextCut,
    HighlightsDropped,
    FractionClamped,
    TimeOutOfRange,
    FactsMismatch,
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
    /// estimated taller than half the launcher's room, so the list pane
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
