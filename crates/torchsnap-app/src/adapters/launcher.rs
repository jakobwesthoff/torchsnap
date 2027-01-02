// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The real host: `torchsnap-gadget-host`'s gadget host and `torchsnap-gadget-services`'s favicon store behind the launcher's `LauncherPort` trait.
//!
//! Searches run on the core's tokio runtime. Their messages are converted
//! to the UI's types on the way out: filled slots become actions, and
//! the core's post actions become the launcher's `PostAction`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use torchsnap_ui_kit::Slot;

use torchsnap_base::error::SharedError;
use torchsnap_base::runtime;
use torchsnap_gadget_host::GadgetHost;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::gadget_source::source_registry::GadgetSourceRegistry;
use torchsnap_gadget_services::host_api::commands::types as core_types;
use torchsnap_gadget_services::host_api::entry_icon::{EntryIcon, GadgetAssetPath};
use torchsnap_gadget_services::host_api::sinks::{ResultSink, SinkClosed};
use torchsnap_gadget_services::images::image_pool;
use torchsnap_gadget_services::network::website_metadata::favicon_ref::FaviconRef;
use torchsnap_gadget_services::network::website_metadata::favicon_store::FaviconStore;

use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::host_api::views::{self as core_views, SessionId, UiEvent};

use crate::logging::view_trace::{self, Detail, Step};
use crate::ports::activation::UserActivation;
use crate::ports::launcher::{
    Action, CollectionExcerpt, IconBytes, InlineView, LauncherPort, OpenRefused, OpenView,
    PostAction, Route, SearchHandle, SearchMessage, SearchSink, ViewAsk, ViewHandle, ViewInput,
    ViewSink,
};
use crate::services::gadget_icon;

pub struct CoreLauncher {
    host: Arc<GadgetHost>,
    favicons: Arc<FaviconStore>,
    registry: GadgetSourceRegistry,
}

impl CoreLauncher {
    pub fn new(
        host: Arc<GadgetHost>,
        favicons: Arc<FaviconStore>,
        registry: GadgetSourceRegistry,
    ) -> Self {
        Self {
            host,
            favicons,
            registry,
        }
    }
}

impl LauncherPort for CoreLauncher {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancelled_in_search = Arc::clone(&cancelled);
        // A closed sink tells the host to stop delivering; the host drops
        // what an older search still produces.
        let forward = move |message: core_types::SearchMessage| -> Result<(), SinkClosed> {
            if cancelled_in_search.load(Ordering::Relaxed) {
                return Err(SinkClosed);
            }
            sink(convert_message(message));
            Ok(())
        };
        let core_sink: Arc<dyn ResultSink> = Arc::new(forward);
        let handle_sink = Arc::clone(&core_sink);
        // Begun on the caller's thread, so the searches are in the order of
        // the keystrokes. The runtime drives their tasks in any order.
        let search = self.host.begin_search(core_sink);
        let host = Arc::clone(&self.host);
        runtime::handle().spawn(async move {
            host.run_search(search, &query).await;
        });
        // The host forgets the search with its handle, so a gadget's
        // later refresh has nowhere to go.
        let host = Arc::clone(&self.host);
        SearchHandle::new(move || {
            cancelled.store(true, Ordering::Relaxed);
            host.end_search(&handle_sink);
        })
    }

    fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError> {
        let answer = self
            .host
            .execute(entry, slot, Some(stamp))
            .map_err(SharedError::from)?;
        post_action(answer)
    }

    fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError> {
        let answer = self
            .host
            .execute_inline(owner, key, serial, slot, Some(stamp))
            .map_err(SharedError::from)?;
        post_action(answer)
    }

    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
        icon_bytes_of(icon, &self.favicons, &self.registry)
    }

    fn decode_source(&self, owner: &GadgetId, icon: &EntryIcon) -> image_pool::DecodeSource {
        favicon_source(icon, &self.favicons)
            .unwrap_or_else(|| image_pool::DecodeSource::Gadget(owner.clone()))
    }

    fn route(&self, query: &str) -> Route {
        self.host.route(query)
    }

    fn view_prefix(&self, gadget: &GadgetId, view: &str) -> Option<String> {
        self.host.view_prefix(gadget, view)
    }

    fn open_view(
        &self,
        gadget: &GadgetId,
        request: OpenView,
        sink: ViewSink,
    ) -> Result<Box<dyn ViewHandle>, OpenRefused> {
        open_core_view(&self.host, gadget, request, sink)
    }
}

