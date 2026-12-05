// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A stand-in launcher port over the real system but without
//! `torchsnap-core`.
//!
//! It searches the installed apps (with their real icons from the
//! platform's `Icons`) and a few command entries, and answers the way the host
//! does: a catalog batch first, then a slower "query gadget" batch from
//! another thread, then `Done`. Some entries fail on purpose so the
//! footer's error line can be seen. Settings come from the shared
//! `settings.json`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use torchsnap_core::error::SharedError;

use torchsnap_platform::Platform;

use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, IconBytes, IconFormat, LauncherPort, PostAction, SearchHandle,
    SearchMessage, SearchSink, SourcedEntry,
};

/// Folders the app catalog lists, one level deep.
const APP_DIRS: &[&str] = &[
    "/Applications",
    "/Applications/Utilities",
    "/System/Applications",
    "/System/Applications/Utilities",
];

/// The catalog answers almost at once; the query gadget takes as long as
/// a slow WASM gadget does.
const CATALOG_DELAY: Duration = Duration::from_millis(5);
const QUERY_GADGET_DELAY: Duration = Duration::from_millis(120);

struct CatalogItem {
    source: &'static str,
    id: String,
    title: String,
    subtitle: Option<String>,
    icon: EntryIcon,
    actions: Vec<Action>,
}

pub struct MockLauncher {
    catalog: Arc<Vec<CatalogItem>>,
    settings_path: PathBuf,
    platform: Platform,
}

impl MockLauncher {
    pub fn new(settings_path: PathBuf, platform: Platform) -> Self {
        let mut catalog = apps();
        catalog.extend(commands());
        Self {
            catalog: Arc::new(catalog),
            settings_path,
            platform,
        }
    }

    fn dismiss_after(
        &self,
        result: torchsnap_platform::PlatformResult<()>,
    ) -> Result<PostAction, SharedError> {
        result
            .map(|()| PostAction::Dismiss)
            .map_err(SharedError::new)
    }

    fn find(&self, source: &str, entry_id: &str) -> Option<&CatalogItem> {
        self.catalog
            .iter()
            .find(|item| item.source == source && item.id == entry_id)
    }
}

fn apps() -> Vec<CatalogItem> {
    let mut apps: Vec<CatalogItem> = APP_DIRS
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "app"))
        .map(|path| {
            let path_text = path.display().to_string();
            CatalogItem {
                source: "app-launcher",
                id: path_text.clone(),
                title: path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                subtitle: Some(path_text),
                icon: EntryIcon::AssetIcon(path),
                actions: vec![
                    Action::labeled(ActionSlot::Primary, "Open"),
                    Action::labeled(ActionSlot::Secondary, "Reveal in Finder"),
                ],
            }
        })
        .collect();
    apps.sort_by(|a, b| a.id.cmp(&b.id));
    apps.dedup_by(|a, b| a.title == b.title);
    apps
}

fn commands() -> Vec<CatalogItem> {
    let command =
        |id: &str, title: &str, subtitle: &str, icon: &str, actions: Vec<Action>| CatalogItem {
            source: "torchsnap",
            id: id.into(),
            title: title.into(),
            subtitle: Some(subtitle.into()),
            icon: EntryIcon::HeroIcon(icon.into()),
            actions,
        };
    let home = std::env::var("HOME").unwrap_or_default();
    vec![
        command(
            "quit",
            "Quit Torchsnap",
            "Torchsnap",
            "power",
            vec![Action::labeled(ActionSlot::Primary, "Quit")],
        ),
        command(
            "settings",
            "Torchsnap Settings",
            "Torchsnap",
            "cog-6-tooth",
            vec![Action::labeled(ActionSlot::Primary, "Open")],
        ),
        command(
            "downloads",
            "Downloads",
            &format!("{home}/Downloads"),
            "folder",
            vec![
                Action::labeled(ActionSlot::Primary, "Open"),
                Action::unlabeled(ActionSlot::Copy),
                Action::unlabeled(ActionSlot::Reveal),
                Action::labeled(ActionSlot::Delete, "Move to Trash"),
                Action::unlabeled(ActionSlot::OpenSettings),
            ],
        ),
        CatalogItem {
            source: "emoji-picker",
            id: "fire".into(),
            title: "fire".into(),
            subtitle: Some("Emoji".into()),
            icon: EntryIcon::Emoji("🔥".into()),
            actions: vec![Action::labeled(ActionSlot::Primary, "Copy emoji")],
        },
    ]
}

