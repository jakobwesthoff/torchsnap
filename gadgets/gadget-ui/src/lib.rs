// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The model of gadget UI, shared by the host (`torchsnap-core`) and the
//! gadget SDK. It holds what both sides must agree on without a WIT
//! boundary in between: what a gadget asks the host to do ([`Cmd`],
//! [`Effect`]), the rows a search answers with ([`ui::Item`],
//! [`Scored`], [`QueryResponse`]) and the cleaning every gadget string
//! passes ([`ui::clean_text`]).
//!
//! The crate has no WIT types. The SDK encodes these values into the
//! generated bindings and core decodes the bindings into them.

pub mod limits;

mod actions;
#[macro_use]
mod build;
mod cmd;
mod collection;
#[cfg(test)]
mod collection_tests;
mod dump;
mod encode;
#[cfg(test)]
mod encode_tests;
pub mod filter;
#[cfg(test)]
mod filter_tests;
pub mod geometry;
#[cfg(test)]
mod geometry_tests;
#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod group_tests;
pub mod highlight;
#[cfg(test)]
mod icon_tests;
mod inline;
mod item;
#[cfg(test)]
mod key_path_tests;
pub mod layout;
pub mod link;
#[cfg(test)]
mod link_tests;
mod node;
#[cfg(test)]
mod pane_tests;
mod panes;
#[cfg(test)]
mod placement_table_tests;
#[cfg(test)]
mod placement_tests;
mod prop;
mod report;
#[cfg(test)]
mod stats_tests;
mod sub;
#[cfg(test)]
mod surface_tests;
mod text;
#[cfg(test)]
mod tree_tests;
mod valid;
mod valid_view;
#[cfg(test)]
mod valid_view_tests;
mod validate;
#[cfg(test)]
mod validate_tests;
mod view;
#[cfg(test)]
mod view_tests;
pub mod vocabulary;
#[cfg(test)]
mod vocabulary_tests;
pub mod window;
#[cfg(test)]
mod window_matcher_tests;
#[cfg(test)]
mod window_tests;
pub mod wire;
#[cfg(test)]
mod wire_tests;

pub use actions::{Action, Actions, Slot};
pub use cmd::{Cmd, Effect, MaybeSend, Never, Standing, TaskKind, TaskSpec, TaskWork, ViewRequest};
pub use dump::dump;
pub use encode::{DroppedRow, EncodeError, EncodedResults, encode_catalog, encode_results};
pub use inline::{Inline, InlineParts, ScoredInline};
pub use item::{Icon, ItemParts, QueryResponse, Scored};
pub use prop::{Prop, Value};
pub use report::{Caps, Checked, Diagnostic, DiagnosticKind, Refusal, RefusalKind};
pub use sub::{Sub, SubEntry, Timer};
pub use view::{Event, OpenRequest, View, ViewInfo};

/// Builders and helpers for the tree model. The tree itself arrives in a
/// later step; the names the final API uses are fixed here so gadget
/// code does not change when it does.
pub mod ui {
    pub use crate::build::{
        Badge, Divider, Facts, Group, IconBuilder, Progress, Spacer, Stack, Text, Time, badge,
        divider, facts, group, hstack, icon, progress, spacer, text, time, vstack,
    };
    pub use crate::collection::{
        Collection, Empty, EmptyState, Grid, MAX_SECTIONS, Rows, Status, empty, grid, list, status,
    };
    pub use crate::filter::rank;
    pub use crate::geometry;
    pub use crate::geometry::{Aspect, CellSize, CollectionLayout, RowSize};
    pub use crate::highlight;
    pub use crate::inline::{Inline, InlineParts, ScoredInline, content, inline};
    pub use crate::item::{Accessory, Cell, Item, item};
    pub use crate::layout;
    pub use crate::layout::{Fit, fit};
    pub use crate::link;
    pub use crate::node::{
        Align, Axis, FactValue, Gap, IconSize, Node, SectionStart, TextStyle, TimeStyle, Tone,
    };
    pub use crate::panes::{
        Alt, Code, Detail, Image, ImageFit, ImageRef, ImageUse, Markdown, Scroll, Share, Split,
        code, detail, image, image_uses, markdown, scroll, split, with_detail,
    };
    pub use crate::text::{clean_block_text, clean_text, is_blank};

    /// The identity of an item or an inline view within one result list.
    pub type Key = String;
}

/// The tree as the host and the SDK's test harness read it: the nodes, the
/// validators and encoders, what they report and the validated trees. A
/// gadget builds with [`ui`] and never names these. Nothing here is
/// promised to stay as it is.
pub mod model {
    pub use crate::dump;
    pub use crate::encode::{
        DroppedRow, EncodeError, EncodedResults, encode_catalog, encode_results,
    };
    pub use crate::node::{
        BadgeNode, CodeNode, CollectionNode, Content, DetailNode, EmptyNode, FactsNode, GroupNode,
        IconNode, ImageNode, Kind, MarkdownNode, ProgressNode, ScrollNode, SplitNode, StackNode,
        StatusNode, TextNode, TimeNode,
    };
    pub use crate::report::{Caps, Checked, Diagnostic, DiagnosticKind, Refusal, RefusalKind};
    pub use crate::valid::{
        ImageSource, ValidAccessory, ValidInline, ValidInlineParts, ValidItem, ValidItemParts,
        ValidKind, ValidNode, ValidResults,
    };
    pub use crate::valid_view::{
        Above, Filter, SectionRun, ValidCollection, ValidDetail, ValidEmpty, ValidPane, ValidSlot,
        ValidSplit, ValidView,
    };
    pub use crate::validate::{
        validate_content, validate_inline, validate_results, validate_stats, validate_view,
    };
}