/// A favicon's share of the image pool: its website's, by host, so a
/// website whose icons hang the decoder holds one turn however many
/// favicons it serves and whichever gadget shows them. A favicon the store
/// has not learned in this process takes the share of its stored file.
/// `None` for any other icon.
fn favicon_source(icon: &EntryIcon, favicons: &FaviconStore) -> Option<image_pool::DecodeSource> {
    let EntryIcon::Favicon(favicon) = icon else {
        return None;
    };
    Some(
        favicons
            .website_of(favicon.key())
            .unwrap_or_else(|| image_pool::DecodeSource::Website(favicon.to_string())),
    )
}

// =========================================================
// Icon files
// =========================================================

/// The checked image behind `icon`, read from wherever it lives.
/// `None` when there is none, with a log record when the file is there
/// but refused.
fn icon_bytes_of(
    icon: &EntryIcon,
    favicons: &FaviconStore,
    registry: &GadgetSourceRegistry,
) -> Option<IconBytes> {
    let bytes = match icon {
        EntryIcon::Data(url) => gadget_icon::data_url_bytes(url.as_str()),
        EntryIcon::GadgetFile { gadget, path } => gadget_asset_bytes(registry, gadget, path),
        EntryIcon::Favicon(favicon) => read_limited(&resolve_favicon(favicons, favicon)?),
        EntryIcon::Cached(cached) => read_limited(cached.path()),
        EntryIcon::Hero(_) | EntryIcon::Emoji(_) | EntryIcon::Template(_) => None,
    }?;
    gadget_icon::checked_icon(&bytes)
}

/// The cached file of a favicon, if the store still holds it.
fn resolve_favicon(favicons: &FaviconStore, favicon: &FaviconRef) -> Option<PathBuf> {
    favicons
        .resolve(favicon.key(), favicon.extension())
        .map(PathBuf::from)
}

