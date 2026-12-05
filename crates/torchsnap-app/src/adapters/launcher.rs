// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The real host: `torchsnap-core`'s gadget host and favicon store behind the launcher's `LauncherPort` trait.
//!
//! Searches run on the core's tokio runtime. Their messages are converted
//! to the UI's types on the way out: UTF-16 match offsets become char
//! indices, filled slots become actions, host-only post actions fold into
//! the two the launcher acts on.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use torchsnap_core::commands::types::{self as core_types, Effect, ResultSource, Slot};
use torchsnap_core::error::SharedError;
use torchsnap_core::gadget_host::GadgetHost;
use torchsnap_core::gadget_source::source_registry::GadgetSourceRegistry;
use torchsnap_core::host::HostServices;
use torchsnap_core::icons::IconCache;
use torchsnap_core::network::website_metadata::favicon_store::FaviconStore;
use torchsnap_core::network::website_metadata::favicon_url::{
    HOST_FAVICON_SCHEME, parse_host_favicon_url,
};
use torchsnap_core::sinks::{ResultSink, SinkClosed};
use torchsnap_core::{image_pool, runtime};

use torchsnap_core::views::{self as core_views, OpenRefused, SessionId, UiEvent};

use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, IconBytes, InlineView, LauncherPort, OpenViewRequest,
    PostAction, Route, SearchHandle, SearchMessage, SearchSink, SourcedEntry, ViewAsk, ViewEnd,
    ViewEntry, ViewInput, ViewMessage, ViewRefused, ViewSession, ViewSink, ViewTree, ViewWindow,
};
use crate::shared::gadget_icon;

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
        source: &str,
        entry_id: &str,
        slot: ActionSlot,
        stamp: torchsnap_core::gadgets::UserStamp,
    ) -> Result<PostAction, SharedError> {
        let effects = self
            .host
            .execute(
                source,
                entry_id,
                core_slot(slot),
                Some(stamp),
                self.services.as_ref(),
            )
            .map_err(SharedError::from)?;
        convert_effects(&effects).map_err(SharedError::msg)
    }

    fn execute_inline(
        &self,
        owner: &str,
        key: &str,
        serial: u64,
        slot: ActionSlot,
        stamp: torchsnap_core::gadgets::UserStamp,
    ) -> Result<PostAction, SharedError> {
        let effects = self
            .host
            .execute_inline(
                owner,
                key,
                serial,
                core_slot(slot),
                Some(stamp),
                self.services.as_ref(),
            )
            .map_err(SharedError::from)?;
        convert_effects(&effects).map_err(SharedError::msg)
    }

    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
        icon_bytes_of(icon, &self.favicons, &self.registry)
    }

    fn is_host_icon(&self, icon: &EntryIcon) -> bool {
        matches!(icon, EntryIcon::AssetIcon(path) if is_below(path, self.icon_cache.root()))
    }

    fn decode_source(&self, owner: &str, icon: &EntryIcon) -> image_pool::DecodeSource {
        favicon_source(icon, &self.favicons)
            .unwrap_or_else(|| image_pool::DecodeSource::Gadget(owner.to_owned()))
    }

    fn route(&self, query: &str) -> Route {
        match self.host.route(query) {
            torchsnap_core::gadget_host::Route::Plain => Route::Plain,
            torchsnap_core::gadget_host::Route::Search { gadget, prefix } => {
                Route::Search { gadget, prefix }
            }
            torchsnap_core::gadget_host::Route::View {
                gadget,
                view,
                prefix,
            } => Route::View {
                gadget,
                view,
                prefix,
            },
        }
    }

    fn view_prefix(&self, gadget: &str, view: &str) -> Option<String> {
        self.host.view_prefix(gadget, view)
    }

    fn open_view(
        &self,
        request: OpenViewRequest,
        sink: ViewSink,
    ) -> Result<ViewSession, ViewRefused> {
        let (core_sink, messages) = tokio::sync::mpsc::unbounded_channel();
        let gadget = request.gadget.clone();
        let id = self
            .host
            .open_view(&gadget, core_open(request), core_sink)
            .map_err(convert_refused)?;
        forward_view_messages(messages, sink);
        Ok(ViewSession { gadget, id: id.0 })
    }

    fn send(
        &self,
        session: &ViewSession,
        input: ViewInput,
        stamp: Option<torchsnap_core::gadgets::UserStamp>,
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
        slot: ActionSlot,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        self.host.activate_view(
            &session.gadget,
            SessionId(session.id),
            version,
            path,
            core_slot(slot),
            activation.stamp(),
        )
    }

    fn report_painted(&self, session: &ViewSession, version: u64) {
        self.host
            .report_view_painted(&session.gadget, SessionId(session.id), version);
    }

    fn collection_window(&self, session: &ViewSession, window: ViewWindow) {
        self.host
            .want_view_window(&session.gadget, SessionId(session.id), core_window(window));
    }

    fn open_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        match self.host.open_view_link(
            &session.gadget,
            SessionId(session.id),
            version,
            path,
            activation.stamp(),
        ) {
            Ok(_) => true,
            Err(refused) => {
                log::debug!("the host did not open the link {path}: {refused}");
                false
            }
        }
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
fn favicon_source(icon: &EntryIcon, favicons: &FaviconStore) -> Option<image_pool::DecodeSource> {
    let EntryIcon::AssetIcon(path) = icon else {
        return None;
    };
    let path = path.to_str()?;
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
    icon: &EntryIcon,
    favicons: &FaviconStore,
    registry: &GadgetSourceRegistry,
) -> Option<IconBytes> {
    let bytes = match icon {
        EntryIcon::DataUrl(url) => gadget_icon::data_url_bytes(url),
        EntryIcon::AssetIcon(path) => {
            let path = path.to_str()?;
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
        EntryIcon::HeroIcon(_) | EntryIcon::Emoji(_) => None,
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

fn core_slot(slot: ActionSlot) -> Slot {
    match slot {
        ActionSlot::Primary => Slot::Primary,
        ActionSlot::Secondary => Slot::Secondary,
        ActionSlot::Copy => Slot::Copy,
        ActionSlot::Reveal => Slot::Reveal,
        ActionSlot::Delete => Slot::Delete,
        ActionSlot::OpenSettings => Slot::OpenSettings,
    }
}

fn ui_slot(slot: Slot) -> ActionSlot {
    match slot {
        Slot::Primary => ActionSlot::Primary,
        Slot::Secondary => ActionSlot::Secondary,
        Slot::Copy => ActionSlot::Copy,
        Slot::Reveal => ActionSlot::Reveal,
        Slot::Delete => ActionSlot::Delete,
        Slot::OpenSettings => ActionSlot::OpenSettings,
    }
}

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
                ResultSource::Gadget { id } => id,
            },
            entries: entries.into_iter().map(convert_entry).collect(),
        }),
        core_types::SearchMessage::Refreshed { source, entries } => {
            Some(SearchMessage::Refreshed {
                source,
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
    // The validator counts highlight offsets in UTF-16 units; the
    // launcher highlights by char index, as it does for rows.
    let content =
        offer
            .content
            .map_icons(&mut convert_icon)
            .map_highlights(&mut |text, offsets| {
                utf16_to_char_indices(text, &offsets)
                    .into_iter()
                    .map(|index| u32::try_from(index).unwrap_or(u32::MAX))
                    .collect()
            });
    InlineView {
        owner: offer.owner,
        key: offer.key,
        serial: view.serial,
        title: offer.title,
        score: offer.score,
        actions: convert_actions(&offer.actions),
        content,
        refreshed: view.refreshed,
        markdown: Arc::new(offer.markdown),
        images: Arc::new(
            offer
                .images
                .into_iter()
                .map(|(path, bytes)| (torchsnap_gadget_ui::model::ImageSource::Asset(path), bytes))
                .collect(),
        ),
    }
}

/// The filled slots of an entry or an inline view in the launcher's
/// terms; the commands stay with the host.
fn convert_actions(actions: &core_types::EntryActions) -> Vec<Action> {
    actions
        .iter()
        .map(|(slot, action)| Action {
            slot: ui_slot(slot),
            label: action.label.clone(),
            destructive: action.destructive,
        })
        .collect()
}

fn convert_entry(entry: core_types::SourcedEntry) -> SourcedEntry {
    let inner = entry.inner;
    let title_positions = utf16_to_char_indices(&inner.title, &inner.title_positions.0);
    let subtitle_positions = inner
        .subtitle
        .as_deref()
        .map(|subtitle| utf16_to_char_indices(subtitle, &inner.subtitle_positions.0))
        .unwrap_or_default();
    SourcedEntry {
        source: entry.source,
        actions: convert_actions(&inner.actions),
        id: inner.id,
        title: inner.title,
        subtitle: inner.subtitle,
        icon: inner.icon.and_then(convert_icon),
        score: inner.score,
        title_positions,
        subtitle_positions,
    }
}

fn convert_icon(icon: core_types::EntryIcon) -> Option<EntryIcon> {
    match icon {
        core_types::EntryIcon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
        core_types::EntryIcon::AssetIcon(path) => Some(EntryIcon::AssetIcon(path.into())),
        core_types::EntryIcon::Emoji(emoji) => Some(EntryIcon::Emoji(emoji)),
        // A payload over the limit never gets as far as the icon cache.
        core_types::EntryIcon::DataUrl(url) if url.len() <= gadget_icon::MAX_DATA_URL_BYTES => {
            Some(EntryIcon::DataUrl(url))
        }
        core_types::EntryIcon::DataUrl(_) => {
            log::warn!("a data URL icon over the size limit is dropped");
            None
        }
        // The host rewrites app icons into asset icons before entries
        // leave it.
        core_types::EntryIcon::AppIcon(_) => None,
    }
}

fn core_open(request: OpenViewRequest) -> core_views::OpenView {
    core_views::OpenView {
        view: request.view,
        argument: request.argument,
        query: request.query,
        stamp: request.stamp,
        rebuild: request.rebuild,
        remembered: request.remembered,
    }
}

fn core_window(window: ViewWindow) -> core_views::CollectionWindow {
    core_views::CollectionWindow {
        start: window.start,
        count: window.count,
        selected: window.selected,
        visible: window.visible,
    }
}

fn ui_event(input: ViewInput) -> UiEvent {
    match input {
        ViewInput::Query(query) => UiEvent::Query(query),
        ViewInput::Selected(key) => UiEvent::Selected(key),
    }
}

/// Hands a session's messages to `sink` in the order the lane sent them.
/// The lane drops its end when the session is gone, which ends the task.
fn forward_view_messages(
    mut messages: tokio::sync::mpsc::UnboundedReceiver<core_views::ViewMessage>,
    sink: ViewSink,
) {
    runtime::handle().spawn(async move {
        while let Some(message) = messages.recv().await {
            sink(convert_view_message(message));
        }
    });
}

fn convert_refused(refused: OpenRefused) -> ViewRefused {
    match refused {
        OpenRefused::TooMany(_) => ViewRefused::TooMany,
        OpenRefused::AlreadyOpen => ViewRefused::AlreadyOpen,
        OpenRefused::Closed => ViewRefused::Closed,
        OpenRefused::NoSuchView(_) => ViewRefused::NoSuchView,
    }
}

/// A view's tree in the launcher's icons, its highlights as char indices
/// as a row's are.
fn convert_tree(tree: &torchsnap_gadget_ui::model::ValidView<core_types::EntryIcon>) -> ViewTree {
    tree.clone()
        .map_icons(&mut convert_icon)
        .map_highlights(&mut |text, offsets| {
            utf16_to_char_indices(text, &offsets)
                .into_iter()
                .map(|index| u32::try_from(index).unwrap_or(u32::MAX))
                .collect()
        })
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
            markdown,
        } => ViewMessage::Update {
            session: session.0,
            version,
            tree: tree.map(|tree| Arc::new(convert_tree(&tree))),
            refused,
            failed,
            covered,
            effects,
            stamp,
            gadget_initiated,
            entry: match entry {
                core_views::UpdateEntry::OpenUser => ViewEntry::OpenUser,
                core_views::UpdateEntry::Rebuild => ViewEntry::Rebuild,
                core_views::UpdateEntry::Update => ViewEntry::Update,
            },
            subscribes_selection,
            images: Arc::new(
                images
                    .iter()
                    .map(|(key, bytes)| (image_source(key), Arc::clone(bytes)))
                    .collect(),
            ),
            markdown,
        },
        core_views::ViewMessage::Failed { session, reason } => ViewMessage::Failed {
            session: session.0,
            reason,
        },
        core_views::ViewMessage::Ended { session, reason } => ViewMessage::Ended {
            session: session.0,
            reason: match reason {
                core_views::EndReason::Crashed => ViewEnd::Crashed,
                core_views::EndReason::Disabled => ViewEnd::Disabled,
                core_views::EndReason::Failed => ViewEnd::Failed,
            },
        },
    }
}

