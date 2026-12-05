// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::testing::{self, Fakes};

fn started() -> testing::TestGadget<HelloWorld> {
    testing::start::<HelloWorld>().expect("hello-world starts")
}

#[test]
fn start_generates_the_petnames_the_search_finds() {
    let mut gadget = started();
    let name = testing::with_gadget(&mut gadget, |hello| hello.petnames[0].clone());
    let (response, _) = testing::query(&gadget, &name);
    assert!(
        response.rows().iter().any(|row| row.item.key() == name),
        "the first petname is among the rows for itself"
    );
}

#[test]
fn an_empty_query_takes_no_part_in_the_search() {
    let gadget = started();
    assert!(testing::query(&gadget, "").0.is_nothing());
}

#[test]
fn the_bang_prefix_belongs_to_the_echo_view_and_no_search_runs_behind_it() {
    assert!(<HelloWorld as Gadget>::PREFIXES.is_empty());
    let views = <HelloWorld as torchsnap_gadget_sdk::GadgetViews>::views();
    assert_eq!(views.len(), 1);
    assert_eq!(
        (views[0].name.as_str(), views[0].prefix.as_deref()),
        ("echo", Some("!"))
    );
    let gadget = started();
    assert!(testing::query_with_prefix(&gadget, "!", "x").0.is_nothing());
}

#[test]
fn the_echo_view_shows_the_typed_text_and_copies_it() {
    let gadget = started();
    let mut echo =
        testing::open::<EchoView>(&gadget, OpenRequest::new("")).expect("the view opens");
    let _ = echo.query("hi there");

    assert_eq!(
        echo.outline(),
        ["option \"hi there\" 1 of 1"],
        "the echo is the one stop"
    );
    let cmd = echo.run_slot("echo", Slot::Primary);
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("hi there"));
}

#[test]
fn the_echo_view_greets_above_the_echo() {
    let gadget = started();
    let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("x")).expect("opens");
    let header: Vec<String> = echo
        .tree()
        .header()
        .iter()
        .flat_map(testing::content_text)
        .collect();
    assert_eq!(header, ["Hello from WASM gadget!"]);
}

#[test]
fn an_empty_query_shows_the_hint_without_actions() {
    let gadget = started();
    let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("")).expect("opens");
    let inline = echo.tree().inline().expect("the echo");
    assert_eq!(inline.title(), "Type something after !");
    assert!(inline.actions().primary.is_none());
}

#[test]
fn the_manifest_asks_for_no_inline_view() {
    assert!(!include_str!("../manifest.toml").contains("inline-view"));
}

#[test]
fn the_fetch_slot_loads_example_com_and_shows_what_came_back() {
    let gadget = started();
    let mut echo = testing::open::<EchoView>(&gadget, OpenRequest::new("hi")).expect("opens");

    let started_cmd = echo.run_slot("echo", Slot::Secondary);

    assert_eq!(started_cmd.effects(), []);
    assert_eq!(echo.tree().status(), Some("Loading"));
    let pending = echo.pending();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!(pending[0].target, "https://example.com/");

    let answered = echo.answer_http(0, testing::http_ok(vec![b'x'; 1_256]));

    assert_eq!(answered.effects(), []);
    assert_eq!(echo.tree().status(), Some("200, 1256 bytes"));
    assert!(echo.pending().is_empty());
}

#[test]
fn a_failed_fetch_shows_why() {
    let gadget = started();
    let mut echo = testing::open::<EchoView>(&gadget, OpenRequest::new("hi")).expect("opens");
    let _ = echo.run_slot("echo", Slot::Secondary);

    let _ = echo.answer_http(0, Err(torchsnap_gadget_sdk::http::HttpError::Timeout));

    let status = echo.tree().status().expect("a status");
    assert!(status.starts_with("Could not fetch: "), "{status}");
}

