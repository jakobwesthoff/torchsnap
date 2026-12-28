// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The real host: `torchsnap-gadget-host`'s gadget host and `torchsnap-gadget-services`'s favicon store behind the launcher's `LauncherPort` trait.
//!
//! Searches run on the core's tokio runtime. Their messages are converted
//! to the UI's types on the way out: filled slots become actions, and
//! the core's post actions become the launcher's `PostAction`.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use torchsnap_ui_kit::{Icon, Slot};

use torchsnap_base::error::SharedError;
use torchsnap_base::runtime;
use torchsnap_gadget_host::GadgetHost;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::gadget_source::source_registry::GadgetSourceRegistry;
use torchsnap_gadget_services::host_api::commands::types::{
    self as core_types, Effect, ResultSource,
};
use torchsnap_gadget_services::host_api::host::HostServices;
use torchsnap_gadget_services::host_api::sinks::{ResultSink, SinkClosed};
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::images::image_pool;
use torchsnap_gadget_services::network::website_metadata::favicon_store::FaviconStore;
use torchsnap_gadget_services::network::website_metadata::favicon_url::{
    HOST_FAVICON_SCHEME, parse_host_favicon_url,
};

use torchsnap_gadget_services::host_api::views::{
    self as core_views, OpenRefused, SessionId, UiEvent,
};

use crate::ports::launcher::{
    Action, IconBytes, InlineView, LauncherPort, OpenViewRequest, PostAction, Route, SearchHandle,
    SearchMessage, SearchSink, SourcedEntry, ViewAsk, ViewExcerpt, ViewInput, ViewMessage,
    ViewSession, ViewSink,
};
use crate::shared::gadget_icon;
use crate::view_trace::{self, Detail, Step};

pub struct CoreLauncher {
    host: Arc<GadgetHost>,
    services: Arc<dyn HostServices>,
    favicons: Arc<FaviconStore>,
    /// The cache the host writes the icons of apps and System Settings
    /// panes into.
    icon_cache: Arc<IconCache>,
    registry: GadgetSourceRegistry,
}

/// The scheme under which the core rewrites a gadget-relative
/// `AssetIcon` path: `torchsnap-gadget://localhost/<gadget id>/<path>`.
const GADGET_ASSET_SCHEME: &str = "torchsnap-gadget://";

impl CoreLauncher {
    pub fn new(
        host: Arc<GadgetHost>,
        services: Arc<dyn HostServices>,
        favicons: Arc<FaviconStore>,
        icon_cache: Arc<IconCache>,
        registry: GadgetSourceRegistry,
    ) -> Self {
        Self {
            host,
            services,
            favicons,
            icon_cache,
            registry,
        }
    }
}

