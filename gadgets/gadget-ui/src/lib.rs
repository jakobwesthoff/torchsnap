// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The model of gadget UI, shared by the host crates and the
//! gadget SDK. It holds what both sides must agree on without a WIT
//! boundary in between: what a gadget asks the host to do ([`Cmd`],
//! [`Effect`]), the rows a search answers with ([`ui::Item`],
//! [`Scored`], [`QueryResponse`]) and the cleaning every gadget string
//! passes ([`torchsnap_ui_kit::text::clean_text`]). The rules of a clipboard
//! copy that both sides follow are in [`clipboard`].
//!
//! The crate has no WIT types. The SDK encodes these values into the
//! generated bindings, and the host decodes the bindings into them.

pub mod clipboard;
pub mod limits;

/// The rule a link target passes, from `torchsnap-link`.
pub use torchsnap_link as link;

mod cmd;
mod encode;
#[cfg(test)]
mod encode_tests;
pub mod excerpt;
mod extension_arg;
pub mod highlight;
#[cfg(test)]
mod highlight_tests;
mod item;
mod matcher;
#[cfg(test)]
mod matcher_tests;
mod sub;
#[cfg(test)]
mod surface_tests;
mod view;
#[cfg(test)]
mod view_tests;
pub mod wire;

pub use cmd::{
    Cmd, Effect, MaybeSend, Never, SelectTarget, Standing, TaskKind, TaskSpec, TaskWork,
    ViewRequest,
};
pub use encode::{
    DroppedRow, EncodeError, EncodedResults, encode_catalog, encode_inline, encode_results,
    encode_tree,
};
pub use extension_arg::{ExtensionArg, ExtensionValue};
pub use item::{ItemParts, QueryResponse, Scored};
pub use sub::{Sub, Timer, TimerPlacement};
pub use view::{Event, OpenRequest, Selection, Surface, View, ViewInfo};

/// What a gadget builds its trees with: the primitives and components of
/// `torchsnap-ui-kit`, the rows of a search answer, and the matcher that
/// ranks rows and filters a view's lists.
pub mod ui {
    pub use crate::highlight;
    pub use crate::item::{Item, item};
    pub use crate::link;
    pub use crate::matcher::{Hit, Matcher};
    pub use torchsnap_ui_kit::check::ASPECT;
    pub use torchsnap_ui_kit::components::*;
    pub use torchsnap_ui_kit::text::{Block, Line};
    pub use torchsnap_ui_kit::{
        Action, Actions, Dimensions, Edges, Icon, InlineTree, Key, MAX_INLINE_SCORE, Primitive,
        PrimitiveKind, RowSource, Size, Slot, Space, path, primitives, text, tokens,
    };
}

/// The rows and the encoders as the host and the SDK's test harness read
/// them. The checks and the checked rows live in
/// `torchsnap-gadget-ui-host`, which builds on these names. A gadget
/// builds with [`ui`] and never names these. Nothing here is promised to
/// stay as it is.
pub mod model {
    pub use crate::cmd::Never;
    pub use crate::encode::{
        DroppedRow, EncodeError, EncodedResults, encode_catalog, encode_results,
    };
    pub use crate::item::{Item, ResultItem, Results};
    pub use crate::wire::TreeJson;
}
