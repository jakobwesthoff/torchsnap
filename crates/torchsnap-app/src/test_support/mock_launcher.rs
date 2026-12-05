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
//! footer's error line can be seen.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use torchsnap_core::error::SharedError;

use torchsnap_platform::{OpenLimit, Platform};

use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, IconBytes, IconFormat, LauncherPort, OpenViewRequest,
    PostAction, Route, SearchHandle, SearchMessage, SearchSink, SourcedEntry, ViewInput,
    ViewMessage, ViewRefused, ViewSession, ViewSink, ViewWindow,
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
    platform: Platform,
    views: Mutex<MockViews>,
}

/// A view call the mock received, in the order it came.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewCall {
    Open(OpenViewRequest),
    Send(ViewSession, ViewInput),
    Activate {
        session: ViewSession,
        version: u64,
        path: String,
        slot: ActionSlot,
    },
    Painted(ViewSession, u64),
    /// The launcher asked for a window of the view's long list.
    Window(ViewSession, ViewWindow),
    /// The launcher asked the host to open a markdown link of a view.
    OpenLink {
        session: ViewSession,
        version: u64,
        path: String,
    },
    Close(ViewSession),
}

/// What the mock knows of views: the routes a test scripted, every call,
/// and the sink of each session it opened, which a test drives.
#[derive(Default)]
struct MockViews {
    /// Prefixes that lead to a view, as `(prefix, gadget, view)`.
    routes: Vec<(String, String, String)>,
    calls: Vec<ViewCall>,
    sinks: HashMap<u64, ViewSink>,
    next_id: u64,
    next_seq: u64,
}

impl MockLauncher {
    pub fn new(platform: Platform) -> Self {
        let mut catalog = apps();
        catalog.extend(commands());
        Self {
            catalog: Arc::new(catalog),
            platform,
            views: Mutex::default(),
        }
    }

    fn views(&self) -> std::sync::MutexGuard<'_, MockViews> {
        self.views
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Lets `prefix` lead to the view `view` of `gadget`.
    pub fn route_to_view(&self, prefix: &str, gadget: &str, view: &str) {
        self.views()
            .routes
            .push((prefix.to_owned(), gadget.to_owned(), view.to_owned()));
    }

    /// Every view call so far, in order.
    pub fn view_calls(&self) -> Vec<ViewCall> {
        self.views().calls.clone()
    }

