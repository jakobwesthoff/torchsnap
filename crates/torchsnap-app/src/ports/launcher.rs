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

use torchsnap_core::error::SharedError;
use torchsnap_core::gadgets::UserStamp;
use torchsnap_core::runtime::DecodeSource;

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
}

impl Action {
    pub fn labeled(slot: ActionSlot, label: impl Into<String>) -> Self {
        Self {
            slot,
            label: Some(label.into()),
        }
    }

    pub fn unlabeled(slot: ActionSlot) -> Self {
        Self { slot, label: None }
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
pub type InlineContent = torchsnap_gadget_ui::ui::ValidNode<EntryIcon>;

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
    Inline(Option<InlineView>),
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostAction {
    /// Hide the launcher and reset it.
    Dismiss,
    /// Leave the launcher as it is.
    KeepOpen,
    /// End the process (the "Quit Torchsnap" entry).
    Quit,
    /// A gadget asked for a custom view, which the launcher cannot show
    /// yet. The footer says so.
    ViewUnavailable,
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
}
