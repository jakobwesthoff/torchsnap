// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::hits;
use std::time::Duration;

use super::*;
use crate::ports::launcher::{LauncherPort, Route, SearchMessage, SourcedEntry};
use crate::test_support::clipboard_history::CLIPBOARD;
use crate::test_support::local_services::{Page, Site};
use crate::test_support::wasm_gadgets::{Edge, build_for_test};

/// How long a test waits for the next message of a gadget.
const TIMEOUT: Duration = Duration::from_secs(60);

/// A platform with nothing installed and an empty clipboard.
fn fake_platform() -> Platform {
    torchsnap_platform::fake::Fake::new().platform()
}

/// Asks the search of `gadgets` for `query` again, until `found` takes the
/// rows of the answer.
fn rows_until(
    gadgets: &GadgetLauncher,
    query: &str,
    found: impl Fn(&[SourcedEntry]) -> bool,
) -> Vec<SourcedEntry> {
    let launcher = gadgets.launcher();
    gadgets
        .wait_until(|| {
            let rows = rows_of_one_search(launcher.as_ref(), query);
            Ok(if found(&rows) {
                ControlFlow::Break(rows)
            } else {
                ControlFlow::Continue(format!("the answer to {query:?} was {rows:?}"))
            })
        })
        .unwrap_or_else(|error| panic!("{error}"))
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test waits for the messages of a search that runs on core's runtime, bounded by TIMEOUT"
)]
fn rows_of_one_search(launcher: &dyn LauncherPort, query: &str) -> Vec<SourcedEntry> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = launcher.search(
        query.to_owned(),
        Box::new(move |message| drop(sender.send(message))),
    );
    let mut rows = Vec::new();
    while let Ok(message) = receiver.recv_timeout(TIMEOUT) {
        match message {
            SearchMessage::Results { entries, .. } | SearchMessage::Refreshed { entries, .. } => {
                rows.extend(hits::rows(&entries));
            }
            SearchMessage::Done => break,
            _ => {}
        }
    }
    drop(handle);
    rows
}

// =========================================================
// The clipboard gadget
// =========================================================

#[test]
fn a_launcher_with_the_clipboard_gadget_answers_its_row() {
    let Some(clipboard) = build_for_test(CLIPBOARD, Edge::Host) else {
        return;
    };
    let gadgets = GadgetLauncher::start_with(
        fake_platform(),
        Setup {
            wasm: vec![clipboard],
            ..Setup::default()
        },
    )
    .expect("the launcher starts");

    rows_until(&gadgets, "clipboard", |rows| {
        rows.iter().any(|row| row.source.as_str() == CLIPBOARD)
    });
}

// =========================================================
// The gadgets built as WASM
// =========================================================

#[test]
fn a_wasm_gadget_registers_on_the_host_and_claims_its_prefix() {
    let Some(calculator) = build_for_test("app-torchsnap-calculator", Edge::Host) else {
        return;
    };
    let gadgets = GadgetLauncher::start_with(
        fake_platform(),
        Setup {
            wasm: vec![calculator],
            ..Setup::default()
        },
    )
    .expect("the launcher starts");
    let launcher = gadgets.launcher();

    gadgets
        .wait_until_prefix_is_claimed("=1+1")
        .unwrap_or_else(|error| panic!("{error}"));

    assert!(matches!(launcher.route("=1+1"), Route::View { .. }));
    assert!(matches!(launcher.route("1+1"), Route::Plain));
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
    let gadgets = GadgetLauncher::start_with(
        fake_platform(),
        Setup {
            wasm: vec![open_url],
            site: Some(std::sync::Arc::new(site)),
            ..Setup::default()
        },
    )
    .expect("the launcher starts");

    let rows = rows_until(&gadgets, "example.com", |rows| {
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

/// The fixture passes the check of the API version in its manifest, as a
/// build does that is older than a change of the interface within one
/// version.
#[test]
fn a_wasm_gadget_the_host_refuses_ends_a_wait_with_the_reason_and_the_command_to_run() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../torchsnap-gadget-runtime/tests/fixtures/changed-type-gadget");
    let manifest =
        std::fs::read_to_string(fixture.join("manifest.toml")).expect("the manifest reads");
    let component =
        std::fs::read(fixture.join("changed_type_gadget.wasm")).expect("the component reads");
    let (_folder, archive) = torchsnap_gadget_services::gadget_source::test_helpers::write_archive(
        &manifest,
        &[("changed_type_gadget.wasm", &component)],
    );
    let stale = WasmGadget::at(
        "changed-type-gadget",
        archive,
        Edge::Host,
        "just build-it-again",
    )
    .expect("the version of its API is the host's");
    let gadgets = GadgetLauncher::start_with(
        fake_platform(),
        Setup {
            wasm: vec![stale],
            ..Setup::default()
        },
    )
    .expect("the launcher starts");

    let error = gadgets
        .wait_until_prefix_is_claimed("anything")
        .expect_err("the gadget does not run");

    assert!(
        error.starts_with("changed-type-gadget did not start: "),
        "{error}"
    );
    assert!(error.contains("type-checking export"), "{error}");
    assert!(error.ends_with("Run `just build-it-again`"), "{error}");
}
