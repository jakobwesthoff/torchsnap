// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::hits;
use std::time::{Duration, Instant};

use torchsnap_builtin_gadgets::clipboard::SeededEntry;
use torchsnap_gadget_services::host_api::clipboard::ClipContent;

use super::*;
use crate::ports::launcher::{
    LauncherPort, OpenView, Route, SearchMessage, SourcedEntry, ViewMessage,
};
use crate::test_support::local_services::{Page, Site};
use crate::test_support::wasm_gadgets::{Edge, build_for_test};

/// How long a test waits for gadgets that start on threads of their own.
const TIMEOUT: Duration = Duration::from_secs(60);

/// A platform with one installed app, which the app launcher answers to
/// "lock".
fn fake_platform() -> Platform {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.state().apps = vec![torchsnap_platform::DiscoveredApp {
        id: "/Applications/Lockbook.app".to_owned(),
        name: "Lockbook".to_owned(),
        path: "/Applications/Lockbook.app".into(),
        bundle_id: None,
        keywords: Vec::new(),
    }];
    fake.platform()
}

/// Asks the search of `launcher` for `query` again, until `found` takes the
/// rows of the answer or the time is up. The gadgets start on threads of
/// their own, so the first answers can be empty.
#[expect(
    clippy::disallowed_methods,
    reason = "a test waits for gadgets that start on threads of their own, bounded by TIMEOUT"
)]
fn rows_until(
    launcher: &dyn LauncherPort,
    query: &str,
    found: impl Fn(&[SourcedEntry]) -> bool,
) -> Vec<SourcedEntry> {
    let started = Instant::now();
    loop {
        let (sender, receiver) = std::sync::mpsc::channel();
        let handle = launcher.search(
            query.to_owned(),
            Box::new(move |message| drop(sender.send(message))),
        );
        let mut rows = Vec::new();
        while let Ok(message) = receiver.recv_timeout(TIMEOUT) {
            match message {
                SearchMessage::Results { entries, .. }
                | SearchMessage::Refreshed { entries, .. } => {
                    rows.extend(hits::rows(&entries));
                }
                SearchMessage::Done => break,
                _ => {}
            }
        }
        drop(handle);
        if found(&rows) {
            return rows;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "no answer to {query:?} was the expected one within {TIMEOUT:?}; the last was {rows:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn text_entry(text: &str, minutes_ago: u32) -> SeededEntry {
    SeededEntry {
        display_text: text.to_owned(),
        contents: vec![ClipContent::Text(text.to_owned())],
        minutes_ago,
    }
}

// =========================================================
// The built-in gadgets
// =========================================================

#[test]
fn a_seeded_clipboard_launcher_runs_the_clipboard_gadget_and_no_other_built_in_gadget() {
    let gadgets = BuiltinLauncher::start_with(
        fake_platform(),
        Setup {
            native: Native::SeededClipboard(vec![text_entry("first", 1)]),
            ..Setup::native()
        },
    )
    .expect("the launcher starts");

    let rows = rows_until(gadgets.launcher().as_ref(), "clipboard", |rows| {
        !rows.is_empty()
    });
    let apps = rows_until(gadgets.launcher().as_ref(), "lock", |_| true);

    assert!(
        rows.iter()
            .all(|row| row.source.as_str() == "app-torchsnap-clipboard-manager")
    );
    assert!(apps.is_empty(), "the app launcher does not run: {apps:?}");
}

/// The control of the two tests around it: the word they search for does
/// answer a row where the app launcher runs.
#[test]
fn a_launcher_with_every_native_gadget_answers_the_installed_app() {
    let gadgets =
        BuiltinLauncher::start_with(fake_platform(), Setup::native()).expect("the launcher starts");

    rows_until(gadgets.launcher().as_ref(), "lock", |rows| {
        rows.iter()
            .any(|row| row.source.as_str() == "app-torchsnap-launcher")
    });
}

#[test]
fn a_launcher_without_native_gadgets_answers_no_built_in_row() {
    let gadgets = BuiltinLauncher::start_with(
        fake_platform(),
        Setup {
            native: Native::None,
            ..Setup::native()
        },
    )
    .expect("the launcher starts");

    let rows = rows_until(gadgets.launcher().as_ref(), "lock", |_| true);

    assert!(rows.is_empty(), "{rows:?}");
}

#[test]
fn a_copy_joins_the_seeded_history_in_the_clipboard_view() {
    let fake = torchsnap_platform::fake::Fake::new();
    let gadgets = BuiltinLauncher::start_with(
        fake.platform(),
        Setup {
            native: Native::SeededClipboard(vec![text_entry("older", 5), text_entry("newer", 1)]),
            ..Setup::native()
        },
    )
    .expect("the launcher starts");
    gadgets
        .wait_until_view_opens("app-torchsnap-clipboard-manager", "history")
        .expect("the gadget starts");
    assert_eq!(listed_in_the_history(&gadgets), [2]);

    fake.copy(torchsnap_platform::ClipboardChange {
        contents: vec![torchsnap_platform::ClipContent::Text("copied".to_owned())],
        origin: torchsnap_platform::ContentOrigin::default(),
    });

    assert_eq!(listed_in_the_history(&gadgets), [3]);
}

/// The entries each list of a newly opened history counts.
#[expect(
    clippy::disallowed_methods,
    reason = "a test waits for the first tree of a view a gadget sends from a thread of its own, bounded by TIMEOUT"
)]
fn listed_in_the_history(gadgets: &BuiltinLauncher) -> Vec<u32> {
    let launcher = gadgets.launcher();
    let (sender, receiver) = std::sync::mpsc::channel();

    let session = launcher
        .open_view(
            &crate::test_support::ids::gid("app-torchsnap-clipboard-manager"),
            OpenView {
                view: "history".to_owned(),
                surface: torchsnap_gadget_ui::Surface::Launcher,
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            Box::new(move |message| drop(sender.send(message))),
        )
        .expect("the history view opens");

    let tree = loop {
        match receiver
            .recv_timeout(TIMEOUT)
            .expect("the view sends a tree")
        {
            ViewMessage::Update {
                tree: Some(tree), ..
            } => break tree,
            _ => continue,
        }
    };
    drop(session);
    tree.collections.iter().map(|list| list.total).collect()
}

// =========================================================
// The gadgets built as WASM
// =========================================================

#[test]
fn a_wasm_gadget_registers_on_the_host_and_claims_its_prefix() {
    let Some(calculator) = build_for_test("app-torchsnap-calculator", Edge::Host) else {
        return;
    };
    let gadgets = BuiltinLauncher::start_with(
        fake_platform(),
        Setup {
            native: Native::None,
            wasm: vec![calculator],
            ..Setup::native()
        },
    )
    .expect("the launcher starts");
    let launcher = gadgets.launcher();

    wait_for_view(launcher.as_ref(), "=1+1");

    assert!(matches!(launcher.route("=1+1"), Route::View { .. }));
    assert!(matches!(launcher.route("1+1"), Route::Plain));
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test waits for a gadget that claims its prefix when it has started on a thread of its own, bounded by TIMEOUT"
)]
fn wait_for_view(launcher: &dyn LauncherPort, query: &str) {
    let started = Instant::now();
    while !matches!(launcher.route(query), Route::View { .. }) {
        assert!(started.elapsed() < TIMEOUT, "no gadget claimed {query:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_metadata_service_of_a_launcher_reads_the_site_it_is_given() {
    let Some(open_url) = build_for_test("app-torchsnap-open-url", Edge::Host) else {
        return;
    };
    let site = Site::serve(vec![Page {
        domain: "example.com",
        title: "A Title From The Made-Up Site",
        favicon_png: crate::test_support::local_services::TORCHSNAP_FAVICON,
    }])
    .expect("the site starts");
    let gadgets = BuiltinLauncher::start_with(
        fake_platform(),
        Setup {
            native: Native::None,
            wasm: vec![open_url],
            site: Some(std::sync::Arc::new(site)),
            ..Setup::native()
        },
    )
    .expect("the launcher starts");

    let rows = rows_until(gadgets.launcher().as_ref(), "example.com", |rows| {
        rows.iter()
            .any(|row| row.title == "A Title From The Made-Up Site")
    });

    let row = rows
        .iter()
        .find(|row| row.title == "A Title From The Made-Up Site")
        .expect("the row carries the title of the page");
    assert_eq!(row.source.as_str(), "app-torchsnap-open-url");
    assert!(
        matches!(
            row.icon,
            Some(torchsnap_gadget_services::host_api::entry_icon::EntryIcon::Favicon(_))
        ),
        "the row shows the favicon the site served: {:?}",
        row.icon
    );
}

#[test]
fn a_wasm_gadget_without_a_build_keeps_the_launcher_from_starting_with_it() {
    let gadget =
        crate::test_support::wasm_gadgets::WasmGadget::bundled("no-such-gadget", Edge::Host);

    let error = gadget.err().expect("no such gadget is staged");

    assert!(error.contains("no-such-gadget has no build"), "{error}");
}
