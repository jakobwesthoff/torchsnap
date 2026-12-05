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
use torchsnap_core::host::HostServices;
use torchsnap_core::icons::IconCache;
use torchsnap_core::network::website_metadata::favicon_store::FaviconStore;
use torchsnap_core::network::website_metadata::favicon_url::{
    HOST_FAVICON_SCHEME, parse_host_favicon_url,
};
use torchsnap_core::runtime;
use torchsnap_core::sinks::{ResultSink, SinkClosed};
use torchsnap_core::wasm::source_registry::GadgetSourceRegistry;

use torchsnap_gadget_ui::ui::ValidKind;

use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, IconBytes, InlineContent, InlineView, LauncherPort, PostAction,
    SearchHandle, SearchMessage, SearchSink, SourcedEntry,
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

    fn decode_source(&self, owner: &str, icon: &EntryIcon) -> runtime::DecodeSource {
        favicon_source(icon, &self.favicons)
            .unwrap_or_else(|| runtime::DecodeSource::Gadget(owner.to_owned()))
    }
}

/// A favicon's share of the image pool: its website's, by host, so a
/// website whose icons hang the decoder holds one turn however many
/// favicons it serves and whichever gadget shows them. A favicon the store
/// has not learned in this process takes the share of its stored file.
/// `None` for any other icon.
fn favicon_source(icon: &EntryIcon, favicons: &FaviconStore) -> Option<runtime::DecodeSource> {
    let EntryIcon::AssetIcon(path) = icon else {
        return None;
    };
    let path = path.to_str()?;
    let stored = path.strip_prefix(HOST_FAVICON_SCHEME)?;
    let website = parse_host_favicon_url(path).and_then(|(key, _)| favicons.website_of(key));
    Some(website.unwrap_or_else(|| runtime::DecodeSource::Website(stored.to_owned())))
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
    let mut view_requested = false;
    let mut failure: Option<&str> = None;
    let mut ignored: Vec<(&'static str, usize)> = Vec::new();
    for effect in effects {
        match effect {
            Effect::OpenView(_) => view_requested = true,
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
    if view_requested {
        warn_unused_failure(failure);
        return Ok(PostAction::ViewUnavailable);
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
        core_types::SearchMessage::Inline(view) => {
            Some(SearchMessage::Inline(view.map(convert_inline)))
        }
        core_types::SearchMessage::Note { gadget, text } => {
            Some(SearchMessage::Note { gadget, text })
        }
    }
}

fn convert_inline(view: core_types::InlineView) -> InlineView {
    // The host keeps its own handle on the offer, so this copies it once,
    // for the launcher's own types.
    let offer = Arc::unwrap_or_clone(view.offer);
    let mut content = offer.content.map_icons(&mut convert_icon);
    highlights_to_char_indices(&mut content);
    InlineView {
        owner: offer.owner,
        key: offer.key,
        serial: view.serial,
        title: offer.title,
        score: offer.score,
        actions: offer
            .actions
            .iter()
            .map(|(slot, action)| Action {
                slot: ui_slot(slot),
                label: action.label.clone(),
            })
            .collect(),
        content,
        refreshed: view.refreshed,
    }
}

/// Rewrites the UTF-16 highlight offsets of every text in `node` as char
/// indices, the unit the launcher highlights rows by.
fn highlights_to_char_indices(node: &mut InlineContent) {
    match &mut node.kind {
        ValidKind::Stack { children, .. } => {
            children.iter_mut().for_each(highlights_to_char_indices);
        }
        ValidKind::Text {
            content,
            highlights,
            ..
        } => {
            *highlights = utf16_to_char_indices(content, highlights)
                .into_iter()
                .map(|index| u32::try_from(index).unwrap_or(u32::MAX))
                .collect();
        }
        // No other kind carries text offsets.
        _ => {}
    }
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
        actions: inner
            .actions
            .iter()
            .map(|(slot, action)| Action {
                slot: ui_slot(slot),
                label: action.label.clone(),
            })
            .collect(),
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
mod tests {
    use super::*;
    use torchsnap_core::commands::types::ViewRequest;

    #[test]
    fn the_favicons_of_one_website_decode_in_that_websites_share() {
        use torchsnap_core::network::website_metadata::favicon_url::host_favicon_url;
        use torchsnap_core::runtime::DecodeSource;
        use torchsnap_core::storage::StorageKey;
        let fixture = fixture(&[]);
        for url in [
            "https://cdn.example.com/a.svg",
            "https://cdn.example.com/b.svg",
        ] {
            let key = StorageKey::new(url).to_string();
            fixture.favicons.learn_website(&key, url);
            let favicon = asset(&host_favicon_url(&key, "svg"));
            assert_eq!(
                favicon_source(&favicon, &fixture.favicons),
                Some(DecodeSource::Website("cdn.example.com".to_owned())),
                "{url}"
            );
        }
    }

    #[test]
    fn a_favicon_the_store_does_not_know_decodes_in_the_share_of_its_file() {
        use torchsnap_core::network::website_metadata::favicon_url::host_favicon_url;
        use torchsnap_core::runtime::DecodeSource;
        use torchsnap_core::storage::StorageKey;
        let fixture = fixture(&[]);
        let key = StorageKey::new("https://unseen.example/i.svg").to_string();
        let url = host_favicon_url(&key, "svg");
        let stored = url
            .strip_prefix(HOST_FAVICON_SCHEME)
            .expect("the formatter writes the scheme");
        assert_eq!(
            favicon_source(&asset(&url), &fixture.favicons),
            Some(DecodeSource::Website(stored.to_owned()))
        );
    }

    #[test]
    fn icons_that_are_no_favicon_decode_in_their_gadgets_share() {
        let fixture = fixture(&[]);
        for other in [
            EntryIcon::AssetIcon("torchsnap-gadget://calculator/icon.png".into()),
            EntryIcon::DataUrl("data:image/png;base64,AAAA".to_owned()),
            EntryIcon::HeroIcon("star".to_owned()),
        ] {
            assert_eq!(favicon_source(&other, &fixture.favicons), None, "{other:?}");
        }
    }

    #[test]
    fn an_icon_file_that_cannot_be_opened_is_logged_with_the_cause() {
        let records = crate::test_support::log_capture::logged_during(|| {
            assert!(read_limited("/this/file/does/not/exist.png").is_none());
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, log::Level::Debug);
        assert!(
            records[0]
                .message
                .starts_with("cannot open the icon file /this/file/does/not/exist.png: "),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn a_refresh_of_the_core_reaches_the_launcher_as_a_refresh_of_its_source() {
        let entry = torchsnap_core::commands::types::ScoredEntry {
            id: "e1".into(),
            title: "Weather".into(),
            subtitle: None,
            icon: None,
            score: 10,
            title_positions: torchsnap_core::unicode::Utf16Positions::empty(),
            subtitle_positions: torchsnap_core::unicode::Utf16Positions::empty(),
            actions: torchsnap_core::commands::types::EntryActions::new(),
        };
        let message = core_types::SearchMessage::Refreshed {
            source: "weather".into(),
            entries: vec![core_types::SourcedEntry::new("weather".into(), entry)],
        };

        let Some(SearchMessage::Refreshed { source, entries }) = convert_message(message) else {
            panic!("a refresh stays a refresh");
        };

        assert_eq!(source, "weather");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Weather");
    }

    // ---- inline views ----

    use torchsnap_gadget_ui::ui::{Align, Axis, Gap, IconSize, TextStyle, Tone, ValidNode};

    fn text_node(content: &str, highlights: Vec<u32>) -> ValidNode<core_types::EntryIcon> {
        ValidNode {
            key: None,
            path: "/0".into(),
            kind: ValidKind::Text {
                content: content.into(),
                style: TextStyle::Body,
                tone: Tone::Normal,
                highlights,
                max_lines: None,
            },
        }
    }

    fn icon_node(icon: core_types::EntryIcon) -> ValidNode<core_types::EntryIcon> {
        ValidNode {
            key: Some("icon".into()),
            path: "/icon".into(),
            kind: ValidKind::Icon {
                icon: Some(icon),
                size: IconSize::Regular,
                tone: Tone::Accent,
            },
        }
    }

    fn stack(children: Vec<ValidNode<core_types::EntryIcon>>) -> ValidNode<core_types::EntryIcon> {
        ValidNode {
            key: None,
            path: "/".into(),
            kind: ValidKind::Stack {
                axis: Axis::Vertical,
                gap: Gap::Medium,
                align: Align::Start,
                children,
            },
        }
    }

    fn core_inline(
        serial: u64,
        content: ValidNode<core_types::EntryIcon>,
    ) -> core_types::SearchMessage {
        core_types::SearchMessage::Inline(Some(core_types::InlineView {
            serial,
            offer: Arc::new(core_types::InlineOffer {
                owner: "calculator".into(),
                key: "result".into(),
                title: "4".into(),
                score: 1000,
                actions: EntryActions {
                    copy: Some(core_types::Action {
                        label: None,
                        command: "copy-4".into(),
                    }),
                    ..EntryActions::new().primary("Copy to Clipboard", "copy-4".to_owned())
                },
                content,
            }),
            refreshed: true,
        }))
    }

    #[test]
    fn an_inline_of_the_core_reaches_the_launcher_with_its_address_and_actions() {
        let Some(SearchMessage::Inline(Some(view))) =
            convert_message(core_inline(7, stack(vec![text_node("2+2", vec![])])))
        else {
            panic!("an inline stays an inline");
        };

        assert_eq!(
            (view.owner.as_str(), view.key.as_str(), view.serial),
            ("calculator", "result", 7)
        );
        assert_eq!((view.title.as_str(), view.score), ("4", 1000));
        assert!(view.refreshed);
        assert_eq!(
            view.actions,
            [
                crate::ports::launcher::Action::labeled(ActionSlot::Primary, "Copy to Clipboard"),
                crate::ports::launcher::Action::unlabeled(ActionSlot::Copy),
            ]
        );
    }

    #[test]
    fn the_highlights_of_an_inline_text_become_char_indices() {
        let message = core_inline(1, stack(vec![text_node("🙂ab", vec![2, 3])]));

        let Some(SearchMessage::Inline(Some(view))) = convert_message(message) else {
            panic!("an inline stays an inline");
        };

        let ValidKind::Stack { children, .. } = &view.content.kind else {
            panic!("the root stays a stack");
        };
        let ValidKind::Text { highlights, .. } = &children[0].kind else {
            panic!("the child stays a text");
        };
        assert_eq!(highlights, &[1, 2]);
    }

    #[test]
    fn an_inline_icon_the_launcher_cannot_draw_is_dropped_and_its_node_stays() {
        let message = core_inline(
            1,
            stack(vec![
                icon_node(core_types::EntryIcon::AppIcon("com.apple.Safari".into())),
                icon_node(core_types::EntryIcon::Emoji("🧮".into())),
            ]),
        );

        let Some(SearchMessage::Inline(Some(view))) = convert_message(message) else {
            panic!("an inline stays an inline");
        };

        let ValidKind::Stack { children, .. } = &view.content.kind else {
            panic!("the root stays a stack");
        };
        let icons: Vec<Option<EntryIcon>> = children
            .iter()
            .map(|child| match &child.kind {
                ValidKind::Icon { icon, .. } => icon.clone(),
                other => panic!("an icon node stays one: {other:?}"),
            })
            .collect();
        assert_eq!(icons, [None, Some(EntryIcon::Emoji("🧮".into()))]);
    }

    #[test]
    fn a_note_of_the_core_reaches_the_launcher_with_its_gadget() {
        let message = core_types::SearchMessage::Note {
            gadget: "calculator".into(),
            text: "an inline view needs a title".into(),
        };
        assert_eq!(
            convert_message(message),
            Some(SearchMessage::Note {
                gadget: "calculator".into(),
                text: "an inline view needs a title".into(),
            })
        );
    }

    #[test]
    fn no_inline_reaches_the_launcher_as_none() {
        assert_eq!(
            convert_message(core_types::SearchMessage::Inline(None)),
            Some(SearchMessage::Inline(None))
        );
    }

    #[test]
    fn utf16_offsets_become_char_indices() {
        assert_eq!(utf16_to_char_indices("Safari", &[0, 2, 4]), [0, 2, 4]);
        // The emoji takes two UTF-16 units but one char.
        assert_eq!(utf16_to_char_indices("🙂ab", &[2, 3]), [1, 2]);
        // Unsorted input, and an offset inside a surrogate pair is dropped.
        assert_eq!(utf16_to_char_indices("a🙂b", &[3, 2, 0]), [0, 2]);
        assert_eq!(utf16_to_char_indices("ab", &[7]), Vec::<usize>::new());
    }

    #[test]
    fn effects_fold_into_what_the_launcher_acts_on() {
        let view = || Effect::OpenView(ViewRequest::named("history"));
        let message = |text: &str| Effect::ShowMessage(text.into());
        let cases: [(Vec<Effect>, Result<PostAction, String>); 12] = [
            (vec![], Ok(PostAction::KeepOpen)),
            (vec![Effect::Dismiss], Ok(PostAction::Dismiss)),
            (vec![view()], Ok(PostAction::ViewUnavailable)),
            // The user learns why nothing opened, so the view wins.
            (
                vec![Effect::Dismiss, view()],
                Ok(PostAction::ViewUnavailable),
            ),
            (
                vec![view(), Effect::Dismiss],
                Ok(PostAction::ViewUnavailable),
            ),
            (
                vec![view(), message("done")],
                Ok(PostAction::ViewUnavailable),
            ),
            // A message of a result action is its failure, the line the
            // footer shows under the entry's title.
            (vec![message("x")], Err("x".into())),
            // The first message is the failure.
            (vec![message("x"), message("y")], Err("x".into())),
            // A dismiss closes the launcher, so no footer is left to show it.
            (vec![Effect::Dismiss, message("x")], Ok(PostAction::Dismiss)),
            (vec![message("x"), Effect::Dismiss], Ok(PostAction::Dismiss)),
            (vec![message("x"), Effect::RefreshSearch], Err("x".into())),
            (
                vec![Effect::Extension {
                    kind: "x".into(),
                    args: Vec::new(),
                }],
                Ok(PostAction::KeepOpen),
            ),
        ];
        for (effects, expected) in cases {
            assert_eq!(convert_effects(&effects), expected, "{effects:?}");
        }
    }

    #[test]
    fn every_effect_the_launcher_cannot_show_is_logged_even_after_a_view_request() {
        let effects = [
            Effect::OpenView(ViewRequest::named("history")),
            Effect::ShowMessage("done".into()),
            Effect::Extension {
                kind: "x".into(),
                args: Vec::new(),
            },
        ];
        let records = crate::test_support::log_capture::logged_during(|| {
            assert_eq!(convert_effects(&effects), Ok(PostAction::ViewUnavailable));
        });
        let warns: Vec<_> = records
            .iter()
            .filter(|record| record.level == log::Level::Warn)
            .map(|record| record.message.as_str())
            .collect();
        assert_eq!(warns.len(), 2, "{warns:?}");
        assert!(warns[0].contains("extension"), "{warns:?}");
        assert!(warns[1].contains("show-message"), "{warns:?}");
    }

    #[test]
    fn many_effects_the_launcher_cannot_show_write_one_warn_per_kind_with_the_count() {
        let mut effects = vec![Effect::ShowMessage("first".into())];
        effects.extend(std::iter::repeat_n(
            Effect::Extension {
                kind: "x".into(),
                args: Vec::new(),
            },
            1_000,
        ));
        effects.extend(std::iter::repeat_n(Effect::ShowMessage("more".into()), 3));
        let records = crate::test_support::log_capture::logged_during(|| {
            assert_eq!(convert_effects(&effects), Err("first".into()));
        });
        let warns: Vec<_> = records
            .iter()
            .filter(|record| record.level == log::Level::Warn)
            .map(|record| record.message.as_str())
            .collect();
        assert_eq!(warns.len(), 2, "{warns:?}");
        assert!(
            warns[0].contains("1000") && warns[0].contains("extension"),
            "{warns:?}"
        );
        assert!(
            warns[1].contains('3') && warns[1].contains("show-message"),
            "{warns:?}"
        );
    }

    #[test]
    fn slots_round_trip() {
        for slot in [
            ActionSlot::Primary,
            ActionSlot::Secondary,
            ActionSlot::Copy,
            ActionSlot::Reveal,
            ActionSlot::Delete,
            ActionSlot::OpenSettings,
        ] {
            assert_eq!(ui_slot(core_slot(slot)), slot);
        }
    }

    #[test]
    fn icons_keep_what_the_ui_can_draw() {
        assert_eq!(
            convert_icon(core_types::EntryIcon::HeroIcon("star".into())),
            Some(EntryIcon::HeroIcon("star".into()))
        );
        assert_eq!(
            convert_icon(core_types::EntryIcon::AssetIcon("/tmp/a.webp".into())),
            Some(EntryIcon::AssetIcon("/tmp/a.webp".into()))
        );
        assert_eq!(
            convert_icon(core_types::EntryIcon::DataUrl(
                "data:image/png;base64,AAAA".into()
            )),
            Some(EntryIcon::DataUrl("data:image/png;base64,AAAA".into()))
        );
        assert_eq!(
            convert_icon(core_types::EntryIcon::Emoji("🧮".into())),
            Some(EntryIcon::Emoji("🧮".into()))
        );
        assert_eq!(
            convert_icon(core_types::EntryIcon::AppIcon("com.apple.Safari".into())),
            None
        );
    }

    // ---- icon files ----

    use std::sync::Arc;

    use torchsnap_core::wasm::source::{DirectorySource, GadgetSource};
    use torchsnap_core::wasm::source_registry::new_registry;

    fn encoded(side: u32, format: image::ImageFormat) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(side, side, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("encoding to memory cannot fail");
        bytes
    }

    fn data_url(bytes: &[u8]) -> String {
        use base64::Engine as _;
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    /// A registry with one gadget, `pictured`, holding `files`, and a
    /// favicon store in its own folder.
    struct Fixture {
        _dir: tempfile::TempDir,
        favicons: FaviconStore,
        registry: GadgetSourceRegistry,
        gadget_root: std::path::PathBuf,
        outside: std::path::PathBuf,
    }

    fn fixture(files: &[(&str, &[u8])]) -> Fixture {
        let dir = tempfile::tempdir().expect("a temp dir");
        let gadget_root = dir.path().join("pictured");
        std::fs::create_dir_all(&gadget_root).expect("the gadget folder is created");
        std::fs::write(
            gadget_root.join("manifest.toml"),
            r#"
            [gadget]
            id = "pictured"
            name = "Pictured"
            description = "Has icon files"
            version = "1.0.0"
            wasm = "pictured.wasm"
            icon = "heroicons:cube"
            "#,
        )
        .expect("the manifest is written");
        std::fs::write(gadget_root.join("pictured.wasm"), b"").expect("the wasm is written");
        for (path, bytes) in files {
            let path = gadget_root.join(path);
            std::fs::create_dir_all(path.parent().expect("a file has a parent"))
                .expect("the folder is created");
            std::fs::write(path, bytes).expect("the file is written");
        }
        let outside = dir.path().join("secret.png");
        std::fs::write(&outside, encoded(8, image::ImageFormat::Png)).expect("a file outside");
        let source: Arc<dyn GadgetSource> =
            Arc::new(DirectorySource::open(&gadget_root).expect("the gadget opens"));
        let registry = new_registry();
        registry
            .write()
            .expect("nothing else holds the registry")
            .insert("pictured".to_owned(), source);
        Fixture {
            favicons: FaviconStore::new(dir.path().join("favicons")),
            _dir: dir,
            registry,
            gadget_root,
            outside,
        }
    }

    fn asset(path: &str) -> EntryIcon {
        EntryIcon::AssetIcon(path.into())
    }

    #[test]
    fn a_data_url_icon_gives_its_image() {
        let fixture = fixture(&[]);
        let url = data_url(&encoded(8, image::ImageFormat::Png));
        let icon = icon_bytes_of(
            &EntryIcon::DataUrl(url),
            &fixture.favicons,
            &fixture.registry,
        )
        .expect("the image is read");
        assert_eq!(icon.format, crate::ports::launcher::IconFormat::Png);
    }

    #[test]
    fn a_data_url_icon_that_is_no_image_of_a_known_format_gives_none() {
        let fixture = fixture(&[]);
        for url in [
            data_url(b"plain text, no image"),
            data_url(&encoded(8, image::ImageFormat::Png)[..20]),
            "data:text/plain;base64,AAAA".to_owned(),
            "data:image/png;base64,!!".to_owned(),
        ] {
            let icon = EntryIcon::DataUrl(url);
            assert!(icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).is_none());
        }
    }

    #[test]
    fn a_relative_asset_icon_reads_the_file_from_the_gadget() {
        let png = encoded(8, image::ImageFormat::Png);
        let fixture = fixture(&[("assets/icon.png", &png)]);
        let icon = asset("torchsnap-gadget://localhost/pictured/assets/icon.png");
        let read =
            icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).expect("the file is read");
        assert_eq!(read.bytes, png);
    }

    #[test]
    fn a_relative_asset_icon_cannot_leave_the_gadget() {
        let fixture = fixture(&[]);
        let outside = fixture.outside.display();
        for path in [
            "torchsnap-gadget://localhost/pictured/../secret.png".to_owned(),
            "torchsnap-gadget://localhost/pictured/assets/../../secret.png".to_owned(),
            format!("torchsnap-gadget://localhost/pictured/{outside}"),
            format!("torchsnap-gadget://localhost/pictured//{outside}"),
            "torchsnap-gadget://localhost/pictured/..\\secret.png".to_owned(),
        ] {
            assert!(
                icon_bytes_of(&asset(&path), &fixture.favicons, &fixture.registry).is_none(),
                "{path}"
            );
        }
    }

    #[test]
    fn a_relative_asset_icon_cannot_follow_a_link_out_of_the_gadget() {
        let fixture = fixture(&[]);
        std::os::unix::fs::symlink(&fixture.outside, fixture.gadget_root.join("link.png"))
            .expect("the link is created");
        let icon = asset("torchsnap-gadget://localhost/pictured/link.png");
        assert!(icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).is_none());
    }

    #[test]
    fn a_relative_asset_icon_of_an_unknown_gadget_or_a_missing_file_gives_none() {
        let png = encoded(8, image::ImageFormat::Png);
        let fixture = fixture(&[("icon.png", &png)]);
        for path in [
            "torchsnap-gadget://localhost/other/icon.png",
            "torchsnap-gadget://localhost/pictured/missing.png",
            "torchsnap-gadget://localhost/pictured",
            "torchsnap-gadget://localhost/pictured/",
            "torchsnap-gadget://other-host/pictured/icon.png",
        ] {
            assert!(
                icon_bytes_of(&asset(path), &fixture.favicons, &fixture.registry).is_none(),
                "{path}"
            );
        }
    }

    #[test]
    fn a_gadget_file_over_the_limits_is_refused() {
        let mut too_long = encoded(8, image::ImageFormat::Png);
        too_long.resize(gadget_icon::MAX_FILE_BYTES + 1, 0);
        let too_wide = encoded(gadget_icon::MAX_EDGE + 1, image::ImageFormat::Png);
        let fixture = fixture(&[("long.png", &too_long), ("wide.png", &too_wide)]);
        for name in ["long.png", "wide.png"] {
            let icon = asset(&format!("torchsnap-gadget://localhost/pictured/{name}"));
            assert!(
                icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).is_none(),
                "{name}"
            );
        }
    }

    #[test]
    fn a_website_favicon_resolves_through_the_favicon_store() {
        let fixture = fixture(&[]);
        let stored = fixture
            .favicons
            .store(
                "https://example.org/favicon.png",
                &encoded(16, image::ImageFormat::Png),
                "image/png",
            )
            .stored()
            .expect("the favicon is stored");
        let url = format!(
            "torchsnap-favicon://localhost/{}.{}",
            stored.key, stored.ext
        );
        let icon = icon_bytes_of(&asset(&url), &fixture.favicons, &fixture.registry)
            .expect("the favicon is read");
        assert_eq!(icon.format, crate::ports::launcher::IconFormat::Webp);
        let unknown = "torchsnap-favicon://localhost/0000.webp";
        assert!(icon_bytes_of(&asset(unknown), &fixture.favicons, &fixture.registry).is_none());
    }

    #[test]
    fn a_gadget_icon_file_is_read_under_the_icon_size_limit() {
        use super::super::recording_source::RecordingSource;

        let fixture = fixture(&[]);
        let source = Arc::new(RecordingSource::new("heroicons:cube", b"picture"));
        fixture
            .registry
            .write()
            .expect("nothing else holds the registry")
            .insert("recorded".to_owned(), source.clone());

        let bytes = gadget_asset_bytes(&fixture.registry, "localhost/recorded/assets/icon.png");

        assert_eq!(bytes, Some(b"picture".to_vec()));
        assert_eq!(
            source.capped_reads(),
            [(
                "assets/icon.png".to_owned(),
                gadget_icon::MAX_FILE_BYTES as u64
            )]
        );
        assert!(source.uncapped_reads().is_empty());
    }

    #[test]
    fn a_gadget_icon_entry_that_declares_an_absurd_size_gives_none_without_panicking() {
        use torchsnap_core::wasm::manifest::test_helpers::write_archive_declaring;
        use torchsnap_core::wasm::source::ArchiveSource;

        let fixture = fixture(&[]);
        let png = encoded(8, image::ImageFormat::Png);
        let manifest = r#"
            [gadget]
            id = "lying"
            name = "Lying"
            description = "Declares a size it does not have"
            version = "1.0.0"
            wasm = "lying.wasm"
            icon = "heroicons:cube"
        "#;
        let (_dir, path) = write_archive_declaring(manifest, "icon.png", &png, u64::MAX);
        let source: Arc<dyn GadgetSource> =
            Arc::new(ArchiveSource::open(&path).expect("the archive opens"));
        fixture
            .registry
            .write()
            .expect("nothing else holds the registry")
            .insert("lying".to_owned(), source);

        let icon = asset("torchsnap-gadget://localhost/lying/icon.png");
        let read =
            icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).expect("the icon is read");

        assert_eq!(read.bytes, png);
    }

    #[test]
    fn a_favicon_url_with_a_key_that_is_no_hash_gives_none() {
        let fixture = fixture(&[]);
        let stored = fixture
            .favicons
            .store(
                "https://example.org/favicon.png",
                &encoded(16, image::ImageFormat::Png),
                "image/png",
            )
            .stored()
            .expect("the favicon is stored");
        for url in [
            "torchsnap-favicon://localhost/a.png".to_owned(),
            "torchsnap-favicon://localhost/\u{e9}.png".to_owned(),
            format!(
                "torchsnap-favicon://localhost/{}.{}?x",
                stored.key, stored.ext
            ),
            format!("torchsnap-favicon://localhost/{}/../../x.png", stored.key),
            format!("torchsnap-favicon://localhost/{}.exe", stored.key),
        ] {
            assert!(
                icon_bytes_of(&asset(&url), &fixture.favicons, &fixture.registry).is_none(),
                "{url}"
            );
        }
    }

    #[test]
    fn a_favicon_url_cannot_reach_an_image_outside_the_cache() {
        let fixture = fixture(&[]);
        let dir = fixture.outside.parent().expect("the temp dir");
        // The relative key walks up from `a/b/favicons` to `secret.png`.
        let cache = dir.join("a/b/favicons");
        std::fs::create_dir_all(&cache).expect("the cache folder is created");
        let favicons = FaviconStore::new(cache);
        let absolute = fixture.outside.display();
        for url in [
            "torchsnap-favicon://localhost/../../secret.png".to_owned(),
            format!("torchsnap-favicon://localhost/{absolute}"),
        ] {
            assert!(
                icon_bytes_of(&asset(&url), &favicons, &fixture.registry).is_none(),
                "{url}"
            );
        }
    }

    const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">
        <rect width="16" height="16" fill="#0a141e"/></svg>"##;

    #[test]
    fn a_website_favicon_stored_as_svg_is_read() {
        let fixture = fixture(&[]);
        let stored = fixture
            .favicons
            .store("https://example.org/favicon.svg", SVG, "image/svg+xml")
            .stored()
            .expect("the favicon is stored");
        assert_eq!(stored.ext, "svg");
        let url = format!(
            "torchsnap-favicon://localhost/{}.{}",
            stored.key, stored.ext
        );
        let icon = icon_bytes_of(&asset(&url), &fixture.favicons, &fixture.registry)
            .expect("the favicon is read");
        assert_eq!(icon.format, crate::ports::launcher::IconFormat::Svg);
    }

    #[test]
    fn an_svg_data_url_icon_and_an_svg_gadget_file_are_read() {
        let fixture = fixture(&[("icon.svg", SVG)]);
        let url = format!(
            "data:image/svg+xml,{}",
            "%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%2F%3E"
        );
        let data = icon_bytes_of(
            &EntryIcon::DataUrl(url),
            &fixture.favicons,
            &fixture.registry,
        );
        assert_eq!(
            data.map(|icon| icon.format),
            Some(crate::ports::launcher::IconFormat::Svg)
        );
        let file = asset("torchsnap-gadget://localhost/pictured/icon.svg");
        let file = icon_bytes_of(&file, &fixture.favicons, &fixture.registry);
        assert_eq!(
            file.map(|icon| icon.format),
            Some(crate::ports::launcher::IconFormat::Svg)
        );
    }

    #[test]
    fn an_absolute_path_reads_the_cached_file_and_other_urls_give_none() {
        let fixture = fixture(&[]);
        let path = fixture.outside.to_str().expect("a UTF-8 path");
        assert!(icon_bytes_of(&asset(path), &fixture.favicons, &fixture.registry).is_some());
        for url in ["https://example.org/a.png", "file:///etc/hosts"] {
            assert!(icon_bytes_of(&asset(url), &fixture.favicons, &fixture.registry).is_none());
        }
    }

    #[test]
    fn heroicons_and_emoji_have_no_file() {
        let fixture = fixture(&[]);
        for icon in [
            EntryIcon::HeroIcon("cube".into()),
            EntryIcon::Emoji("🧮".into()),
        ] {
            assert!(icon_bytes_of(&icon, &fixture.favicons, &fixture.registry).is_none());
        }
    }

    // ---- execute ----

    use torchsnap_core::app_dirs::AppDirs;
    use torchsnap_core::commands::types::{
        Action, CatalogEntry, EntryActions, GadgetResponse, NativeOutcome,
    };
    use torchsnap_core::frecency::FrecencyStore;
    use torchsnap_core::gadget_host::ProvisioningContext;
    use torchsnap_core::gadgets::{ErasedSearch, Gadget};
    use torchsnap_core::network::website_metadata::WebsiteMetadataService;
    use torchsnap_core::settings::notifier::SettingsNotifier;
    use torchsnap_core::wasm::source::GadgetSourceKind;

    /// A gadget with one entry whose action succeeds or fails as its
    /// command says.
    struct CommandGadget;

    impl ErasedSearch for CommandGadget {
        fn entries(&self) -> Vec<CatalogEntry> {
            ["fail", "pass"]
                .into_iter()
                .map(|command| CatalogEntry {
                    id: command.to_owned(),
                    title: format!("Run {command}"),
                    subtitle: None,
                    icon: None,
                    keywords: Vec::new(),
                    actions: EntryActions {
                        primary: Some(Action {
                            label: None,
                            command: command.to_owned(),
                        }),
                        ..EntryActions::default()
                    },
                })
                .collect()
        }

        fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome> {
            match command {
                "fail" => Err(anyhow::anyhow!("the socket is closed").context("run the command")),
                _ => Ok(NativeOutcome::dismiss()),
            }
        }
    }

    impl Gadget for CommandGadget {
        fn id(&self) -> &str {
            "command-gadget"
        }
    }

    /// A launcher over a real host that holds `CommandGadget`, after a
    /// search put its entries into the host's entry store.
    fn launcher_after_a_search() -> (CoreLauncher, tempfile::TempDir) {
        let searched = |_message: core_types::SearchMessage| -> Result<(), SinkClosed> { Ok(()) };
        launcher_over("command-gadget", CommandGadget, "run", Arc::new(searched))
    }

    /// A launcher over a real host that holds `gadget` as `id`, after a
    /// search for `query` whose messages went to `sink`.
    #[expect(
        clippy::disallowed_methods,
        reason = "the search runs on core's runtime and the test waits for it to fill the entry store"
    )]
    fn launcher_over<G: Gadget + 'static>(
        id: &str,
        gadget: G,
        query: &str,
        sink: Arc<dyn ResultSink>,
    ) -> (CoreLauncher, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::adapters::core::open_settings(dir.path()).expect("settings open");
        let notifier = Arc::new(SettingsNotifier::new());
        let frecency = Arc::new(
            FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("frecency opens"),
        );
        let metadata = Arc::new(
            WebsiteMetadataService::new(dir.path().join("website-metadata"), &notifier, 30)
                .expect("metadata service starts"),
        );
        let fake = torchsnap_platform::fake::Fake::new();
        let (main_thread, _recorder) = crate::bridge::main_thread::MainThread::recording();
        let (events, _received) = tokio::sync::broadcast::channel(8);
        let services: Arc<dyn HostServices> =
            Arc::new(crate::adapters::host_services::GpuiHostServices::new(
                AppDirs {
                    home_dir: dir.path().into(),
                    config_dir: dir.path().into(),
                    data_dir: dir.path().into(),
                    app_data_dir: dir.path().into(),
                    app_cache_dir: dir.path().into(),
                    log_dir: dir.path().into(),
                },
                None,
                main_thread,
                fake.platform(),
                Arc::new(crate::adapters::host_services::HotkeyHandlers::default()),
                events,
                crate::interaction::InteractionCounter::default(),
            ));
        let context = ProvisioningContext {
            services: Arc::clone(&services),
            store: Arc::clone(&store),
            frecency: Arc::clone(&frecency),
            icon_cache: Arc::new(IconCache::new(dir.path().join("icons"))),
            metadata_service: Arc::clone(&metadata),
        };
        let mut host = GadgetHost::new(Arc::clone(&store), frecency);
        host.register_with_caps::<G, _>(
            id,
            vec![],
            &context,
            None,
            |_caps| Ok(gadget),
            GadgetSourceKind::Builtin,
        )
        .expect("the gadget registers");
        let icon_cache = Arc::clone(&context.icon_cache);
        host.initialize_and_start(context);
        let host = Arc::new(host);
        host.start_gadgets();
        let launcher = CoreLauncher::new(
            Arc::clone(&host),
            services,
            metadata.favicon_store(),
            icon_cache,
            torchsnap_core::wasm::source_registry::new_registry(),
        );
        runtime::block_on(host.search(query, sink));
        (launcher, dir)
    }

    /// A gadget that answers every search with an inline view whose
    /// primary slot passes and whose secondary slot fails, and records the
    /// commands it ran.
    struct InlineGadget {
        ran: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl ErasedSearch for InlineGadget {
        fn search(&self, _query: &str, _prefix: Option<&str>) -> Option<GadgetResponse> {
            let offer = core_types::InlineOffer {
                owner: "inline-gadget".into(),
                key: "answer".into(),
                title: "42".into(),
                score: 500,
                actions: EntryActions::new()
                    .primary("Run", "pass".to_owned())
                    .secondary("Break", "fail".to_owned()),
                content: stack(vec![text_node("42", vec![])]),
            };
            Some(GadgetResponse::WithInline {
                inline: core_types::InlineAnswer::Offer(Box::new(offer)),
                results: None,
            })
        }

        fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome> {
            self.ran
                .lock()
                .expect("no test thread panics while holding the lock")
                .push(command.to_owned());
            match command {
                "fail" => Err(anyhow::anyhow!("the socket is closed")),
                _ => Ok(NativeOutcome::dismiss()),
            }
        }
    }

    impl Gadget for InlineGadget {
        fn id(&self) -> &str {
            "inline-gadget"
        }
    }

    /// A launcher whose last search showed `InlineGadget`'s view, the
    /// serial it was shown under, and the gadget's record of commands.
    fn launcher_with_an_inline() -> (
        CoreLauncher,
        u64,
        Arc<std::sync::Mutex<Vec<String>>>,
        tempfile::TempDir,
    ) {
        let ran = Arc::new(std::sync::Mutex::new(Vec::new()));
        let serials = Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = Arc::clone(&serials);
        let searched = move |message: core_types::SearchMessage| -> Result<(), SinkClosed> {
            if let core_types::SearchMessage::Inline(Some(view)) = message {
                record
                    .lock()
                    .expect("no test thread panics while holding the lock")
                    .push(view.serial);
            }
            Ok(())
        };
        let gadget = InlineGadget {
            ran: Arc::clone(&ran),
        };
        let (launcher, dir) = launcher_over("inline-gadget", gadget, "x", Arc::new(searched));
        let serial = *serials
            .lock()
            .expect("no test thread panics while holding the lock")
            .last()
            .expect("the search showed the inline view");
        (launcher, serial, ran, dir)
    }

    #[test]
    fn an_inline_action_runs_the_command_of_the_view_on_screen() {
        let (launcher, serial, ran, _dir) = launcher_with_an_inline();

        let post_action = launcher
            .execute_inline(
                "inline-gadget",
                "answer",
                serial,
                ActionSlot::Primary,
                crate::interaction::stamp_for_test(),
            )
            .expect("the action passes");

        assert_eq!(post_action, PostAction::Dismiss);
        assert_eq!(*ran.lock().expect("not poisoned"), ["pass"]);
    }

    #[test]
    fn an_inline_action_of_an_earlier_view_runs_nothing_and_keeps_the_launcher_open() {
        let (launcher, serial, ran, _dir) = launcher_with_an_inline();

        let post_action = launcher
            .execute_inline(
                "inline-gadget",
                "answer",
                serial + 1,
                ActionSlot::Primary,
                crate::interaction::stamp_for_test(),
            )
            .expect("a stale view is not an error");

        assert_eq!(post_action, PostAction::KeepOpen);
        assert!(ran.lock().expect("not poisoned").is_empty());
    }

    #[test]
    fn a_failing_inline_action_gives_the_footer_the_gadgets_error() {
        let (launcher, serial, _ran, _dir) = launcher_with_an_inline();

        let error = launcher
            .execute_inline(
                "inline-gadget",
                "answer",
                serial,
                ActionSlot::Secondary,
                crate::interaction::stamp_for_test(),
            )
            .expect_err("the action fails");

        assert_eq!(error.to_string(), "the socket is closed");
    }

    #[test]
    fn an_action_that_passes_reports_what_the_launcher_does_next() {
        let (launcher, _dir) = launcher_after_a_search();

        let post_action = launcher
            .execute(
                "command-gadget",
                "pass",
                ActionSlot::Primary,
                crate::interaction::stamp_for_test(),
            )
            .expect("the action passes");

        assert_eq!(post_action, PostAction::Dismiss);
    }

    /// The launcher footer shows the error as `Display` words it: the
    /// whole chain of what the gadget returned, which the copied details
    /// carry as well.
    #[test]
    fn a_failing_action_gives_the_footer_the_whole_chain_of_the_gadgets_error() {
        let (launcher, _dir) = launcher_after_a_search();

        let error = launcher
            .execute(
                "command-gadget",
                "fail",
                ActionSlot::Primary,
                crate::interaction::stamp_for_test(),
            )
            .expect_err("the action fails");

        assert_eq!(error.to_string(), "run the command: the socket is closed");
        assert_eq!(
            error.root_cause().to_string(),
            "the socket is closed",
            "the cause stays a source and is not flattened into text"
        );
    }

    #[test]
    fn an_entry_the_host_does_not_know_keeps_the_launcher_open() {
        let (launcher, _dir) = launcher_after_a_search();

        // The entry store knows no entry of this source, so the host
        // reports it and goes on without an action.
        let outcome = launcher.execute(
            "no-such-gadget",
            "pass",
            ActionSlot::Primary,
            crate::interaction::stamp_for_test(),
        );

        assert_eq!(
            outcome.expect("an unknown entry is not an error"),
            PostAction::KeepOpen
        );
    }

    // ---------------------------------------------------------
    // Icons the host made
    // ---------------------------------------------------------

    #[test]
    fn a_file_below_the_root_is_below_it() {
        let root = Path::new("/cache/icons");
        assert!(is_below(
            Path::new("/cache/icons/app-launcher/ab/abcdef.webp"),
            root
        ));
    }

    #[test]
    fn a_path_that_only_looks_like_the_root_is_not_below_it() {
        let root = Path::new("/cache/icons");
        for path in [
            "/cache/icons",
            "/cache/icons/",
            "/cache/icons-evil/x.webp",
            "/cache/iconsx/x.webp",
            "/cache/other/x.webp",
            "icons/x.webp",
        ] {
            assert!(!is_below(Path::new(path), root), "{path}");
        }
    }

    #[test]
    fn a_dot_or_dot_dot_segment_leaves_the_host_icons() {
        let root = Path::new("/cache/icons");
        for path in [
            "/cache/icons/../secret.png",
            "/cache/icons/a/../../secret.png",
            "/cache/icons/./x.webp",
            "/cache/icons/a/./x.webp",
        ] {
            assert!(!is_below(Path::new(path), root), "{path}");
        }
    }

    #[test]
    fn only_an_asset_icon_below_the_cache_root_is_a_host_icon() {
        let (launcher, dir) = launcher_after_a_search();
        let root = dir.path().join("icons");
        let below = EntryIcon::AssetIcon(root.join("app-launcher/ab/abcdef.webp"));
        let sibling = EntryIcon::AssetIcon(format!("{}-evil/x.webp", root.display()).into());
        let dotted = EntryIcon::AssetIcon(root.join("../x.webp"));

        assert!(launcher.is_host_icon(&below));
        assert!(!launcher.is_host_icon(&sibling));
        assert!(!launcher.is_host_icon(&dotted));
        assert!(!launcher.is_host_icon(&EntryIcon::DataUrl("data:,x".into())));
        assert!(!launcher.is_host_icon(&EntryIcon::HeroIcon("bolt".into())));
    }
}
