// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's views: the trait a view implements, the request that opens
//! one and the events it receives while it is open.

use serde::Serialize;
use serde::de::DeserializeOwned;

use std::sync::Arc;

use crate::{Cmd, Sub, ViewRequest};
use torchsnap_ui_kit::Primitive;

/// One kind of view a gadget can open: a model kept per open session, a
/// function from events to effects, and a function from the model to a
/// tree.
///
/// The host owns the query field, the selection, scrolling, focus, Escape
/// and the footer. A view never sees a key or a pixel size; it is told
/// what the user did and answers with a new tree and effects.
///
/// Per call from the host, `update` runs once per waiting event, in
/// order, then `view` and `subscriptions` once, and the tree is sent only
/// if it changed.
pub trait View: Sized + 'static {
    /// The view's name; [`ViewRequest`] and the host's routing use it.
    const NAME: &'static str;

    /// What people call the view, such as "Calculator": the gadget's
    /// Settings page names the view by it. Without one it shows `NAME`.
    const TITLE: Option<&'static str> = None;

    /// Typing this prefix opens the view. The host reads it once after the
    /// gadget is enabled, before any query, and checks it against the same
    /// rules as the gadget's search prefixes.
    const PREFIX: Option<&'static str> = None;

    /// Whether the host records frecency for this view's items when one of
    /// their actions runs.
    const RECORD_FRECENCY: bool = false;

    /// What the view shares with the rest of its gadget, given to `open`,
    /// `update` and `close`: the gadget value for a WASM gadget, a shared
    /// handle for a native one. `view` does not get it, as a tree is a
    /// function of the model alone.
    type Context: 'static;

    /// The view's messages. They ride in the tree as action payloads and
    /// in `notify`, so they are encoded like the gadget's own messages.
    type Msg: Serialize + DeserializeOwned + 'static;

    /// Build the model. Runs again when the view stack goes back to this
    /// view, so it must be cheap; that rebuild carries no user stamp and
    /// the host drops every effect from it but `show_message`. `Err` opens
    /// nothing, and the host shows the text with the gadget's name.
    fn open(
        context: &Self::Context,
        request: OpenRequest,
    ) -> Result<(Self, Cmd<Self::Msg>), String>;

    /// React to one event.
    fn update(&mut self, context: &Self::Context, event: Event<Self::Msg>) -> Cmd<Self::Msg>;

    /// The whole view, every row of its lists and grids included. The
    /// caller cuts a long collection to the excerpt the launcher asks for
    /// before it sends the tree; rows handed over as a `RowSource` are
    /// built only for that excerpt.
    fn view(&self) -> Primitive<Self::Msg>;

    /// The bytes of the image the tree shows under `key`
    /// (`ImageSource::Key`); `None` shows the image's placeholder. The SDK
    /// asks a WASM view only for the keys the host does not hold yet. The
    /// host asks a native view, whose bytes stay in memory, for every key
    /// its tree shows, on every call.
    fn image(&self, _key: &str) -> Option<Arc<[u8]>> {
        None
    }

    /// What the session listens to while the model is as it is.
    fn subscriptions(&self) -> Sub<Self::Msg> {
        Sub::none()
    }

    /// The session ended while the gadget still runs; after a crash it
    /// is not called.
    fn close(self, _context: &Self::Context) {}
}

/// One view as the gadget reports it to the host: its name, what people
/// call it, the prefix that opens it and whether the host records
/// frecency for its items. Owned text, because the host also builds it
/// from what a WASM gadget sends.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ViewInfo {
    pub name: String,
    pub title: Option<String>,
    pub prefix: Option<String>,
    pub record_frecency: bool,
}

impl ViewInfo {
    pub fn new(name: impl Into<String>, prefix: Option<String>, record_frecency: bool) -> Self {
        Self {
            name: name.into(),
            title: None,
            prefix,
            record_frecency,
        }
    }

    /// The same view with what people call it.
    #[must_use]
    pub fn with_title(self, title: Option<String>) -> Self {
        Self { title, ..self }
    }

    /// The name the host shows people: the title, else the name.
    pub fn shown_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }

    /// The constants of `V`.
    pub fn of<V: View>() -> Self {
        Self::new(V::NAME, V::PREFIX.map(str::to_owned), V::RECORD_FRECENCY)
            .with_title(V::TITLE.map(str::to_owned))
    }
}

/// What a view opens with.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OpenRequest {
    /// Free text from the [`ViewRequest`] that opened the view, such as an
    /// item id.
    pub argument: Option<String>,
    /// The launcher's text after the prefix.
    pub query: String,
}

impl OpenRequest {
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            argument: None,
            query: query.into(),
        }
    }

    pub fn with_argument(mut self, argument: impl Into<String>) -> Self {
        self.argument = Some(argument.into());
        self
    }
}

/// What happened while the view was open.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Event<M> {
    /// The launcher's text after the prefix. The host sends only the
    /// newest of several that wait.
    Query(String),
    /// The actionable the selection rests on, when subscribed, by its key.
    /// Also the first after open, and one the host moved because a new tree
    /// removed the selected key. `None` when nothing is selected.
    Selected { stop: Option<torchsnap_ui_kit::Key> },
    /// A subscribed setting changed.
    SettingChanged {
        key: String,
        value: serde_json::Value,
    },
    /// An action the user ran, a timer or a `notify`.
    Msg(M),
}

impl ViewRequest {
    /// A request for the view `V` of the calling gadget. The type names a
    /// view that exists, not one the gadget lists: the host opens only
    /// the views in `define_gadget!(.., views: [..])` and answers any
    /// other with "this view is not available".
    pub fn new<V: View>() -> Self {
        Self::named(V::NAME)
    }
}