    /// Hands `message` to the sink of session `id`, as the host would.
    /// `false` when no session of that id was opened.
    pub fn deliver(&self, id: u64, message: ViewMessage) -> bool {
        let views = self.views();
        match views.sinks.get(&id) {
            Some(sink) => {
                sink(message);
                true
            }
            None => false,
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
        _stamp: torchsnap_core::gadgets::UserStamp,
    ) -> Result<PostAction, SharedError> {
        if let Some(query) = entry_id.strip_prefix("web:") {
            return match slot {
                ActionSlot::Primary => {
                    let url = format!("https://duckduckgo.com/?q={}", url_encode(query));
                    self.dismiss_after(self.platform.opener.open_url(&url, &OpenLimit::none()))
                }
                ActionSlot::Copy => self.dismiss_after(self.platform.clipboard.write_text(query)),
                _ => Err(SharedError::msg("this entry has no such action")),
            };
        }
        let item = self
            .find(source, entry_id)
            .ok_or_else(|| SharedError::msg("the entry is no longer available"))?;
        match (item.source, item.id.as_str(), slot) {
            ("app-launcher", path, ActionSlot::Primary) => self.dismiss_after(
                self.platform
                    .opener
                    .open_path(Path::new(path), &OpenLimit::none()),
            ),
            ("app-launcher", path, ActionSlot::Secondary) => self.dismiss_after(
                self.platform
                    .opener
                    .reveal_path(Path::new(path), &OpenLimit::none()),
            ),
            ("torchsnap", "quit", ActionSlot::Primary) => Ok(PostAction::Quit),
            ("torchsnap", "settings", _) => {
                Err(SharedError::msg("the GPUI launcher has no settings window"))
            }
            ("torchsnap", "downloads", ActionSlot::Primary) => {
                self.dismiss_after(self.platform.opener.open_path(
                    Path::new(item.subtitle.as_deref().unwrap_or_default()),
                    &OpenLimit::none(),
                ))
            }
            ("torchsnap", "downloads", ActionSlot::Copy) => self.dismiss_after(
                self.platform
                    .clipboard
                    .write_text(item.subtitle.as_deref().unwrap_or_default()),
            ),
            ("torchsnap", "downloads", ActionSlot::Reveal) => {
                self.dismiss_after(self.platform.opener.reveal_path(
                    Path::new(item.subtitle.as_deref().unwrap_or_default()),
                    &OpenLimit::none(),
                ))
            }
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

    /// The mock's searches answer with rows only, so no inline view can be
    /// on screen to run.
    fn execute_inline(
        &self,
        _owner: &str,
        _key: &str,
        _serial: u64,
        _slot: ActionSlot,
        _stamp: torchsnap_core::gadgets::UserStamp,
    ) -> Result<PostAction, SharedError> {
        Err(SharedError::msg("the mock backend shows no inline view"))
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

    // The mock opens every view it is asked for and records each call; a
    // test drives the session through `deliver`.

    fn route(&self, query: &str) -> Route {
        let views = self.views();
        views
            .routes
            .iter()
            .filter(|(prefix, _, _)| query.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _, _)| prefix.len())
            .map_or(Route::Plain, |(prefix, gadget, view)| Route::View {
                gadget: gadget.clone(),
                view: view.clone(),
                prefix: prefix.clone(),
            })
    }

    fn open_view(
        &self,
        request: OpenViewRequest,
        sink: ViewSink,
    ) -> Result<ViewSession, ViewRefused> {
        let mut views = self.views();
        views.next_id += 1;
        let session = ViewSession {
            gadget: request.gadget.clone(),
            id: views.next_id,
        };
        views.calls.push(ViewCall::Open(request));
        views.sinks.insert(session.id, sink);
        Ok(session)
    }

    fn send(
        &self,
        session: &ViewSession,
        input: ViewInput,
        _stamp: Option<torchsnap_core::gadgets::UserStamp>,
    ) -> Option<u64> {
        let mut views = self.views();
        if !views.sinks.contains_key(&session.id) {
            return None;
        }
        views.calls.push(ViewCall::Send(session.clone(), input));
        views.next_seq += 1;
        Some(views.next_seq)
    }

    fn activate(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: ActionSlot,
        _activation: crate::views::activation::UserActivation,
    ) -> bool {
        let mut views = self.views();
        views.calls.push(ViewCall::Activate {
            session: session.clone(),
            version,
            path: path.to_owned(),
            slot,
        });
        views.sinks.contains_key(&session.id)
    }

    fn report_painted(&self, session: &ViewSession, version: u64) {
        self.views()
            .calls
            .push(ViewCall::Painted(session.clone(), version));
    }

    fn collection_window(&self, session: &ViewSession, window: ViewWindow) {
        self.views()
            .calls
            .push(ViewCall::Window(session.clone(), window));
    }

    fn close(&self, session: &ViewSession) {
        let mut views = self.views();
        views.calls.push(ViewCall::Close(session.clone()));
        views.sinks.remove(&session.id);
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
    use std::path::PathBuf;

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
        let backend = MockLauncher::new(Fake::new().platform());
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
        let backend = MockLauncher::new(Fake::new().platform());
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
        let backend = MockLauncher::new(Fake::new().platform());
        let error = backend
            .execute(
                "torchsnap",
                "settings",
                ActionSlot::Primary,
                crate::interaction::stamp_for_test(),
            )
            .expect_err("no settings window");
        assert!(error.to_string().contains("settings window"));
        assert_eq!(
            backend.execute(
                "torchsnap",
                "quit",
                ActionSlot::Primary,
                crate::interaction::stamp_for_test()
            ),
            Ok(PostAction::Quit)
        );
        assert!(
            backend
                .execute(
                    "nobody",
                    "nothing",
                    ActionSlot::Primary,
                    crate::interaction::stamp_for_test()
                )
                .is_err()
        );
    }

    #[test]
    fn a_failed_action_keeps_the_platform_error_as_its_cause() {
        let fake = Fake::new();
        fake.fail("Opener::open_url");
        let backend = MockLauncher::new(fake.platform());

        let error = backend
            .execute(
                "web-search",
                "web:rust",
                ActionSlot::Primary,
                crate::interaction::stamp_for_test(),
            )
            .expect_err("the opener fails");

        assert!(
            torchsnap_core::error::find_source::<torchsnap_platform::PlatformError>(&**error)
                .is_some(),
            "{error}"
        );
    }

    #[test]
    fn app_icons_come_from_the_workspace() {
        let platform = torchsnap_platform::macos::platform(&PlatformSinks::discard());
        let backend = MockLauncher::new(platform);
        let icon = EntryIcon::AssetIcon(PathBuf::from("/System/Applications/Calculator.app"));
        let bytes = backend.icon_bytes(&icon).expect("Calculator has an icon");
        assert_eq!(bytes.format, IconFormat::Png);
        assert!(crate::shared::launcher_parts::icons::decode_icon(&bytes, 72).is_some());
    }

    #[test]
    fn url_encoding_escapes_reserved_bytes() {
        assert_eq!(url_encode("a b&ü"), "a%20b%26%C3%BC");
    }

    // ---- views ----

    fn calc_request() -> OpenViewRequest {
        OpenViewRequest {
            gadget: "calculator".into(),
            view: "calc".into(),
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        }
    }

    #[test]
    fn a_scripted_prefix_routes_to_its_view_and_the_longest_prefix_wins() {
        let backend = MockLauncher::new(Fake::new().platform());
        assert_eq!(backend.route("=2"), Route::Plain);
        backend.route_to_view("=", "calculator", "calc");
        backend.route_to_view("==", "calculator", "entry");
        assert_eq!(
            backend.route("=2"),
            Route::View {
                gadget: "calculator".into(),
                view: "calc".into(),
                prefix: "=".into()
            }
        );
        assert!(matches!(backend.route("==x"), Route::View { view, .. } if view == "entry"));
    }

    #[test]
    fn view_calls_are_recorded_in_the_order_they_came() {
        let backend = MockLauncher::new(Fake::new().platform());
        let first = backend
            .open_view(calc_request(), Box::new(|_| {}))
            .expect("the mock opens every view");
        assert_eq!(
            backend.send(&first, ViewInput::Query("2".into()), None),
            Some(1)
        );
        backend.report_painted(&first, 1);
        backend.close(&first);
        let second = backend
            .open_view(calc_request(), Box::new(|_| {}))
            .expect("the mock opens every view");

        assert_eq!(
            backend.view_calls(),
            [
                ViewCall::Open(calc_request()),
                ViewCall::Send(first.clone(), ViewInput::Query("2".into())),
                ViewCall::Painted(first.clone(), 1),
                ViewCall::Close(first.clone()),
                ViewCall::Open(calc_request()),
            ],
            "close(old) then open(new) arrive in that order"
        );
        assert!(second.id > first.id);
        assert_eq!(
            backend.send(&first, ViewInput::Query("x".into()), None),
            None
        );
    }

    #[test]
    fn a_test_drives_a_session_through_its_sink() {
        let backend = MockLauncher::new(Fake::new().platform());
        let (seen, received) = std::sync::mpsc::channel();
        let session = backend
            .open_view(
                calc_request(),
                Box::new(move |message| {
                    seen.send(message).expect("the test keeps its receiver");
                }),
            )
            .expect("opens");
        assert!(backend.deliver(
            session.id,
            ViewMessage::Failed {
                session: session.id,
                reason: "no".into()
            }
        ));
        assert!(matches!(
            received.try_recv(),
            Ok(ViewMessage::Failed { reason, .. }) if reason == "no"
        ));
        backend.close(&session);
        assert!(!backend.deliver(
            session.id,
            ViewMessage::Ended {
                session: session.id,
                reason: crate::ports::launcher::ViewEnd::Disabled
            }
        ));
    }
}
