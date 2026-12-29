// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the launcher UI needs from the host, and nothing GPUI-specific.
//!
//! The routes and the view types are core's own, re-exported here; slots
//! and icons are the kit's. The other types are in the shape the UI
//! consumes: the actions are the filled slots only, and post actions the
//! launcher cannot show (settings windows) are folded into the ones it can.

use std::collections::HashMap;
use std::sync::Arc;
use torchsnap_gadget_manifest::{EntryRef, GadgetId, ItemId};

use torchsnap_base::error::SharedError;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

use crate::views::activation::UserActivation;
use torchsnap_gadget_services::images::image_pool::DecodeSource;

/// One filled slot. `label` is the gadget's own label; without one the UI
/// falls back to the slot's default label or the entry title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub slot: Slot,
    pub label: Option<String>,
    /// Running it cannot be undone; the launcher asks first when the user
    /// turned that on.
    pub destructive: bool,
}

impl Action {
    pub fn labeled(slot: Slot, label: impl Into<String>) -> Self {
        Self {
            slot,
            label: Some(label.into()),
            destructive: false,
        }
    }

    pub fn unlabeled(slot: Slot) -> Self {
        Self {
            slot,
            label: None,
            destructive: false,
        }
    }

    /// The filled slots of an entry, a view or an actionable in the
    /// launcher's terms; the commands stay with the host.
    pub fn filled(actions: &Actions<String>) -> Vec<Self> {
        actions
            .iter()
            .map(|(slot, action)| Self {
                slot,
                label: action.label.clone(),
                destructive: action.destructive,
            })
            .collect()
    }

    /// The same action, marked as one that cannot be undone.
    #[must_use]
    pub fn destructive(self) -> Self {
        Self {
            destructive: true,
            ..self
        }
    }
}

pub use torchsnap_gadget_services::host_api::commands::types::Hits;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui_kit::{Actions, Slot};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcedEntry {
    /// The gadget that produced the entry. Together with `id` it addresses
    /// the entry for `LauncherPort::execute`.
    pub source: GadgetId,
    pub id: ItemId,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<EntryIcon>,
    pub score: u32,
    /// UTF-16 offsets into `title` of the characters the query matched,
    /// as the host and the kit's list entry count them.
    pub title_positions: Vec<u32>,
    /// UTF-16 offsets into `subtitle` of the characters the query matched.
    pub subtitle_positions: Vec<u32>,
    /// Filled slots in the order the host sent them; the footer shows the
    /// hints in this order.
    pub actions: Vec<Action>,
}

impl SourcedEntry {
    /// The row at `at` of `hits`, as the launcher draws and remembers it:
    /// the filled slots without their commands.
    pub fn of(hits: &Hits, at: usize) -> Self {
        let row = hits.row(at);
        Self {
            source: row.source.clone(),
            id: row.id.clone(),
            title_positions: hits.title_marks(at).into_owned(),
            subtitle_positions: hits.subtitle_marks(at).to_vec(),
            title: row.title.into_owned(),
            subtitle: row.subtitle.map(str::to_owned),
            icon: row.icon.cloned(),
            score: row.score,
            actions: Action::filled(row.actions),
        }
    }

    /// The address `LauncherPort::execute` takes for this entry.
    pub fn entry_ref(&self) -> EntryRef {
        EntryRef::new(self.source.clone(), self.id.clone())
    }
}

/// The one gadget-drawn view above the rows (ADR 0035). It is a stop of
/// the selection like a row, with its own actions.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineView {
    /// The gadget that drew it. With `key` and `serial` it addresses the
    /// view for `LauncherPort::execute_inline`.
    pub owner: GadgetId,
    pub key: String,
    /// Names this showing of the view: an action of an earlier view the
    /// key press meant runs nothing.
    pub serial: u64,
    pub title: String,
    pub score: u32,
    /// Filled slots, in slot order.
    pub actions: Vec<Action>,
    /// The display tree the gadget drew, as the host's check took it: no
    /// actionable, collection or scrolling `div`.
    pub content: torchsnap_ui_kit::Primitive<String>,
    /// The picture icons the content shows that passed the host's gate,
    /// with what the launcher draws for each.
    pub icons: HashMap<torchsnap_ui_kit::Icon, EntryIcon>,
    /// A gadget's refresh replaced the view the user was looking at.
    pub refreshed: bool,
    /// The host's parse of the content's markdown, by node path. Its
    /// links keep their text and have no target.
    pub markdown: HashMap<String, Arc<torchsnap_markdown::Document>>,
    /// The package files the content's pictures name, under
    /// `ImageSource::Asset`.
    pub images: ViewImages,
}

