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
mod encode;
#[cfg(test)]
mod encode_tests;
pub mod filter;
#[cfg(test)]
mod filter_tests;
pub mod geometry;
#[cfg(test)]
mod geometry_tests;
pub mod highlight;
mod inline;
mod item;
pub mod layout;
pub mod link;
#[cfg(test)]
mod link_tests;
mod node;
mod panes;
mod prop;
mod shapes;
mod sub;
#[cfg(test)]
mod surface_tests;
mod text;
#[cfg(test)]
mod tree_tests;
mod view;
#[cfg(test)]
mod view_tests;
pub mod window;
#[cfg(test)]
mod window_counters_tests;
pub mod wire;
#[cfg(test)]
mod wire_nodes_tests;

pub use actions::{Action, Actions, Slot};
pub use cmd::{Cmd, Effect, MaybeSend, Never, Standing, TaskKind, TaskSpec, TaskWork, ViewRequest};
pub use encode::{DroppedRow, EncodeError, EncodedResults, encode_catalog, encode_results};
pub use inline::{Inline, InlineParts, ScoredInline};
pub use item::{Icon, ItemParts, QueryResponse, Scored};
pub use prop::{Prop, Value};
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

/// The tree as the host and the SDK's test harness read it: the nodes and
/// the encoders that write them into the wire table. The validator and
/// the validated trees live in `torchsnap-gadget-ui-host`, which builds on
/// these names. A gadget builds with [`ui`] and never names these. Nothing
/// here is promised to stay as it is.
pub mod model {
    pub use crate::actions::{Action, Actions, Slot};
    pub use crate::cmd::Never;
    pub use crate::collection::merge_sections;
    pub use crate::encode::{
        DroppedRow, EncodeError, EncodedResults, encode_catalog, encode_results,
    };
    pub use crate::inline::{Inline, ScoredInline};
    pub use crate::item::{Accessory, Cell, Icon, Item, ResultItem, Results};
    pub use crate::node::{
        Align, Axis, BadgeNode, CodeNode, CollectionNode, Content, DetailNode, DividerNode,
        EmptyNode, FactValue, FactsNode, Gap, GroupNode, IconNode, IconSize, ImageNode, Kind,
        MarkdownNode, Node, ProgressNode, ScrollNode, SectionStart, SpacerNode, SplitNode,
        StackNode, StatusNode, TextNode, TextStyle, TimeNode, TimeStyle, Tone,
    };
    pub use crate::panes::{Alt, ImageFit, ImageRef, Share};
    pub use crate::text::{clean_block_text, clean_line, clean_text, cut_graphemes, is_blank};
    pub use crate::wire::TreeJson;
}