impl LauncherPort for CoreLauncher {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancelled_in_search = Arc::clone(&cancelled);
        // A closed sink tells the host to stop delivering; the host's
        // entry store drops what an older search still produces.
        let forward = move |message: core_types::SearchMessage| -> Result<(), SinkClosed> {
            if cancelled_in_search.load(Ordering::Relaxed) {
                return Err(SinkClosed);
            }
            if let Some(message) = convert_message(message) {
                sink(message);
            }
            Ok(())
        };
        let core_sink: Arc<dyn ResultSink> = Arc::new(forward);
        let handle_sink = Arc::clone(&core_sink);
        let host = Arc::clone(&self.host);
        runtime::handle().spawn(async move {
            host.search(&query, core_sink).await;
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
        stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, SharedError> {
        let effects = self
            .host
            .execute(entry, slot, Some(stamp), self.services.as_ref())
            .map_err(SharedError::from)?;
        convert_effects(&effects).map_err(SharedError::msg)
    }

    fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, SharedError> {
        let effects = self
            .host
            .execute_inline(
                owner,
                key,
                serial,
                slot,
                Some(stamp),
                self.services.as_ref(),
            )
            .map_err(SharedError::from)?;
        convert_effects(&effects).map_err(SharedError::msg)
    }

    fn icon_bytes(&self, icon: &Icon) -> Option<IconBytes> {
        icon_bytes_of(icon, &self.favicons, &self.registry)
    }

    fn is_host_icon(&self, icon: &Icon) -> bool {
        matches!(icon, Icon::AssetIcon(path) if is_below(Path::new(path), self.icon_cache.root()))
    }

    fn decode_source(&self, owner: &GadgetId, icon: &Icon) -> image_pool::DecodeSource {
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
        request: OpenViewRequest,
        sink: ViewSink,
    ) -> Result<ViewSession, OpenRefused> {
        let (core_sink, messages) = tokio::sync::mpsc::unbounded_channel();
        let gadget = request.gadget.clone();
        let id = self
            .host
            .open_view(&gadget, core_open(request), core_sink)?;
        forward_view_messages(messages, sink);
        Ok(ViewSession { gadget, id: id.0 })
    }

    fn send(
        &self,
        session: &ViewSession,
        input: ViewInput,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> Option<u64> {
        self.host.send_view(
            &session.gadget,
            SessionId(session.id),
            ui_event(input),
            stamp,
        )
    }

    fn activate(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: Slot,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        self.host.activate_view(
            &session.gadget,
            SessionId(session.id),
            version,
            path,
            slot,
            activation.stamp(),
        )
    }

    fn report_painted(&self, session: &ViewSession, version: u64) {
        self.host
            .report_view_painted(&session.gadget, SessionId(session.id), version);
    }

    fn collection_excerpt(&self, session: &ViewSession, excerpt: ViewExcerpt) {
        self.host.want_view_excerpt(
            &session.gadget,
            SessionId(session.id),
            core_excerpt(excerpt),
        );
    }

    fn open_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        index: usize,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        match self.host.open_view_link(
            &session.gadget,
            SessionId(session.id),
            version,
            path,
            index,
            activation.stamp(),
        ) {
            Ok(_) => true,
            Err(refused) => {
                log::debug!("the host did not open link {index} of {path}: {refused}");
                false
            }
        }
    }

    fn dismiss_view(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        self.host.dismiss_view_overlay(
            &session.gadget,
            SessionId(session.id),
            version,
            path,
            activation.stamp(),
        )
    }

    fn close(&self, session: &ViewSession) {
        self.host.close_view(&session.gadget, SessionId(session.id));
    }
}

/// A favicon's share of the image pool: its website's, by host, so a
/// website whose icons hang the decoder holds one turn however many
/// favicons it serves and whichever gadget shows them. A favicon the store
/// has not learned in this process takes the share of its stored file.
/// `None` for any other icon.
fn favicon_source(icon: &Icon, favicons: &FaviconStore) -> Option<image_pool::DecodeSource> {
    let Icon::AssetIcon(path) = icon else {
        return None;
    };
    let stored = path.strip_prefix(HOST_FAVICON_SCHEME)?;
    let website = parse_host_favicon_url(path).and_then(|(key, _)| favicons.website_of(key));
    Some(website.unwrap_or_else(|| image_pool::DecodeSource::Website(stored.to_owned())))
}

/// Whether `path` names something below `root`, judged by its components
/// alone. `strip_prefix` compares whole components, so `<root>-evil/x` is
/// not below `<root>`; a `.` or `..` segment anywhere fails the check,
/// since `Path::components` would drop the one and keep the other.
fn is_below(path: &Path, root: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(root) else {
        return false;
    };
    path.is_absolute()
        && rest.components().next().is_some()
        && path
            .as_os_str()
            .as_encoded_bytes()
            .split(|byte| *byte == b'/')
            .all(|segment| segment != b"." && segment != b"..")
}

// =========================================================
// Icon files
// =========================================================

/// The checked image behind `icon`, read from wherever it lives.
/// `None` when there is none, with a log record when the file is there
/// but refused.
fn icon_bytes_of(
    icon: &Icon,
    favicons: &FaviconStore,
    registry: &GadgetSourceRegistry,
) -> Option<IconBytes> {
    let bytes = match icon {
        Icon::DataUrl(url) => gadget_icon::data_url_bytes(url),
        Icon::AssetIcon(path) => {
            if path.starts_with(HOST_FAVICON_SCHEME) {
                read_limited(&resolve_favicon(favicons, path)?)
            } else if let Some(rest) = path.strip_prefix(GADGET_ASSET_SCHEME) {
                gadget_asset_bytes(registry, rest)
            } else if path.contains("://") {
                None
            } else {
                read_limited(path)
            }
        }
        Icon::HeroIcon(_) | Icon::Emoji(_) | Icon::AppIcon(_) => None,
    }?;
    gadget_icon::checked_icon(&bytes)
}

/// The cached file of a host favicon URL. A gadget can write any text
/// behind the scheme: only a URL of the shape the website metadata
/// service issues reaches the cache.
fn resolve_favicon(favicons: &FaviconStore, url: &str) -> Option<String> {
    let (key, extension) = parse_host_favicon_url(url)?;
    favicons.resolve(key, extension)
}

/// A file's bytes, unless it is longer than an icon may be. The limit
/// keeps a path that names a huge file from being read whole.
fn read_limited(path: &str) -> Option<Vec<u8>> {
    use std::io::Read as _;

    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .inspect_err(|error| log::debug!("cannot open the icon file {path}: {error}"))
        .ok()?
        .take(gadget_icon::MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .inspect_err(|error| log::debug!("cannot read the icon file {path}: {error}"))
        .ok()?;
    Some(bytes)
}

/// The file `localhost/<gadget id>/<path>` names inside the gadget's
/// source. The source refuses a path that is absolute or leaves the
/// gadget.
fn gadget_asset_bytes(registry: &GadgetSourceRegistry, rest: &str) -> Option<Vec<u8>> {
    let (id, path) = rest.strip_prefix("localhost/")?.split_once('/')?;
    // The lock is released before the read: a source may be slow.
    let source = registry
        .read()
        // Entries are inserted whole, so a poisoned map is intact.
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(id)
        .cloned()?;
    // An icon is held in memory and checked against its own limit, so
    // the read stops there instead of decompressing a file of any size.
    source
        .read_file_capped(path, gadget_icon::MAX_FILE_BYTES as u64)
        .inspect_err(|error| log::warn!("reading the icon file {path} of {id} failed: {error:#}"))
        .ok()
}

// =========================================================
// Conversion from the core's types
// =========================================================

/// Fold the effects the host leaves for the launcher into the one answer
/// it acts on. Quit and the settings windows already ran through the
/// host services when the core hands the effects over. A request for a
/// view wins over `Dismiss`, so the user learns why nothing opened.
///
/// The first `show-message` of a result action is the action's failure,
/// which the launcher shows in the footer like any action error. A
/// `Dismiss` closes the launcher and leaves no footer, so the message is
/// dropped then.
///
/// The host hands over only what the launcher acts on and drops the rest
/// with a record that names the gadget. What this fold ignores anyway is
/// logged once per kind with its count.
fn convert_effects(effects: &[Effect]) -> Result<PostAction, String> {
    let mut answer = PostAction::KeepOpen;
    let mut view_requested: Option<ViewAsk> = None;
    let mut failure: Option<&str> = None;
    let mut ignored: Vec<(&'static str, usize)> = Vec::new();
    for effect in effects {
        match effect {
            // The first view asked for wins.
            Effect::OpenView(request) if view_requested.is_none() => {
                view_requested = Some(ViewAsk {
                    view: request.view.clone(),
                    argument: request.argument.clone(),
                    query: request.query.clone().unwrap_or_default(),
                });
            }
            Effect::Dismiss => answer = PostAction::Dismiss,
            Effect::ShowMessage(text) if failure.is_none() => failure = Some(text),
            other => match ignored.iter_mut().find(|(name, _)| *name == other.name()) {
                Some((_, count)) => *count += 1,
                None => ignored.push((other.name(), 1)),
            },
        }
    }
    for (name, count) in ignored {
        log::warn!("Dropped {count} {name} effect(s): the launcher cannot show them");
    }
    if let Some(ask) = view_requested {
        warn_unused_failure(failure);
        return Ok(PostAction::OpenView(ask));
    }
    match (answer, failure) {
        (PostAction::KeepOpen, Some(text)) => Err(text.to_owned()),
        (answer, failure) => {
            warn_unused_failure(failure);
            Ok(answer)
        }
    }
}

/// Writes the warn for a message that no footer shows.
fn warn_unused_failure(failure: Option<&str>) {
    if failure.is_some() {
        log::warn!("Dropped the show-message effect: the launcher cannot show it");
    }
}

fn convert_message(message: core_types::SearchMessage) -> Option<SearchMessage> {
    match message {
        core_types::SearchMessage::SearchResults {
            source, entries, ..
        } => Some(SearchMessage::Results {
            source: match source {
                ResultSource::Catalog => "catalog".to_owned(),
                ResultSource::Gadget { id } => id.to_string(),
            },
            entries: entries.into_iter().map(convert_entry).collect(),
        }),
        core_types::SearchMessage::Refreshed { source, entries } => {
            Some(SearchMessage::Refreshed {
                source: source.to_string(),
                entries: entries.into_iter().map(convert_entry).collect(),
            })
        }
        core_types::SearchMessage::Done => Some(SearchMessage::Done),
        core_types::SearchMessage::Inline(view) => Some(SearchMessage::Inline(
            view.map(|view| Box::new(convert_inline(view))),
        )),
        core_types::SearchMessage::Note { gadget, text } => {
            Some(SearchMessage::Note { gadget, text })
        }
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
        actions: convert_actions(&offer.actions),
        content: offer.content,
        icons: offer.icons,
        refreshed: view.refreshed,
        markdown: offer.markdown,
        images: Arc::new(
            offer
                .images
                .into_iter()
                .map(|(path, bytes)| {
                    (
                        torchsnap_ui_kit::primitives::ImageSource::Asset(path),
                        bytes,
                    )
                })
                .collect(),
        ),
    }
}

/// The filled slots of an entry or an inline view in the launcher's
/// terms; the commands stay with the host.
fn convert_actions(actions: &torchsnap_ui_kit::Actions<String>) -> Vec<Action> {
    actions
        .iter()
        .map(|(slot, action)| Action {
            slot,
            label: action.label.clone(),
            destructive: action.destructive,
        })
        .collect()
}

fn convert_entry(entry: core_types::SourcedEntry) -> SourcedEntry {
    let inner = entry.inner;
    SourcedEntry {
        source: entry.source,
        actions: convert_actions(&inner.actions),
        id: inner.id,
        title: inner.title,
        subtitle: inner.subtitle,
        icon: inner.icon,
        score: inner.score,
        title_positions: inner.title_positions.0,
        subtitle_positions: inner.subtitle_positions.0,
    }
}

fn core_open(request: OpenViewRequest) -> core_views::OpenView {
    core_views::OpenView {
        surface: Default::default(),
        view: request.view,
        argument: request.argument,
        query: request.query,
        stamp: request.stamp,
        rebuild: request.rebuild,
        remembered: request.remembered,
    }
}

fn core_excerpt(excerpt: ViewExcerpt) -> core_views::CollectionExcerpt {
    core_views::CollectionExcerpt {
        key_path: excerpt.key_path,
        start: excerpt.start,
        count: excerpt.count,
        selected: excerpt.selected,
        visible: excerpt.visible,
    }
}

fn ui_event(input: ViewInput) -> UiEvent {
    match input {
        ViewInput::Query(query) => UiEvent::Query(query),
        ViewInput::Selected(selection) => UiEvent::Selected(selection),
    }
}

/// Hands a session's messages to `sink` in the order the lane sent them.
/// The lane drops its end when the session is gone, which ends the task.
pub(super) fn forward_view_messages(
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
            sink(convert_view_message(message));
        }
    });
}

fn convert_view_message(message: core_views::ViewMessage) -> ViewMessage {
    match message {
        core_views::ViewMessage::Update {
            session,
            version,
            tree,
            refused,
            failed,
            subscribes_selection,
            covered,
            effects,
            stamp,
            entry,
            gadget_initiated,
            images,
        } => ViewMessage::Update {
            session: session.0,
            version,
            tree,
            refused,
            failed,
            covered,
            effects,
            stamp,
            gadget_initiated,
            entry,
            subscribes_selection,
            images,
        },
        core_views::ViewMessage::Failed { session, reason } => ViewMessage::Failed {
            session: session.0,
            reason,
        },
        core_views::ViewMessage::Ended { session, reason } => ViewMessage::Ended {
            session: session.0,
            reason,
        },
    }
}

#[cfg(test)]
#[path = "launcher_tests.rs"]
pub(crate) mod tests;