/// One message of a running search.
#[derive(Debug, Clone, PartialEq)]
pub enum SearchMessage {
    /// All current entries of one result source. A later batch of the same
    /// source replaces this one; an empty batch removes the source.
    Results {
        source: ResultSource,
        entries: Vec<SourcedEntry>,
    },
    /// One source answered the search again, because its answer was out of
    /// date. The entries replace the ones of `source`, as a later `Results`
    /// does, but the user did not type anything: the rows may change under
    /// their eyes.
    Refreshed {
        source: ResultSource,
        entries: Vec<SourcedEntry>,
    },
    /// The inline view that wins for this search, or `None` when no gadget
    /// offers one. The first one of a search is definitive for it; a later
    /// one replaces it.
    /// Boxed, as a view's tree is far larger than the other messages.
    Inline(Option<Box<InlineView>>),
    /// The host refused something `gadget` sent that the user would have
    /// seen, such as an inline view that breaks a rule. `text` says why.
    Note { gadget: GadgetId, text: String },
    /// Every source has answered.
    Done,
}

/// Receives a search's messages, on whatever thread the backend sends
/// from.
pub type SearchSink = Box<dyn Fn(SearchMessage) + Send + Sync>;

/// A running search. Dropping it cancels the search; messages the backend
/// sends after that may still reach the sink and are the caller's to
/// ignore.
pub struct SearchHandle {
    cancel: Option<Box<dyn FnOnce() + Send>>,
}

impl SearchHandle {
    pub fn new(cancel: impl FnOnce() + Send + 'static) -> Self {
        Self {
            cancel: Some(Box::new(cancel)),
        }
    }
}

impl Drop for SearchHandle {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
    }
}

/// What the launcher does after an action ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostAction {
    /// Hide the launcher and reset it.
    Dismiss,
    /// Leave the launcher as it is.
    KeepOpen,
    /// The gadget whose action ran asked for one of its views.
    OpenView(ViewAsk),
}

/// A view an action asks its own gadget for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewAsk {
    pub view: String,
    pub argument: Option<String>,
    /// The text the view opens with; empty when the action gave none.
    pub query: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconFormat {
    Png,
    Webp,
    /// Website favicons are often ICO files.
    Ico,
    Jpeg,
    /// Only the first frame is drawn.
    Gif,
    /// Rasterised at the drawn size.
    Svg,
}

impl IconFormat {
    /// The format a file extension names, if the launcher can decode it.
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "webp" => Some(Self::Webp),
            "ico" => Some(Self::Ico),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "gif" => Some(Self::Gif),
            "svg" => Some(Self::Svg),
            _ => None,
        }
    }
}

/// An encoded image as the backend stores it.
#[derive(Debug, Clone)]
pub struct IconBytes {
    pub format: IconFormat,
    pub bytes: Vec<u8>,
}

// =========================================================
// Gadget views
// =========================================================

pub use torchsnap_gadget_services::host_api::views::{
    ActionableEntry, CollectionEntry, CollectionExcerpt, EndReason, OpenRefused, OpenView,
    RememberedItem, SessionId, UpdateEntry, ViewImages, ViewMessage, ViewTree,
};

pub use torchsnap_gadget_host::Route;
pub use torchsnap_gadget_services::host_api::commands::types::ResultSource;

/// What the launcher tells an open view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewInput {
    /// The text after the prefix changed.
    Query(String),
    /// The resting selection moved to an actionable or row of a stop, or
    /// to none.
    Selected(Option<torchsnap_gadget_ui::Selection>),
}

/// Receives an open view's messages in the order the host sent them, on
/// whatever thread the backend sends from.
pub type ViewSink = Box<dyn Fn(ViewMessage) + Send + Sync>;

