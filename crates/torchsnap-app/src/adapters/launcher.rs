// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The real host: `torchsnap-core`'s gadget host, settings store and
//! favicon store behind the launcher's `LauncherPort` trait.
//!
//! Searches run on the core's tokio runtime. Their messages are converted
//! to the UI's types on the way out: UTF-16 match offsets become char
//! indices, filled slots become actions, host-only post actions fold into
//! the two the launcher acts on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use torchsnap_core::commands::types::{
    self as core_types, PostAction as CorePostAction, ResultSource, Slot,
};
use torchsnap_core::gadget_host::GadgetHost;
use torchsnap_core::host::HostServices;
use torchsnap_core::network::website_metadata::favicon_store::FaviconStore;
use torchsnap_core::network::website_metadata::favicon_url::HOST_FAVICON_SCHEME;
use torchsnap_core::runtime;
use torchsnap_core::settings::SettingsStore;
use torchsnap_core::sinks::SinkClosed;

use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, IconBytes, IconFormat, LauncherPort, PostAction, SearchHandle,
    SearchMessage, SearchSink, SourcedEntry,
};

pub struct CoreLauncher {
    host: Arc<GadgetHost>,
    services: Arc<dyn HostServices>,
    settings: Arc<dyn SettingsStore>,
    favicons: Arc<FaviconStore>,
}

impl CoreLauncher {
    pub fn new(
        host: Arc<GadgetHost>,
        services: Arc<dyn HostServices>,
        settings: Arc<dyn SettingsStore>,
        favicons: Arc<FaviconStore>,
    ) -> Self {
        Self {
            host,
            services,
            settings,
            favicons,
        }
    }
}

impl LauncherPort for CoreLauncher {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancelled_in_search = Arc::clone(&cancelled);
        let host = Arc::clone(&self.host);
        runtime::handle().spawn(async move {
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
            host.search(&query, &forward).await;
        });
        SearchHandle::new(move || cancelled.store(true, Ordering::Relaxed))
    }

    fn execute(
        &self,
        source: &str,
        entry_id: &str,
        slot: ActionSlot,
    ) -> Result<PostAction, String> {
        let post_action = self
            .host
            .execute(source, entry_id, core_slot(slot), self.services.as_ref())
            .map_err(|error| format!("{error:#}"))?;
        Ok(convert_post_action(post_action))
    }

    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
        let EntryIcon::AssetIcon(path) = icon else {
            return None;
        };
        let path = path.to_str()?;
        let file = match path.strip_prefix(HOST_FAVICON_SCHEME) {
            Some(rest) => self.resolve_favicon(rest)?,
            None if path.contains("://") => {
                // TODO: gadget-relative assets (`torchsnap-gadget://`) need
                // the gadget source registry; they show the fallback icon.
                return None;
            }
            None => path.to_owned(),
        };
        let extension = std::path::Path::new(&file).extension()?.to_str()?;
        Some(IconBytes {
            format: IconFormat::from_extension(extension)?,
            bytes: std::fs::read(&file).ok()?,
        })
    }

    fn setting(&self, key: &str) -> Option<serde_json::Value> {
        self.settings.get(key)
    }
}

impl CoreLauncher {
    /// `localhost/<key>.<ext>` of a host favicon URL to its cached file.
    fn resolve_favicon(&self, rest: &str) -> Option<String> {
        let file_name = rest.strip_prefix("localhost/")?;
        let (key, extension) = file_name.rsplit_once('.')?;
        self.favicons.resolve(key, extension)
    }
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

/// Quit and the settings windows already ran through the host services
/// when the core hands the action over.
fn convert_post_action(post_action: CorePostAction) -> PostAction {
    match post_action {
        CorePostAction::Dismiss => PostAction::Dismiss,
        // The launcher has no custom views yet; it tells the user.
        CorePostAction::ShowCustomUI { .. } => PostAction::ViewUnavailable,
        CorePostAction::Nothing
        | CorePostAction::KeepOpen
        | CorePostAction::Quit
        | CorePostAction::ShowSettings
        | CorePostAction::OpenSettings
        | CorePostAction::ShowDevtools => PostAction::KeepOpen,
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
        core_types::SearchMessage::Done => Some(SearchMessage::Done),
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
        // No gadget sends data URLs, and the host rewrites app icons into
        // asset icons before entries leave it.
        core_types::EntryIcon::DataUrl(_) | core_types::EntryIcon::AppIcon(_) => None,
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
    fn post_actions_fold_into_what_the_launcher_acts_on() {
        let view = CorePostAction::ShowCustomUI {
            view: "history".into(),
            data: None,
        };
        let folded: Vec<PostAction> = [
            CorePostAction::Dismiss,
            CorePostAction::Nothing,
            CorePostAction::KeepOpen,
            view,
            CorePostAction::ShowSettings,
        ]
        .into_iter()
        .map(convert_post_action)
        .collect();
        assert_eq!(
            folded,
            [
                PostAction::Dismiss,
                PostAction::KeepOpen,
                PostAction::KeepOpen,
                PostAction::ViewUnavailable,
                PostAction::KeepOpen,
            ]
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
            convert_icon(core_types::EntryIcon::AppIcon("com.apple.Safari".into())),
            None
        );
    }
}