/// A file's bytes, unless it is longer than an icon may be. The limit
/// keeps a path that names a huge file from being read whole.
fn read_limited(path: impl AsRef<Path>) -> Option<Vec<u8>> {
    use std::io::Read as _;

    let path = path.as_ref();
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .inspect_err(|error| log::debug!(path:% = path.display(), reason:% = error; "Could not open the icon file {}: {error}", path.display()))
        .ok()?
        .take(gadget_icon::MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .inspect_err(|error| log::debug!(path:% = path.display(), reason:% = error; "Could not read the icon file {}: {error}", path.display()))
        .ok()?;
    Some(bytes)
}

/// The file at `path` inside the source of `gadget`. The source refuses a
/// path or a link that leaves the gadget.
fn gadget_asset_bytes(
    registry: &GadgetSourceRegistry,
    gadget: &GadgetId,
    path: &GadgetAssetPath,
) -> Option<Vec<u8>> {
    let source = registry.get(gadget)?;
    let path = path.as_str();
    // An icon is held in memory and checked against its own limit, so
    // the read stops there instead of decompressing a file of any size.
    source
        .read_file_capped(path, gadget_icon::MAX_FILE_BYTES as u64)
        .inspect_err(|error| {
            log::warn!(gadget:% = gadget, path:% = path, reason:% = format_args!("{error:#}"); "Could not read the icon file {path}: {error:#}");
        })
        .ok()
}

// =========================================================
// Conversion from the core's types
// =========================================================

/// The launcher's form of what an action answered. A failure shows in the
/// footer like any action error.
fn post_action(answer: core_types::ActionAnswer) -> Result<PostAction, SharedError> {
    use core_types::ActionAnswer;
    match answer {
        ActionAnswer::KeepOpen => Ok(PostAction::KeepOpen),
        ActionAnswer::Dismiss => Ok(PostAction::Dismiss),
        ActionAnswer::OpenView(request) => Ok(PostAction::OpenView(ViewAsk {
            view: request.view,
            argument: request.argument,
            query: request.query.unwrap_or_default(),
        })),
        ActionAnswer::Failed(text) => Err(SharedError::msg(text)),
    }
}

fn convert_message(message: core_types::SearchMessage) -> SearchMessage {
    match message {
        core_types::SearchMessage::SearchResults {
            source, entries, ..
        } => SearchMessage::Results { source, entries },
        core_types::SearchMessage::Refreshed { source, entries } => {
            SearchMessage::Refreshed { source, entries }
        }
        core_types::SearchMessage::Done => SearchMessage::Done,
        core_types::SearchMessage::Inline(view) => {
            SearchMessage::Inline(view.map(|view| Box::new(convert_inline(view))))
        }
        core_types::SearchMessage::Note { gadget, text } => SearchMessage::Note { gadget, text },
    }
}

fn convert_inline(view: core_types::InlineView) -> InlineView {
    // The host keeps its own handle on the offer, so this copies it once,
    // for the launcher's own types.
    let offer = Arc::unwrap_or_clone(view.offer);
    InlineView {
        owner: offer.owner,
        key: offer.key,
        serial: view.serial,
        title: offer.title,
        score: offer.score,
        actions: Action::filled(&offer.actions),
        content: offer.content,
        icons: offer.icons,
        refreshed: view.refreshed,
        markdown: offer.markdown,
        images: Arc::new(offer.images),
    }
}

fn ui_event(input: ViewInput) -> UiEvent {
    match input {
        ViewInput::Query(query) => UiEvent::Query(query),
        ViewInput::Selected(selection) => UiEvent::Selected(selection),
    }
}

/// An open view session of the real host.
struct CoreView {
    host: Arc<GadgetHost>,
    gadget: GadgetId,
    id: SessionId,
}

impl ViewHandle for CoreView {
    fn gadget(&self) -> &GadgetId {
        &self.gadget
    }

    fn id(&self) -> SessionId {
        self.id
    }

    fn send(&self, input: ViewInput, stamp: Option<UserStamp>) -> Option<u64> {
        self.host
            .send_view(&self.gadget, self.id, ui_event(input), stamp)
    }

    fn activate(&self, version: u64, path: &str, slot: Slot, activation: UserActivation) -> bool {
        self.host.activate_view(
            &self.gadget,
            self.id,
            version,
            path,
            slot,
            activation.stamp(),
        )
    }

    fn report_painted(&self, version: u64) {
        self.host
            .report_view_painted(&self.gadget, self.id, version);
    }

    fn want_excerpt(&self, excerpt: CollectionExcerpt) {
        self.host.want_view_excerpt(&self.gadget, self.id, excerpt);
    }

    fn open_link(
        &self,
        version: u64,
        path: &str,
        index: usize,
        activation: UserActivation,
    ) -> bool {
        match self.host.open_view_link(
            &self.gadget,
            self.id,
            version,
            path,
            index,
            activation.stamp(),
        ) {
            Ok(_) => true,
            Err(refused) => {
                log::debug!(index = index, path:% = path, reason:% = refused; "Did not open link {index} of {path}: {refused}");
                false
            }
        }
    }

    fn dismiss(&self, version: u64, path: &str, activation: UserActivation) -> bool {
        self.host
            .dismiss_view_overlay(&self.gadget, self.id, version, path, activation.stamp())
    }
}

impl Drop for CoreView {
    fn drop(&mut self) {
        // The host looks the session up, so one that ended meanwhile is
        // left alone; its id is never minted again.
        self.host.close_view(&self.gadget, self.id);
    }
}

/// Opens a view on `host` and hands back the handle that both windows hold
/// it by. The session's messages go to `sink`.
pub(super) fn open_core_view(
    host: &Arc<GadgetHost>,
    gadget: &GadgetId,
    request: OpenView,
    sink: ViewSink,
) -> Result<Box<dyn ViewHandle>, OpenRefused> {
    let (core_sink, messages) = tokio::sync::mpsc::unbounded_channel();
    let id = host.open_view(gadget, request, core_sink)?;
    forward_view_messages(messages, sink);
    Ok(Box::new(CoreView {
        host: Arc::clone(host),
        gadget: gadget.clone(),
        id,
    }))
}

/// Hands a session's messages to `sink` in the order the lane sent them.
/// The lane drops its end when the session is gone, which ends the task.
fn forward_view_messages(
    mut messages: tokio::sync::mpsc::UnboundedReceiver<core_views::ViewMessage>,
    sink: ViewSink,
) {
    runtime::handle().spawn(async move {
        while let Some(message) = messages.recv().await {
            view_trace::record(Step::LaneReplied, || Detail {
                version: match &message {
                    core_views::ViewMessage::Update { version, .. } => Some(*version),
                    _ => None,
                },
                ..Detail::default()
            });
            sink(message);
        }
    });
}

#[cfg(test)]
#[path = "launcher_tests.rs"]
pub(crate) mod tests;