#[test]
fn a_second_fetch_replaces_the_first() {
    let gadget = started();
    let mut echo = testing::open::<EchoView>(&gadget, OpenRequest::new("hi")).expect("opens");
    let _ = echo.run_slot("echo", Slot::Secondary);
    let first = echo.pending()[0].id;

    let _ = echo.run_slot("echo", Slot::Secondary);

    assert_eq!(Fakes::current().cancelled_requests(), [first]);
    assert_eq!(echo.pending().len(), 1);
}

#[test]
fn an_empty_echo_offers_no_fetch() {
    let gadget = started();
    let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("")).expect("opens");
    assert!(
        echo.tree()
            .inline()
            .expect("the hint")
            .actions()
            .secondary
            .is_none()
    );
}

#[test]
fn the_manifest_grants_the_one_origin_the_fetch_needs() {
    let manifest = include_str!("../manifest.toml");
    assert!(
        manifest.contains("origins = [\"https://example.com\"]"),
        "{manifest}"
    );
}

#[test]
fn the_catalog_holds_the_greeting_entry() {
    let gadget = started();
    let entries = testing::catalog(&gadget);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].key(), "greet");
    assert_eq!(entries[0].title_text(), "Say Hello");
    assert_eq!(
        entries[0].actions().primary,
        Some(Action::labeled("Run", Command::Greet))
    );
}

#[test]
fn greeting_dismisses_the_launcher() {
    let mut gadget = started();
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::Greet));
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
}

#[test]
fn copying_a_name_writes_it_to_the_clipboard_and_dismisses() {
    let mut gadget = started();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::CopyName("brave-otter".into())),
    );
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("brave-otter"));
}

#[test]
fn a_failing_clipboard_shows_the_error_as_the_host_shows_a_failed_action() {
    let mut gadget = started();
    Fakes::current().fail_clipboard(true);
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::CopyName("brave-otter".into())),
    );
    match cmd.effects().as_slice() {
        [Effect::ShowMessage(text)] => {
            assert!(text.starts_with("copy to clipboard: "), "{text}")
        }
        other => panic!("expected the failure message, got {other:?}"),
    }
    let errors = Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Error))
        .count();
    assert_eq!(errors, 0, "the host records the failed action itself");
}

#[test]
fn stopping_the_gadget_says_so_in_the_console() {
    let mut gadget = started();
    testing::restart(&mut gadget).expect("restarts");
    let messages: Vec<String> = Fakes::current()
        .take_logs()
        .into_iter()
        .map(|record| record.message)
        .collect();
    assert!(
        messages.iter().any(|m| m.contains("disabled")),
        "{messages:?}"
    );
}

#[test]
fn petname_copies_on_enter_and_on_cmd_c() {
    let names = vec!["brave-otter".to_string()];
    let results = petnames::fuzzy_search("otter", &names);
    let actions = results[0].item.actions();
    assert_eq!(
        actions.primary,
        Some(Action::labeled(
            "Copy",
            Command::CopyName("brave-otter".into())
        ))
    );
    assert_eq!(
        actions.copy,
        Some(Action::new(Command::CopyName("brave-otter".into())))
    );
}

#[test]
fn fuzzy_search_rows_describe_the_petname() {
    let names = vec!["brave-otter".to_string(), "calm-heron".to_string()];
    let results = petnames::fuzzy_search("otter", &names);
    assert_eq!(results.len(), 1);
    let item = &results[0].item;
    assert_eq!(item.key(), "brave-otter");
    assert_eq!(item.title_text(), "brave-otter");
    assert_eq!(item.subtitle_text(), Some("Petname (WASM fuzzy search)"));
    assert_eq!(item.icon_ref(), Some(&Icon::Emoji("🐾".into())));
    assert_eq!(item.title_highlight_offsets(), &[6, 7, 8, 9, 10]);
}

#[test]
fn a_query_without_a_match_finds_no_rows() {
    let names = vec!["brave-otter".to_string()];
    assert!(petnames::fuzzy_search("zzzzqq", &names).is_empty());
}
