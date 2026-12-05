// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the launcher UI needs from the host, and nothing GPUI-specific.
//!
//! The types mirror the host's search protocol (`torchsnap_core::commands::types`)
//! in the shape the UI consumes: match positions are char indices, the
//! actions are the filled slots only, and post actions the launcher cannot
//! show (settings windows) are folded into the ones it can.

use std::path::PathBuf;
use std::sync::Arc;

use torchsnap_core::error::SharedError;
use torchsnap_core::gadgets::UserStamp;

use crate::views::activation::UserActivation;
use torchsnap_core::image_pool::DecodeSource;

/// The fixed action slots of an entry (ADR 0055). The slot alone decides
/// the key that runs an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionSlot {
    Primary,
    Secondary,
    Copy,
    Reveal,
    Delete,
    OpenSettings,
}

/// One filled slot. `label` is the gadget's own label; without one the UI
/// falls back to the slot's default label or the entry title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub slot: ActionSlot,
    pub label: Option<String>,
    /// Running it cannot be undone; the launcher asks first when the user
    /// turned that on.
    pub destructive: bool,
}

impl Action {
    pub fn labeled(slot: ActionSlot, label: impl Into<String>) -> Self {
        Self {
            slot,
            label: Some(label.into()),
            destructive: false,
        }
    }

    pub fn unlabeled(slot: ActionSlot) -> Self {
        Self {
            slot,
            label: None,
            destructive: false,
        }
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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EntryIcon {
    /// A Heroicons outline icon by kebab-case name, drawn by the UI.
    HeroIcon(String),
    /// An image file the backend can read, such as a cached app icon.
    AssetIcon(PathBuf),
    /// A single emoji, drawn as text.
    Emoji(String),
    /// A `data:image/...;base64,` URL that carries the image itself.
    DataUrl(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcedEntry {
    /// The gadget that produced the entry. Together with `id` it addresses
    /// the entry for `LauncherPort::execute`.
    pub source: String,
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<EntryIcon>,
    pub score: u32,
    /// Char indices into `title` that the query matched.
    pub title_positions: Vec<usize>,
    /// Char indices into `subtitle` that the query matched.
    pub subtitle_positions: Vec<usize>,
    /// Filled slots in the order the host sent them; the footer shows the
    /// hints in this order.
    pub actions: Vec<Action>,
}

/// The content of an inline view: the display tree a gadget drew, as the
/// host's validator passed it, with the icons the launcher can draw.
/// Highlights of a text are char indices into it, like a row's matches.
pub type InlineContent = torchsnap_gadget_ui::model::ValidNode<EntryIcon>;

/// The one gadget-drawn view above the rows (ADR 0120). It is a stop of
/// the selection like a row, with its own actions.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineView {
    /// The gadget that drew it. With `key` and `serial` it addresses the
    /// view for `LauncherPort::execute_inline`.
    pub owner: String,
    pub key: String,
    /// Names this showing of the view: an action of an earlier view the
    /// key press meant runs nothing.
    pub serial: u64,
    pub title: String,
    pub score: u32,
    /// Filled slots, in slot order.
    pub actions: Vec<Action>,
    pub content: InlineContent,
    /// A gadget's refresh replaced the view the user was looking at.
    pub refreshed: bool,
    /// The host's parse of the content's markdown, by node path. Its
    /// links keep their text and have no target.
    pub markdown: ViewMarkdown,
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
        source: String,
        entries: Vec<SourcedEntry>,
    },
    /// A gadget answered the search again, because it asked for a refresh.
    /// The entries replace the ones of `source`, as a later `Results` does,
    /// but the user did not type anything: the rows may change under their
    /// eyes.
    Refreshed {
        source: String,
        entries: Vec<SourcedEntry>,
    },
    /// The inline view that wins for this search, or `None` when no gadget
    /// offers one. The first one of a search is definitive for it; a later
    /// one replaces it.
    /// Boxed, as a view's tree is far larger than the other messages.
    Inline(Option<Box<InlineView>>),
    /// The host refused something `gadget` sent that the user would have
    /// seen, such as an inline view that breaks a rule. `text` says why.
    Note { gadget: String, text: String },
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
    /// End the process (the "Quit Torchsnap" entry).
    Quit,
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

/// A gadget's view as the host's validator passed it, with the icons the
/// launcher can draw.
pub type ViewTree = torchsnap_gadget_ui::model::ValidView<EntryIcon>;

/// The image bytes an open view's session holds, by the source an image
/// node names: bytes the view sent under a key, or a file of its package.
pub type ViewImages =
    Arc<std::collections::HashMap<torchsnap_gadget_ui::model::ImageSource, Arc<[u8]>>>;

/// The parsed markdown of a view's newest tree, by the markdown node's
/// path. The renderer draws these documents and never parses a source.
pub type ViewMarkdown = Arc<std::collections::HashMap<String, Arc<torchsnap_markdown::Document>>>;

/// Where a query goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// No prefix matched: every gadget searches.
    Plain,
    /// Behind `prefix`, the gadget's search answers alone.
    Search { gadget: String, prefix: String },
    /// Behind `prefix`, the launcher shows the gadget's view `view`.
    View {
        gadget: String,
        view: String,
        prefix: String,
    },
}

/// One open view: the gadget and the session id the host minted for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ViewSession {
    pub gadget: String,
    pub id: u64,
}

/// What opens a view.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenViewRequest {
    pub gadget: String,
    pub view: String,
    /// Free text from the `open-view` that asked for it.
    pub argument: Option<String>,
    /// The text after the prefix.
    pub query: String,
    /// The interaction that opened it; `None` for a rebuild.
    pub stamp: Option<UserStamp>,
    /// The view stack went back to the view, which opens again from its
    /// gadget's state.
    pub rebuild: bool,
    /// The item the view had selected when the stack left it: a long list
    /// opens around it, so its first window holds the item.
    pub remembered: Option<String>,
}