/// One open view session, as the window that opened it holds it. The
/// launcher and the settings page both get one from their port.
///
/// Dropping the handle ends the session, as dropping a [`SearchHandle`]
/// cancels a search. After the session ended on its own, or its gadget was
/// turned off, the drop does nothing.
///
/// Every call changes the host's session table and returns; none waits on
/// a gadget, so a window makes them on the main thread in the order of the
/// user's input.
pub trait ViewHandle: Send + Sync {
    /// The gadget whose view this is.
    fn gadget(&self) -> &GadgetId;

    /// The id the host minted, which the session's messages carry.
    fn id(&self) -> SessionId;

    /// Tells the view what changed and returns the input's number, `None`
    /// when the session is gone.
    fn send(&self, input: ViewInput, stamp: Option<UserStamp>) -> Option<u64>;

    /// Runs the action in `slot` of the actionable at `path` of the view's
    /// tree `version`, as the user's key press or click `activation` asked.
    /// `false` when the host dropped it: the version, the action or the
    /// session is gone.
    fn activate(&self, version: u64, path: &str, slot: Slot, activation: UserActivation) -> bool;

    /// The window painted the view's tree `version`.
    fn report_painted(&self, version: u64);

    /// The window needs `excerpt` of the view's long list or grid; the
    /// host asks the view for it on its next call.
    fn want_excerpt(&self, excerpt: CollectionExcerpt);

    /// Opens link `index`, counted in reading order, of the markdown at
    /// `path` of the view's tree `version`, as the user's click or key
    /// press `activation` asked, if the gadget may open its scheme. `false`
    /// when the host dropped it: the version, the link or the session is
    /// gone, or the scheme is not the gadget's to open.
    fn open_link(&self, version: u64, path: &str, index: usize, activation: UserActivation)
    -> bool;

    /// Closes the overlay at `path` of the view's tree `version` with its
    /// dismiss command, as the user's Escape `activation` asked. `false`
    /// when the host dropped it: the version, the overlay or the session
    /// is gone.
    fn dismiss(&self, version: u64, path: &str, activation: UserActivation) -> bool;
}

/// The host as the launcher UI sees it.
///
/// `execute` and `icon_bytes` block and can run gadget code or read bytes a
/// gadget supplied, so the UI calls them through `LauncherJobs`, never on
/// the main thread or on GPUI's background executor. It runs `execute` on
/// core's blocking pool and `icon_bytes`, with the decode that follows, on
/// the image pool.
pub trait LauncherPort: Send + Sync + 'static {
    /// Starts a search for `query`. Each source's batch and the final
    /// `Done` go to `sink`.
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle;

    /// Runs the action in `slot` of `entry` from the latest search. The footer shows the error, chain on one line,
    /// after `"<title> failed: "`.
    ///
    /// `stamp` is the user interaction that ran the action: the key press
    /// or click, numbered when it happened. The gadget lends it to the
    /// requests the action starts.
    fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError>;

    /// Runs the action in `slot` of the inline view `owner`/`key` shown as
    /// `serial`. A view that is no longer the one the host holds runs
    /// nothing and keeps the launcher open. Errors and `stamp` as for
    /// [`execute`](Self::execute).
    fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError>;

    /// The encoded image behind a picture icon
    /// ([`EntryIcon::is_picture`]). `None` when it cannot be read; the row
    /// then shows the fallback icon.
    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes>;

    /// The share of the image pool whose turn the decode of `icon` takes:
    /// by default the gadget `owner` whose row shows it. A port that knows
    /// which website a favicon came from names the website instead.
    fn decode_source(&self, owner: &GadgetId, _icon: &EntryIcon) -> DecodeSource {
        DecodeSource::Gadget(owner.clone())
    }

    /// Where `query` goes. In memory.
    fn route(&self, _query: &str) -> Route {
        Route::Plain
    }

    /// The prefix `gadget`'s view `view` declares, whether or not it
    /// routes to the view. In memory.
    fn view_prefix(&self, _gadget: &GadgetId, _view: &str) -> Option<String> {
        None
    }

    /// Opens a view of `gadget`. Its messages go to `sink`. In memory, as
    /// the calls of the returned [`ViewHandle`] are.
    fn open_view(
        &self,
        gadget: &GadgetId,
        request: OpenView,
        sink: ViewSink,
    ) -> Result<Box<dyn ViewHandle>, OpenRefused>;
}