// =========================================================
// Matching
// =========================================================

/// A small fuzzy matcher: the query's chars in order, case-insensitive.
/// Prefix and adjacent matches score higher. Returns the score and the
/// matched char indices.
fn fuzzy_match(query: &str, text: &str) -> Option<(u32, Vec<usize>)> {
    let query: Vec<char> = query.to_lowercase().chars().collect();
    if query.is_empty() {
        return None;
    }
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let mut positions = Vec::with_capacity(query.len());
    let mut next = 0;
    for wanted in &query {
        let found = text[next..].iter().position(|ch| ch == wanted)? + next;
        positions.push(found);
        next = found + 1;
    }
    let adjacent = positions
        .windows(2)
        .filter(|pair| pair[1] == pair[0] + 1)
        .count() as u32;
    let gaps = (positions[positions.len() - 1] - positions[0]) as u32;
    let prefix = if positions[0] == 0 { 200 } else { 0 };
    let word_start = positions
        .iter()
        .filter(|&&index| index > 0 && text[index - 1] == ' ')
        .count() as u32;
    Some((
        (1000 + prefix + 20 * adjacent + 30 * word_start).saturating_sub(gaps),
        positions,
    ))
}

fn search_catalog(catalog: &[CatalogItem], query: &str) -> Vec<SourcedEntry> {
    catalog
        .iter()
        .filter_map(|item| {
            let (score, title_positions) = fuzzy_match(query, &item.title)?;
            Some(SourcedEntry {
                source: item.source.into(),
                id: item.id.clone(),
                title: item.title.clone(),
                subtitle: item.subtitle.clone(),
                icon: Some(item.icon.clone()),
                score,
                title_positions,
                subtitle_positions: Vec::new(),
                actions: item.actions.clone(),
            })
        })
        .collect()
}

/// The slow source: one web search entry for every query.
fn web_search_entry(query: &str) -> SourcedEntry {
    SourcedEntry {
        source: "bangs".into(),
        id: format!("web:{query}"),
        title: format!("Search the web for \u{201c}{query}\u{201d}"),
        subtitle: Some("DuckDuckGo".into()),
        icon: Some(EntryIcon::HeroIcon("globe-alt".into())),
        score: 1,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: vec![
            Action::labeled(ActionSlot::Primary, "Search"),
            Action::labeled(ActionSlot::Copy, "Copy query"),
        ],
    }
}

// =========================================================
// LauncherPort
// =========================================================

