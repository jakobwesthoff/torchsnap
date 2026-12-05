// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The model of gadget UI, shared by the host (`torchsnap-core`) and the
//! gadget SDK. It holds what both sides must agree on without a WIT
//! boundary in between: what a gadget asks the host to do ([`Cmd`],
//! [`Effect`]), the rows a search answers with ([`ui::Item`],
//! [`Scored`], [`SearchResponse`]) and the cleaning every gadget string
//! passes ([`ui::clean_text`]).
//!
//! The crate has no WIT types. The SDK encodes these values into the
//! generated bindings and core decodes the bindings into them.

pub mod limits;

mod actions;
mod build;
mod cmd;
mod dump;
mod encode;
#[cfg(test)]
mod encode_tests;
mod inline;
mod item;
pub mod layout;
mod node;
mod prop;
mod sub;
mod text;
#[cfg(test)]
mod tree_tests;
pub mod wire;

pub use actions::{Action, Actions, Slot};
pub use cmd::{Cmd, Effect, Never, TaskKind, TaskSpec, TaskWork, ViewRequest};
pub use dump::dump;
pub use encode::EncodeError;
pub use inline::{Inline, InlineParts, ScoredInline};
pub use item::{Icon, ItemParts, Scored, SearchResponse};
pub use prop::{Prop, Value};
pub use sub::{Sub, SubEntry, Timer};

/// Builders and helpers for the tree model. The tree itself arrives in a
/// later step; the names the final API uses are fixed here so gadget
/// code does not change when it does.
pub mod ui {
    pub use crate::build::{
        Badge, Divider, Facts, IconBuilder, Progress, Spacer, Stack, Text, Time, badge, divider,
        facts, hstack, icon, progress, spacer, text, time, vstack,
    };
    pub use crate::dump;
    pub use crate::encode::EncodeError;
    pub use crate::inline::{Inline, InlineParts, ScoredInline, content, inline};
    pub use crate::item::{Item, item};
    pub use crate::layout;
    pub use crate::node::{
        Align, Axis, BadgeNode, Content, FactValue, FactsNode, Gap, IconNode, IconSize, Kind, Node,
        ProgressNode, StackNode, TextNode, TextStyle, TimeNode, TimeStyle, Tone,
    };
    pub use crate::text::{clean_block_text, clean_text, is_blank};

    /// The identity of an item or an inline view within one result list.
    pub type Key = String;
}
