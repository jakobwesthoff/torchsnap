// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::ports::launcher::ResultSource;
use crate::ports::launcher::ViewInput;
use crate::test_support::hits;
use crate::test_support::ids::{address, gid};
use crate::test_support::views::{ViewCall, ViewSession};
use torchsnap_platform::fake::Fake;
use torchsnap_ui_kit::Slot;

use super::*;

#[test]
fn fuzzy_match_finds_chars_in_order() {
    let (_, positions) = fuzzy_match("sfr", "Safari").expect("matches");
    assert_eq!(positions, [0, 2, 4]);
    assert!(fuzzy_match("xyz", "Safari").is_none());
    assert!(fuzzy_match("", "Safari").is_none());
}

#[test]
fn fuzzy_match_gives_utf16_offsets() {
    // The emoji takes two UTF-16 units.
    let (_, positions) = fuzzy_match("ab", "🙂aXb").expect("matches");
    assert_eq!(positions, [2, 4]);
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
    assert_eq!(*source, ResultSource::Catalog);
    assert!(hits::rows(entries).iter().any(|entry| entry.id == "quit"));
    assert!(
        matches!(&messages[1], SearchMessage::Results { source, .. } if *source == ResultSource::Gadget { id: gid("app-torchsnap-bangs") })
    );
    assert!(matches!(messages[2], SearchMessage::Done));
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
            &address("torchsnap", "settings"),
            Slot::Primary,
            crate::test_support::interaction::stamp(),
        )
        .expect_err("no settings window");
    assert!(error.to_string().contains("settings window"));
    assert!(
        backend
            .execute(
                &address("nobody", "nothing"),
                Slot::Primary,
                crate::test_support::interaction::stamp()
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
            &address("web-search", "web:rust"),
            Slot::Primary,
            crate::test_support::interaction::stamp(),
        )
        .expect_err("the opener fails");

    assert!(
        torchsnap_base::error::find_source::<torchsnap_platform::PlatformError>(&**error).is_some(),
        "{error}"
    );
}

/// Asks the real macOS workspace for the icon of a system app.
#[cfg(target_os = "macos")]
#[test]
fn app_icons_come_from_the_workspace() {
    let platform =
        torchsnap_platform::macos::platform(&torchsnap_platform::PlatformSinks::discard());
    let backend = MockLauncher::new(platform);
    let icon = super::app_icon(std::path::Path::new("/System/Applications/Calculator.app"));
    let bytes = backend.icon_bytes(&icon).expect("Calculator has an icon");
    assert_eq!(bytes.format, IconFormat::Png);
    assert!(crate::shared::launcher_parts::icons::decode_icon(&bytes, 72).is_some());
}

/// Asks the real Linux platform for the icon a `.desktop` file names, an
/// SVG it draws as PNG. The file and the SVG lie in a temp folder, as the
/// apps and the icon theme of the machine that runs the test vary.
#[cfg(target_os = "linux")]
#[test]
fn app_icons_come_from_the_desktop_file() {
    let folder = tempfile::tempdir().expect("a temp folder");
    let svg = folder.path().join("calculator.svg");
    std::fs::write(
        &svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#3584e4"/></svg>"##,
    )
    .expect("write the icon");
    let desktop_file = folder.path().join("org.gnome.Calculator.desktop");
    std::fs::write(
        &desktop_file,
        format!(
            "[Desktop Entry]\nType=Application\nName=Calculator\nExec=true\nIcon={}\n",
            svg.display()
        ),
    )
    .expect("write the desktop file");
    let (platform, _) = torchsnap_platform::linux::build(
        &torchsnap_platform::linux::LinuxSession::default(),
        &torchsnap_platform::PlatformSinks::discard(),
    );
    let backend = MockLauncher::new(platform);

    let icon = super::app_icon(&desktop_file);
    let bytes = backend.icon_bytes(&icon).expect("Calculator has an icon");

    assert_eq!(bytes.format, IconFormat::Png);
    assert!(crate::shared::launcher_parts::icons::decode_icon(&bytes, 72).is_some());
}

#[test]
fn url_encoding_escapes_reserved_bytes() {
    assert_eq!(url_encode("a b&ü"), "a%20b%26%C3%BC");
}

// ---- views ----

fn calc_request() -> OpenView {
    OpenView {
        view: "calc".into(),
        surface: torchsnap_gadget_ui::Surface::Launcher,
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
    backend.route_to_view("=", "app-torchsnap-calculator", "calc");
    backend.route_to_view("==", "app-torchsnap-calculator", "entry");
    assert_eq!(
        backend.route("=2"),
        Route::View {
            gadget: gid("app-torchsnap-calculator"),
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
        .open_view(
            &gid("app-torchsnap-calculator"),
            calc_request(),
            Box::new(|_| {}),
        )
        .expect("the mock opens every view");
    let first_session = ViewSession {
        gadget: first.gadget().clone(),
        id: first.id(),
    };
    assert_eq!(first.send(ViewInput::Query("2".into()), None), Some(1));
    first.report_painted(1);
    drop(first);
    let second = backend
        .open_view(
            &gid("app-torchsnap-calculator"),
            calc_request(),
            Box::new(|_| {}),
        )
        .expect("the mock opens every view");

    assert_eq!(
        backend.view_calls(),
        [
            ViewCall::Open(gid("app-torchsnap-calculator"), calc_request()),
            ViewCall::Send(first_session.clone(), ViewInput::Query("2".into())),
            ViewCall::Painted(first_session.clone(), 1),
            ViewCall::Close(first_session.clone()),
            ViewCall::Open(gid("app-torchsnap-calculator"), calc_request()),
        ],
        "close(old) then open(new) arrive in that order"
    );
    assert!(second.id() > first_session.id);
}

#[test]
fn a_test_drives_a_session_through_its_sink() {
    let backend = MockLauncher::new(Fake::new().platform());
    let (seen, received) = std::sync::mpsc::channel();
    let session = backend
        .open_view(
            &gid("app-torchsnap-calculator"),
            calc_request(),
            Box::new(move |message| {
                seen.send(message).expect("the test keeps its receiver");
            }),
        )
        .expect("opens");
    let id = session.id();
    assert!(backend.deliver(
        id.0,
        ViewMessage::Failed {
            session: id,
            reason: "no".into()
        }
    ));
    assert!(matches!(
        received.try_recv(),
        Ok(ViewMessage::Failed { reason, .. }) if reason == "no"
    ));
    drop(session);
    assert!(!backend.deliver(
        id.0,
        ViewMessage::Ended {
            session: id,
            reason: crate::ports::launcher::EndReason::Disabled
        }
    ));
}