/// The part of a view's long list the launcher needs: items
/// `start..start + count`, counted over the whole list, a page or so
/// around the `visible` ones, with the key it has `selected`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewWindow {
    pub start: u32,
    pub count: u32,
    pub selected: Option<String>,
    pub visible: std::ops::Range<u32>,
}

/// Why the host opened no view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewRefused {
    /// The gadget holds the most sessions it may.
    TooMany,
    /// A session of the gadget is open already.
    AlreadyOpen,
    /// The gadget does not run.
    Closed,
    NoSuchView,
}

/// What the launcher tells an open view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewInput {
    /// The text after the prefix changed.
    Query(String),
    /// The resting selection moved to an item or the inline, by key.
    Selected(Option<String>),
}

/// Which call of the view an update answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewEntry {
    /// The open the user asked for.
    OpenUser,
    /// The open of a view the stack went back to.
    Rebuild,
    Update,
}

/// Why a view's session ended without the launcher closing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewEnd {
    /// The gadget crashed.
    Crashed,
    /// The gadget was turned off, or the app quits.
    Disabled,
    /// The host failed in the session's call.
    Failed,
}

/// What an open view reports.
#[derive(Debug, Clone)]
pub enum ViewMessage {
    /// A call of the view ended.
    Update {
        session: u64,
        /// Grows with every new tree; an activation names it.
        version: u64,
        /// The new tree; `None` when it did not change, was refused or the
        /// call failed.
        tree: Option<Arc<ViewTree>>,
        /// Why the host refused the tree the call sent.
        refused: Option<String>,
        /// The error the view's call returned; the session stays open.
        failed: Option<String>,
        /// The highest number of the inputs the call took.
        covered: u64,
        effects: Vec<torchsnap_gadget_ui::Effect>,
        /// The newest interaction among the call's inputs.
        stamp: Option<UserStamp>,
        /// The gadget made the change on its own, a timer or a `notify`
        /// say, also beside the user's events; the launcher holds it to
        /// the dwell.
        gadget_initiated: bool,
        entry: ViewEntry,
        /// The view wants to hear where the selection rests.
        subscribes_selection: bool,
        /// Every image the session holds now; bytes can arrive with an
        /// update that brings no new tree.
        images: ViewImages,
        /// The parsed markdown of the newest tree. The `n`th link of a
        /// document, counting in reading order, opens by
        /// [`LauncherPort::open_view_link`] at `<node path>#link<n>`.
        markdown: ViewMarkdown,
    },
    /// The view did not open.
    Failed {
        session: u64,
        reason: String,
    },
    Ended {
        session: u64,
        reason: ViewEnd,
    },
}