impl LauncherPort for MockLauncher {
    #[expect(
        clippy::disallowed_methods,
        reason = "the mock's own search thread sleeps to answer with a real gadget's latency"
    )]
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        let cancelled = Arc::new(AtomicBool::new(false));
        let catalog = self.catalog.clone();
        let cancelled_in_thread = cancelled.clone();
        std::thread::Builder::new()
            .name("mock-search".into())
            .spawn(move || {
                // An empty query has no results, as in the host.
                if query.trim().is_empty() {
                    sink(SearchMessage::Done);
                    return;
                }
                std::thread::sleep(CATALOG_DELAY);
                if cancelled_in_thread.load(Ordering::Relaxed) {
                    return;
                }
                sink(SearchMessage::Results {
                    source: "catalog".into(),
                    entries: search_catalog(&catalog, &query),
                });
                std::thread::sleep(QUERY_GADGET_DELAY);
                if cancelled_in_thread.load(Ordering::Relaxed) {
                    return;
                }
                sink(SearchMessage::Results {
                    source: "bangs".into(),
                    entries: vec![web_search_entry(&query)],
                });
                sink(SearchMessage::Done);
            })
            .expect("a thread can be spawned");
        SearchHandle::new(move || cancelled.store(true, Ordering::Relaxed))
    }

    fn execute(
        &self,
        source: &str,
        entry_id: &str,
        slot: ActionSlot,
    ) -> Result<PostAction, SharedError> {
        if let Some(query) = entry_id.strip_prefix("web:") {
            return match slot {
                ActionSlot::Primary => {
                    let url = format!("https://duckduckgo.com/?q={}", url_encode(query));
                    self.dismiss_after(self.platform.opener.open_url(&url))
                }
                ActionSlot::Copy => self.dismiss_after(self.platform.clipboard.write_text(query)),
                _ => Err(SharedError::msg("this entry has no such action")),
            };
        }
        let item = self
            .find(source, entry_id)
            .ok_or_else(|| SharedError::msg("the entry is no longer available"))?;
        match (item.source, item.id.as_str(), slot) {
            ("app-launcher", path, ActionSlot::Primary) => {
                self.dismiss_after(self.platform.opener.open_path(Path::new(path)))
            }
            ("app-launcher", path, ActionSlot::Secondary) => {
                self.dismiss_after(self.platform.opener.reveal_path(Path::new(path)))
            }
            ("torchsnap", "quit", ActionSlot::Primary) => Ok(PostAction::Quit),
            ("torchsnap", "settings", _) => {
                Err(SharedError::msg("the GPUI launcher has no settings window"))
            }
            ("torchsnap", "downloads", ActionSlot::Primary) => self.dismiss_after(
                self.platform
                    .opener
                    .open_path(Path::new(item.subtitle.as_deref().unwrap_or_default())),
            ),
            ("torchsnap", "downloads", ActionSlot::Copy) => self.dismiss_after(
                self.platform
                    .clipboard
                    .write_text(item.subtitle.as_deref().unwrap_or_default()),
            ),
            ("torchsnap", "downloads", ActionSlot::Reveal) => self.dismiss_after(
                self.platform
                    .opener
                    .reveal_path(Path::new(item.subtitle.as_deref().unwrap_or_default())),
            ),
            // Stands for a host action that leaves the launcher open.
            ("torchsnap", "downloads", ActionSlot::OpenSettings) => Ok(PostAction::KeepOpen),
            ("torchsnap", "downloads", ActionSlot::Delete) => {
                Err(SharedError::msg("the mock backend does not delete folders"))
            }
            ("emoji-picker", _, ActionSlot::Primary) => {
                self.dismiss_after(self.platform.clipboard.write_text("🔥"))
            }
            _ => Err(SharedError::msg(
                "the mock backend does not implement this action",
            )),
        }
    }

    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
        let EntryIcon::AssetIcon(path) = icon else {
            return None;
        };
        if path.extension().is_some_and(|ext| ext == "app") {
            return Some(IconBytes {
                format: IconFormat::Png,
                // 72x72 pixels: a 36 pt row icon at 2x.
                bytes: self.platform.icons.file_icon_png(path, 72).ok()?,
            });
        }
        let format = IconFormat::from_extension(path.extension()?.to_str()?)?;
        Some(IconBytes {
            format,
            bytes: std::fs::read(path).ok()?,
        })
    }

    fn setting(&self, key: &str) -> Option<serde_json::Value> {
        let text = std::fs::read_to_string(&self.settings_path).ok()?;
        let mut settings: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&text).ok()?;
        settings.remove(key)
    }
}

