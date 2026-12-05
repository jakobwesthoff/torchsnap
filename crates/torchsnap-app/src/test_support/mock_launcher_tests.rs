// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::{address, gid};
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
            &address("torchsnap", "settings"),
            ActionSlot::Primary,
            crate::test_support::interaction::stamp(),
        )
        .expect_err("no settings window");
    assert!(error.to_string().contains("settings window"));
    assert_eq!(
        backend.execute(
            &address("torchsnap", "quit"),
            ActionSlot::Primary,
            crate::test_support::interaction::stamp()
        ),
        Ok(PostAction::Quit)
    );
    assert!(
        backend
            .execute(
                &address("nobody", "nothing"),
                ActionSlot::Primary,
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
            ActionSlot::Primary,
            crate::test_support::interaction::stamp(),
        )
        .expect_err("the opener fails");

    assert!(
        torchsnap_core::error::find_source::<torchsnap_platform::PlatformError>(&**error).is_some(),
        "{error}"
    );
}

/// Asks the real macOS workspace for the icon of a system app.
// TODO: a Linux twin against the icon theme, see 01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md.
#[cfg(target_os = "macos")]
#[test]
fn app_icons_come_from_the_workspace() {
    let platform =
        torchsnap_platform::macos::platform(&torchsnap_platform::PlatformSinks::discard());
    let backend = MockLauncher::new(platform);
    let icon = EntryIcon::AssetIcon("/System/Applications/Calculator.app".into());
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
        gadget: gid("calculator"),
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
            gadget: gid("calculator"),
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
            reason: crate::ports::launcher::EndReason::Disabled
        }
    ));
}