/// Receives an open view's messages in the order the host sent them, on
/// whatever thread the backend sends from.
pub type ViewSink = Box<dyn Fn(ViewMessage) + Send + Sync>;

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

    /// Runs the action in `slot` of the entry `source`/`entry_id` from the
    /// latest search. The footer shows the error, chain on one line,
    /// after `"<title> failed: "`.
    ///
    /// `stamp` is the user interaction that ran the action: the key press
    /// or click, numbered when it happened. The gadget lends it to the
    /// requests the action starts.
    fn execute(
        &self,
        source: &str,
        entry_id: &str,
        slot: ActionSlot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError>;

    /// Runs the action in `slot` of the inline view `owner`/`key` shown as
    /// `serial`. A view that is no longer the one the host holds runs
    /// nothing and keeps the launcher open. Errors and `stamp` as for
    /// [`execute`](Self::execute).
    fn execute_inline(
        &self,
        owner: &str,
        key: &str,
        serial: u64,
        slot: ActionSlot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError>;

    /// The encoded image behind an `EntryIcon::AssetIcon` or `DataUrl`. `None` when it
    /// cannot be read; the row then shows the fallback icon.
    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes>;

    /// Whether the host itself encoded the image behind `icon`: a file
    /// below the root of core's icon cache. `LauncherJobs` decodes such an
    /// icon on core's pool, and every other icon on the image pool, since a
    /// gadget can name any file.
    ///
    /// The check is lexical, with no file system access: it runs on the
    /// main thread, where a stat of a slow or hung mount would block the
    /// UI, and only the host writes below the cache root, so a path cannot
    /// be made to lead out of it except by `..` or `.`, which fail the
    /// check.
    fn is_host_icon(&self, _icon: &EntryIcon) -> bool {
        false
    }

    /// The share of the image pool whose turn the decode of `icon` takes:
    /// by default the gadget `owner` whose row shows it. A port that knows
    /// a website's favicon by its path names the website instead.
    fn decode_source(&self, owner: &str, _icon: &EntryIcon) -> DecodeSource {
        DecodeSource::Gadget(owner.to_owned())
    }

    // The view calls change the host's session table and return; none
    // waits on a gadget, so the launcher makes them on the main thread in
    // the order of the user's input.

    /// Where `query` goes. In memory.
    fn route(&self, _query: &str) -> Route {
        Route::Plain
    }

    /// The prefix `gadget`'s view `view` declares, whether or not it
    /// routes to the view. In memory.
    fn view_prefix(&self, _gadget: &str, _view: &str) -> Option<String> {
        None
    }

    /// Opens a view. Its messages go to `sink`.
    fn open_view(
        &self,
        request: OpenViewRequest,
        sink: ViewSink,
    ) -> Result<ViewSession, ViewRefused>;

    /// Tells an open view what changed and returns the input's number,
    /// `None` when the session is gone.
    fn send(
        &self,
        session: &ViewSession,
        input: ViewInput,
        stamp: Option<UserStamp>,
    ) -> Option<u64>;

    /// Runs the action in `slot` of the stop at `path` of the view's tree
    /// `version`, as the user's key press or click `activation` asked.
    /// `false` when the host dropped it: the version, the action or the
    /// session is gone.
    fn activate(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: ActionSlot,
        activation: UserActivation,
    ) -> bool;

    /// The launcher painted the view's tree `version`.
    fn report_painted(&self, session: &ViewSession, version: u64);

    /// The launcher needs `window` of the view's long list; the host asks
    /// the view for it on its next call. A port without windowed lists
    /// ignores it.
    fn collection_window(&self, _session: &ViewSession, _window: ViewWindow) {}

    /// Opens the markdown link at `path` (`<node path>#link<n>`) of the
    /// view's tree `version`, as the user's click or key press
    /// `activation` asked, if the gadget may open its scheme. `false` when
    /// the host dropped it: the version, the link or the session is gone,
    /// or the scheme is not the gadget's to open.
    fn open_view_link(
        &self,
        _session: &ViewSession,
        _version: u64,
        _path: &str,
        _activation: UserActivation,
    ) -> bool {
        false
    }

    /// Ends the view's session.
    fn close(&self, session: &ViewSession);
}