fn url_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use torchsnap_platform::PlatformSinks;
    use torchsnap_platform::fake::Fake;

    use super::*;

    #[test]
    fn fuzzy_match_finds_chars_in_order() {
        let (_, positions) = fuzzy_match("sfr", "Safari").expect("matches");
        assert_eq!(positions, [0, 2, 4]);
        assert!(fuzzy_match("xyz", "Safari").is_none());
        assert!(fuzzy_match("", "Safari").is_none());
    }

    #[test]
    fn prefix_and_adjacent_matches_rank_higher() {
        let (prefix, _) = fuzzy_match("term", "Terminal").expect("matches");
        let (inner, _) = fuzzy_match("term", "Determine").expect("matches");
        assert!(prefix > inner);
    }

    #[test]
    fn search_streams_catalog_then_slow_source_then_done() {
        let backend = MockLauncher::new(
            PathBuf::from("/nonexistent/settings.json"),
            Fake::new().platform(),
        );
        let (sender, receiver) = std::sync::mpsc::channel();
        let _handle = backend.search(
            "quit".into(),
            Box::new(move |message| sender.send(message).expect("receiver alive")),
        );
        let messages: Vec<SearchMessage> = receiver.iter().take(3).collect();
        let SearchMessage::Results { source, entries } = &messages[0] else {
            panic!("catalog first");
        };
        assert_eq!(source, "catalog");
        assert!(entries.iter().any(|entry| entry.id == "quit"));
        assert!(matches!(&messages[1], SearchMessage::Results { source, .. } if source == "bangs"));
        assert_eq!(messages[2], SearchMessage::Done);
    }

    #[test]
    fn a_dropped_handle_stops_the_search() {
        let backend = MockLauncher::new(
            PathBuf::from("/nonexistent/settings.json"),
            Fake::new().platform(),
        );
        let (sender, receiver) = std::sync::mpsc::channel();
        drop(backend.search(
            "quit".into(),
            Box::new(move |message| sender.send(message).expect("receiver alive")),
        ));
        #[expect(
            clippy::disallowed_methods,
            reason = "the test waits on its own channel for a message that must not come"
        )]
        let message = receiver.recv_timeout(Duration::from_millis(300));
        assert!(message.is_err());
    }

    #[test]
    fn failing_actions_report_a_message() {
        let backend = MockLauncher::new(
            PathBuf::from("/nonexistent/settings.json"),
            Fake::new().platform(),
        );
        let error = backend
            .execute("torchsnap", "settings", ActionSlot::Primary)
            .expect_err("no settings window");
        assert!(error.to_string().contains("settings window"));
        assert_eq!(
            backend.execute("torchsnap", "quit", ActionSlot::Primary),
            Ok(PostAction::Quit)
        );
        assert!(
            backend
                .execute("nobody", "nothing", ActionSlot::Primary)
                .is_err()
        );
    }

    #[test]
    fn a_failed_action_keeps_the_platform_error_as_its_cause() {
        let fake = Fake::new();
        fake.fail("Opener::open_url");
        let backend =
            MockLauncher::new(PathBuf::from("/nonexistent/settings.json"), fake.platform());

        let error = backend
            .execute("web-search", "web:rust", ActionSlot::Primary)
            .expect_err("the opener fails");

        assert!(
            torchsnap_core::error::find_source::<torchsnap_platform::PlatformError>(&**error)
                .is_some(),
            "{error}"
        );
    }

    #[test]
    fn settings_come_from_the_json_file() {
        let dir = std::env::temp_dir().join(format!("torchsnap-gpui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir is writable");
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"mascotMode":"sidekick"}"#).expect("temp file is writable");
        let backend = MockLauncher::new(path, Fake::new().platform());
        assert_eq!(backend.setting("mascotMode"), Some("sidekick".into()));
        assert_eq!(backend.setting("missing"), None);
        std::fs::remove_dir_all(&dir).expect("temp dir is removable");
    }

    #[test]
    fn app_icons_come_from_the_workspace() {
        let platform = torchsnap_platform::macos::platform(&PlatformSinks::discard());
        let backend = MockLauncher::new(PathBuf::from("/nonexistent/settings.json"), platform);
        let icon = EntryIcon::AssetIcon(PathBuf::from("/System/Applications/Calculator.app"));
        let bytes = backend.icon_bytes(&icon).expect("Calculator has an icon");
        assert_eq!(bytes.format, IconFormat::Png);
        assert!(crate::shared::launcher_parts::icons::decode_icon(&bytes, 72).is_some());
    }

    #[test]
    fn url_encoding_escapes_reserved_bytes() {
        assert_eq!(url_encode("a b&ü"), "a%20b%26%C3%BC");
    }
}
