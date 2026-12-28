// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A stand-in launcher port over the real system but without the host
//! crates.
//!
//! It searches the installed apps (with their real icons from the
//! platform's `Icons`) and a few command entries, and answers the way the host
//! does: a catalog batch first, then a slower "query gadget" batch from
//! another thread, then `Done`. Some entries fail on purpose so the
//! footer's error line can be seen.

use crate::ports::launcher::ResultSource;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use torchsnap_base::error::SharedError;
use torchsnap_gadget_manifest::{EntryRef, GadgetId, ItemId};
use torchsnap_ui_kit::{Icon, Slot};

use crate::test_support::ids::gid;

use torchsnap_platform::{ClipContent, OpenLimit, Platform, WriteMarks};

use crate::ports::launcher::{
    Action, CollectionExcerpt, IconBytes, IconFormat, LauncherPort, OpenRefused, OpenView,
    PostAction, Route, SearchHandle, SearchMessage, SearchSink, SessionId, SourcedEntry, ViewInput,
    ViewMessage, ViewSession, ViewSink,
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
    icon: Icon,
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
    Open(GadgetId, OpenView),
    Send(ViewSession, ViewInput),
    Activate {
        session: ViewSession,
        version: u64,
        path: String,
        slot: Slot,
    },
    Painted(ViewSession, u64),
    /// The launcher asked for an excerpt of the view's long list or grid.
    Excerpt(ViewSession, CollectionExcerpt),
    /// The launcher asked the host to open link `index` of the markdown at
    /// `path` of a view.
    OpenLink {
        session: ViewSession,
        version: u64,
        path: String,
        index: usize,
    },
    /// The launcher asked the host to close the overlay at `path`.
    Dismiss {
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
    routes: Vec<(String, GadgetId, String)>,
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
            .push((prefix.to_owned(), gid(gadget), view.to_owned()));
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

    fn copy(&self, text: &str) -> Result<PostAction, SharedError> {
        self.dismiss_after(self.platform.clipboard.write(
            vec![ClipContent::Text(text.to_owned())],
            &WriteMarks::default(),
        ))
    }

    fn find(&self, gadget: &str, item_id: &str) -> Option<&CatalogItem> {
        self.catalog
            .iter()
            .find(|item| item.source == gadget && item.id == item_id)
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
                source: "app-torchsnap-launcher",
                id: path_text.clone(),
                title: path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                subtitle: Some(path_text.clone()),
                icon: Icon::AssetIcon(path_text.clone()),
                actions: vec![
                    Action::labeled(Slot::Primary, "Open"),
                    Action::labeled(Slot::Secondary, "Reveal in Finder"),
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
            icon: Icon::HeroIcon(icon.into()),
            actions,
        };
    let home = std::env::var("HOME").unwrap_or_default();
    vec![
        command(
            "quit",
            "Quit Torchsnap",
            "Torchsnap",
            "power",
            vec![Action::labeled(Slot::Primary, "Quit")],
        ),
        command(
            "settings",
            "Torchsnap Settings",
            "Torchsnap",
            "cog-6-tooth",
            vec![Action::labeled(Slot::Primary, "Open")],
        ),
        command(
            "downloads",
            "Downloads",
            &format!("{home}/Downloads"),
            "folder",
            vec![
                Action::labeled(Slot::Primary, "Open"),
                Action::unlabeled(Slot::Copy),
                Action::unlabeled(Slot::Reveal),
                Action::labeled(Slot::Delete, "Move to Trash"),
                Action::unlabeled(Slot::OpenSettings),
            ],
        ),
        CatalogItem {
            source: "app-torchsnap-emoji-picker",
            id: "fire".into(),
            title: "fire".into(),
            subtitle: Some("Emoji".into()),
            icon: Icon::Emoji("🔥".into()),
            actions: vec![Action::labeled(Slot::Primary, "Copy emoji")],
        },
    ]
}

// =========================================================
// Matching
// =========================================================

/// A small fuzzy matcher: the query's chars in order, case-insensitive.
/// Prefix and adjacent matches score higher. Returns the score and the
/// UTF-16 offsets of the matched chars, as the host sends them.
fn fuzzy_match(query: &str, text: &str) -> Option<(u32, Vec<u32>)> {
    let query: Vec<char> = query.to_lowercase().chars().collect();
    if query.is_empty() {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    // Each char is lowered on its own, so a matched index stays one of
    // `chars` even where lowering a char gives more than one.
    let text: Vec<char> = chars
        .iter()
        .map(|ch| ch.to_lowercase().next().unwrap_or(*ch))
        .collect();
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
    let utf16_offsets = positions
        .iter()
        .map(|&index| chars[..index].iter().map(|ch| ch.len_utf16() as u32).sum())
        .collect();
    Some((
        (1000 + prefix + 20 * adjacent + 30 * word_start).saturating_sub(gaps),
        utf16_offsets,
    ))
}

fn search_catalog(catalog: &[CatalogItem], query: &str) -> Vec<SourcedEntry> {
    catalog
        .iter()
        .filter_map(|item| {
            let (score, title_positions) = fuzzy_match(query, &item.title)?;
            Some(SourcedEntry {
                source: gid(item.source),
                id: ItemId::new(item.id.clone()),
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
        source: gid("app-torchsnap-bangs"),
        id: ItemId::new(format!("web:{query}")),
        title: format!("Search the web for \u{201c}{query}\u{201d}"),
        subtitle: Some("DuckDuckGo".into()),
        icon: Some(Icon::HeroIcon("globe-alt".into())),
        score: 1,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: vec![
            Action::labeled(Slot::Primary, "Search"),
            Action::labeled(Slot::Copy, "Copy query"),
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
                    source: ResultSource::Catalog,
                    entries: search_catalog(&catalog, &query),
                });
                std::thread::sleep(QUERY_GADGET_DELAY);
                if cancelled_in_thread.load(Ordering::Relaxed) {
                    return;
                }
                sink(SearchMessage::Results {
                    source: ResultSource::Gadget {
                        id: gid("app-torchsnap-bangs"),
                    },
                    entries: vec![web_search_entry(&query)],
                });
                sink(SearchMessage::Done);
            })
            .expect("a thread can be spawned");
        SearchHandle::new(move || cancelled.store(true, Ordering::Relaxed))
    }

    fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        _stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, SharedError> {
        if let Some(query) = entry.item.as_str().strip_prefix("web:") {
            return match slot {
                Slot::Primary => {
                    let url = format!("https://duckduckgo.com/?q={}", url_encode(query));
                    self.dismiss_after(self.platform.opener.open_url(&url, &OpenLimit::none()))
                }
                Slot::Copy => self.copy(query),
                _ => Err(SharedError::msg("this entry has no such action")),
            };
        }
        let item = self
            .find(entry.gadget.as_str(), entry.item.as_str())
            .ok_or_else(|| SharedError::msg("the entry is no longer available"))?;
        match (item.source, item.id.as_str(), slot) {
            ("app-torchsnap-launcher", path, Slot::Primary) => self.dismiss_after(
                self.platform
                    .opener
                    .open_path(Path::new(path), &OpenLimit::none()),
            ),
            ("app-torchsnap-launcher", path, Slot::Secondary) => self.dismiss_after(
                self.platform
                    .opener
                    .reveal_path(Path::new(path), &OpenLimit::none()),
            ),
            ("torchsnap", "settings", _) => {
                Err(SharedError::msg("the GPUI launcher has no settings window"))
            }
            ("torchsnap", "downloads", Slot::Primary) => {
                self.dismiss_after(self.platform.opener.open_path(
                    Path::new(item.subtitle.as_deref().unwrap_or_default()),
                    &OpenLimit::none(),
                ))
            }
            ("torchsnap", "downloads", Slot::Copy) => {
                self.copy(item.subtitle.as_deref().unwrap_or_default())
            }
            ("torchsnap", "downloads", Slot::Reveal) => {
                self.dismiss_after(self.platform.opener.reveal_path(
                    Path::new(item.subtitle.as_deref().unwrap_or_default()),
                    &OpenLimit::none(),
                ))
            }
            // Stands for a host action that leaves the launcher open.
            ("torchsnap", "downloads", Slot::OpenSettings) => Ok(PostAction::KeepOpen),
            ("torchsnap", "downloads", Slot::Delete) => {
                Err(SharedError::msg("the mock backend does not delete folders"))
            }
            ("app-torchsnap-emoji-picker", _, Slot::Primary) => self.copy("🔥"),
            _ => Err(SharedError::msg(
                "the mock backend does not implement this action",
            )),
        }
    }

    /// The mock's searches answer with rows only, so no inline view can be
    /// on screen to run.
    fn execute_inline(
        &self,
        _owner: &GadgetId,
        _key: &str,
        _serial: u64,
        _slot: Slot,
        _stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, SharedError> {
        Err(SharedError::msg("the mock backend shows no inline view"))
    }

    fn icon_bytes(&self, icon: &Icon) -> Option<IconBytes> {
        let Icon::AssetIcon(path) = icon else {
            return None;
        };
        let path = std::path::Path::new(path);
        // An app is its bundle on macOS and its `.desktop` file on Linux;
        // the platform draws the icon either names.
        if path
            .extension()
            .is_some_and(|ext| ext == "app" || ext == "desktop")
        {
            // 72x72 pixels: a 36 pt row icon at 2x.
            let torchsnap_platform::IconImage::Png(bytes) =
                self.platform.icons.file_icon(path, 72).ok()?
            else {
                return None;
            };
            return Some(IconBytes {
                format: IconFormat::Png,
                bytes,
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
        gadget: &GadgetId,
        request: OpenView,
        sink: ViewSink,
    ) -> Result<ViewSession, OpenRefused> {
        let mut views = self.views();
        views.next_id += 1;
        let session = ViewSession {
            gadget: gadget.clone(),
            id: SessionId(views.next_id),
        };
        views.calls.push(ViewCall::Open(gadget.clone(), request));
        views.sinks.insert(session.id.0, sink);
        Ok(session)
    }

    fn send(
        &self,
        session: &ViewSession,
        input: ViewInput,
        _stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> Option<u64> {
        let mut views = self.views();
        if !views.sinks.contains_key(&session.id.0) {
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
        slot: Slot,
        _activation: crate::views::activation::UserActivation,
    ) -> bool {
        let mut views = self.views();
        views.calls.push(ViewCall::Activate {
            session: session.clone(),
            version,
            path: path.to_owned(),
            slot,
        });
        views.sinks.contains_key(&session.id.0)
    }

    fn report_painted(&self, session: &ViewSession, version: u64) {
        self.views()
            .calls
            .push(ViewCall::Painted(session.clone(), version));
    }

    fn collection_excerpt(&self, session: &ViewSession, excerpt: CollectionExcerpt) {
        self.views()
            .calls
            .push(ViewCall::Excerpt(session.clone(), excerpt));
    }

    fn open_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        index: usize,
        _activation: crate::views::activation::UserActivation,
    ) -> bool {
        let mut views = self.views();
        views.calls.push(ViewCall::OpenLink {
            session: session.clone(),
            version,
            path: path.to_owned(),
            index,
        });
        views.sinks.contains_key(&session.id.0)
    }

    fn dismiss_view(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        _activation: crate::views::activation::UserActivation,
    ) -> bool {
        let mut views = self.views();
        views.calls.push(ViewCall::Dismiss {
            session: session.clone(),
            version,
            path: path.to_owned(),
        });
        views.sinks.contains_key(&session.id.0)
    }

    fn close(&self, session: &ViewSession) {
        let mut views = self.views();
        views.calls.push(ViewCall::Close(session.clone()));
        views.sinks.remove(&session.id.0);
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
#[path = "mock_launcher_tests.rs"]
mod tests;
