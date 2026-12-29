// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rows the app's own gadgets answer a query with.
//!
//! The picture of a gadget's result row runs the app's launcher over a
//! real gadget host: the built-in gadgets, registered as the app registers
//! them, over the made-up system of a [`SystemFixture`], and the gadgets
//! built as WASM when a [`Setup`] adds them. Ranking, match highlights,
//! titles, subtitles and icons are what the gadgets and the host produce, so
//! a change to a gadget shows in the next gallery run.

use crate::test_support::hits;
use std::sync::Arc;
use std::time::{Duration, Instant};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;

use super::system_fixture::{IconLog, LoggedIcons, SystemFixture, SystemSource};
use crate::ports::launcher::{LauncherPort, Route, SearchMessage, SourcedEntry};
use crate::test_support::builtin_launcher::{BuiltinLauncher, Setup};

/// How long the gadgets get to start and draw their icons.
const START_TIMEOUT: Duration = Duration::from_secs(60);

/// How often the search is asked again while the gadgets start.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The gadgets that list apps and panes, which draw an icon file for
/// every row once they have started.
const ICON_SOURCES: [&str; 2] = ["app-torchsnap-launcher", "app-torchsnap-system-preferences"];

/// The app's launcher over the built-in gadgets that run over a
/// [`SystemFixture`], and what says when they are done starting.
pub(super) struct NativeLauncher {
    pub launcher: Arc<dyn LauncherPort>,
    _gadgets: BuiltinLauncher,
    icon_log: Arc<IconLog>,
    expected_icons: usize,
}

/// The launcher over the built-in gadgets that run over `fixture`. The
/// gadgets are still starting when it returns.
pub(super) fn start(
    fixture: &SystemFixture,
    source: &SystemSource,
    setup: Setup,
) -> Result<NativeLauncher, String> {
    let (apps, panes) = source.resolve(fixture)?;
    let fake = torchsnap_platform::fake::Fake::new();
    {
        let mut state = fake.state();
        state.apps = apps;
        state.settings_panes = panes;
    }
    let mut platform = fake.platform();
    let (icons, icon_log) = LoggedIcons::new(Arc::clone(&source.icons));
    platform.icons = Arc::new(icons);
    platform.applications = Arc::clone(&source.applications);
    let gadgets = BuiltinLauncher::start_with(platform, setup)
        .map_err(|error| format!("start the built-in gadgets: {error:#}"))?;
    Ok(NativeLauncher {
        launcher: gadgets.launcher(),
        _gadgets: gadgets,
        icon_log,
        expected_icons: fixture.icon_count(),
    })
}

impl NativeLauncher {
    /// Where the gadgets keep their homes.
    pub(super) fn workspace(&self) -> &std::path::Path {
        self._gadgets.workspace()
    }

    /// Waits until `view` of `gadget` opens.
    pub(super) fn wait_for_view_to_open(&self, gadget: &str, view: &str) -> Result<(), String> {
        self._gadgets.wait_until_view_opens(gadget, view)
    }

    /// Waits until the launcher routes `query` to a gadget's view. A gadget
    /// that starts on a thread of its own claims its prefix only then, and
    /// until it has, the query is a search.
    #[expect(
        clippy::disallowed_methods,
        reason = "the gallery waits for gadgets that start on threads of their own, bounded by START_TIMEOUT"
    )]
    pub(super) fn wait_for_view(&self, query: &str) -> Result<(), String> {
        let started = Instant::now();
        while !matches!(self.launcher.route(query), Route::View { .. }) {
            if started.elapsed() > START_TIMEOUT {
                return Err(format!(
                    "no gadget claimed the prefix of {query:?} within {START_TIMEOUT:?}"
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        Ok(())
    }

    /// What the launcher's search answers `query` with once the gadgets
    /// have started and drawn the icons of their rows.
    ///
    /// The gadgets start on threads of their own, so the first searches
    /// can come back without the apps or with placeholder icons. The
    /// search is asked again until the answer holds a row and no row of
    /// an icon-drawing gadget still shows a placeholder.
    pub(super) fn search(&self, query: &str) -> Result<Vec<SearchMessage>, String> {
        self.search_until(query, is_settled)
    }

    /// Like [`NativeLauncher::search`], for an answer `accept` takes as
    /// final in place of the one that holds a row and no placeholder icon:
    /// a gadget that looks something up answers with less until the lookup
    /// is in.
    #[expect(
        clippy::disallowed_methods,
        reason = "the gallery waits for gadgets that start on threads of their own, bounded by START_TIMEOUT"
    )]
    pub(super) fn search_until(
        &self,
        query: &str,
        accept: impl Fn(&[SearchMessage]) -> bool,
    ) -> Result<Vec<SearchMessage>, String> {
        let (icon_log, expected_icons) = (&self.icon_log, self.expected_icons);
        let started = Instant::now();
        loop {
            if let Some(failure) = icon_log.failure() {
                return Err(failure);
            }
            let messages = self.ask(query)?;
            if icon_log.requested() >= expected_icons && accept(&messages) {
                return Ok(messages);
            }
            if started.elapsed() > START_TIMEOUT {
                return Err(format!(
                    "the gadgets did not settle within {START_TIMEOUT:?}: {} of {expected_icons} \
                     icons were requested and the answer to {query:?} was {messages:?}",
                    icon_log.requested(),
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// One search, from its first message to its `Done`.
    #[expect(
        clippy::disallowed_methods,
        reason = "the search runs on core's runtime and the gallery waits for its messages, bounded by START_TIMEOUT"
    )]
    fn ask(&self, query: &str) -> Result<Vec<SearchMessage>, String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let handle = self.launcher.search(
            query.to_owned(),
            Box::new(move |message| {
                // The receiver is gone once the search ended.
                drop(sender.send(message));
            }),
        );
        let mut messages = Vec::new();
        loop {
            let message = receiver
                .recv_timeout(START_TIMEOUT)
                .map_err(|error| format!("the search of {query:?} did not end: {error}"))?;
            let done = matches!(message, SearchMessage::Done);
            messages.push(message);
            if done {
                break;
            }
        }
        drop(handle);
        Ok(messages)
    }
}

/// Whether the answer holds a row or an inline view, and no row of a
/// gadget that draws icon files is still waiting for its file. A query the
/// calculator evaluates is answered by its inline view alone.
pub(super) fn is_settled(messages: &[SearchMessage]) -> bool {
    let rows = rows_of(messages);
    let waiting = rows.iter().any(|row| {
        ICON_SOURCES.contains(&row.source.as_str())
            && !matches!(row.icon, Some(EntryIcon::Cached(_)))
    });
    let inline = messages
        .iter()
        .any(|message| matches!(message, SearchMessage::Inline(Some(_))));
    (!rows.is_empty() || inline) && !waiting
}

/// Every row the answer holds, from every source.
pub(super) fn rows_of(messages: &[SearchMessage]) -> Vec<SourcedEntry> {
    messages
        .iter()
        .flat_map(|message| match message {
            SearchMessage::Results { entries, .. } | SearchMessage::Refreshed { entries, .. } => {
                hits::rows(entries)
            }
            _ => Vec::new(),
        })
        .collect()
}