/// The source an image node names for the bytes the host keeps under
/// `key`. The two kinds stay apart, as they do in the host's store.
fn image_source(key: &core_views::StoreKey) -> torchsnap_gadget_ui::model::ImageSource {
    match key {
        core_views::StoreKey::Bytes(key) => {
            torchsnap_gadget_ui::model::ImageSource::Key(key.clone())
        }
        core_views::StoreKey::Asset(path) => {
            torchsnap_gadget_ui::model::ImageSource::Asset(path.clone())
        }
    }
}

/// The host reports matched characters as UTF-16 offsets (what the
/// WebView's strings index by). The UI highlights by char index.
fn utf16_to_char_indices(text: &str, utf16_offsets: &[u32]) -> Vec<usize> {
    let mut offsets = utf16_offsets.to_vec();
    offsets.sort_unstable();
    let mut wanted = offsets.into_iter().peekable();
    let mut indices = Vec::new();
    let mut utf16 = 0u32;
    for (index, ch) in text.chars().enumerate() {
        while wanted.peek().is_some_and(|offset| *offset < utf16) {
            wanted.next();
        }
        if wanted.peek() == Some(&utf16) {
            indices.push(index);
            wanted.next();
        }
        utf16 += ch.len_utf16() as u32;
    }
    indices
}

#[cfg(test)]
#[path = "launcher_tests.rs"]
pub(crate) mod tests;
