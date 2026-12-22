// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::testing::{self, Fakes};

/// A tree as the host takes it: every command the JSON the SDK sends.
type Tree = ui::Primitive<String>;

fn started() -> testing::TestGadget<HelloWorld> {
    testing::start::<HelloWorld>().expect("app-torchsnap-hello-world starts")
}

fn encoded(message: &EchoMsg) -> String {
    serde_json::to_string(message).expect("a message encodes")
}

fn text(content: &str, size: TextSize) -> Tree {
    ui::Primitive::from(TextProps {
        text: ui::Block::sanitized(content),
        size,
        ..TextProps::default()
    })
}

/// Whether `tree` holds `wanted` anywhere, itself included.
fn holds(tree: &Tree, wanted: &Tree) -> bool {
    let mut found = false;
    tree.walk(&mut |node| found |= node == wanted);
    found
}

/// The status line of the fetch, as the kit draws it.
fn status(line: &str) -> Tree {
    ui::status_line(ui::Line::sanitized(line))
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
fn the_echo_is_a_card_in_the_stop_that_takes_the_search_fields_return() {
    let gadget = started();
    let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("hi")).expect("opens");

    let card = ui::Primitive::from(ActionableProps {
        key: "echo".into(),
        label: "hi".into(),
        actions: Actions::new()
            .primary("Copy", encoded(&EchoMsg::Copy("hi".into())))
            .secondary("Fetch", encoded(&EchoMsg::Fetch)),
        disabled: false,
        query_preview: None,
        child: ui::card(text("hi", TextSize::Base)),
    });
    // A lone actionable never takes the field's Return; the tabgroup
    // around it does.
    let stop = ui::Primitive::from(TabgroupProps {
        key: "echo-stop".into(),
        active: true,
        initial: None,
        child: card,
    });
    assert!(holds(echo.tree(), &stop), "{:?}", echo.tree());
}

#[test]
fn the_echo_view_greets_above_the_echo() {
    let gadget = started();
    let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("x")).expect("opens");
    let ui::Primitive::Div(root) = echo.tree() else {
        panic!("the view's root is a column");
    };
    let greeting = ui::column(ui::Column {
        padding: ui::Edges {
            top: 12.0,
            right: 16.0,
            bottom: 12.0,
            left: 16.0,
        },
        ..ui::Column::new(vec![text("Hello from WASM gadget!", TextSize::Lg)])
    });
    assert_eq!(root.children[0], greeting);
}

#[test]
fn an_empty_query_shows_the_hint_in_the_card_and_is_no_stop() {
    let gadget = started();
    let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("")).expect("opens");
    assert!(holds(
        echo.tree(),
        &ui::card(text("Type something after !", TextSize::Base))
    ));
    assert!(echo.stop_keys().is_empty(), "nothing to copy or fetch");
}

#[test]
fn the_fetch_slot_loads_example_com_and_shows_what_came_back() {
    let gadget = started();
    let mut echo = testing::open::<EchoView>(&gadget, OpenRequest::new("hi")).expect("opens");

    let started_cmd = echo.run_slot("echo", Slot::Secondary);

    assert_eq!(started_cmd.effects(), []);
    assert!(holds(echo.tree(), &status("Loading")));
    let pending = echo.pending();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!(pending[0].target, "https://example.com/");

    let answered = echo.answer_http(0, testing::http_ok(vec![b'x'; 1_256]));

    assert_eq!(answered.effects(), []);
    assert!(holds(echo.tree(), &status("200, 1256 bytes")));
    assert!(echo.pending().is_empty());
}

#[test]
fn a_failed_fetch_shows_why() {
    let gadget = started();
    let mut echo = testing::open::<EchoView>(&gadget, OpenRequest::new("hi")).expect("opens");
    let _ = echo.run_slot("echo", Slot::Secondary);

    let _ = echo.answer_http(0, Err(torchsnap_gadget_sdk::http::HttpError::TimedOut));

    let texts = echo.texts();
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Could not fetch: ")),
        "{texts:?}"
    );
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
fn no_status_line_shows_before_a_fetch() {
    let gadget = started();
    let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("hi")).expect("opens");
    let ui::Primitive::Div(root) = echo.tree() else {
        panic!("the view's root is a column");
    };
    assert_eq!(root.children.len(), 2, "the greeting over the echo");
}

#[test]
fn the_status_line_stands_in_the_views_side_padding() {
    let gadget = started();
    let mut echo = testing::open::<EchoView>(&gadget, OpenRequest::new("hi")).expect("opens");
    let _ = echo.run_slot("echo", Slot::Secondary);
    let ui::Primitive::Div(root) = echo.tree() else {
        panic!("the view's root is a column");
    };
    let ui::Primitive::Div(padded) = root.children.last().expect("the status comes last") else {
        panic!("the status stands in a padded column");
    };
    assert_eq!(padded.layout.padding.left, ui::Space::Points(16.0));
    assert_eq!(padded.layout.padding.right, ui::Space::Points(16.0));
    assert!(holds(echo.tree(), &status("Loading")));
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
fn fuzzy_search_answers_with_the_best_20_best_first() {
    let names = petnames::generate_petnames(5_000);
    let results = petnames::fuzzy_search("bear", &names);
    assert_eq!(results.len(), 20);
    assert!(
        results
            .windows(2)
            .all(|pair| pair[0].score >= pair[1].score),
        "best first"
    );
    // No name left out scores above the last one kept.
    let matcher = ui::Matcher::new("bear");
    let kept: Vec<&str> = results.iter().map(|row| row.item.key()).collect();
    let last = results[19].score;
    assert!(
        names
            .iter()
            .filter(|name| !kept.contains(&name.as_str()))
            .all(|name| matcher.score(&[name]).is_none_or(|score| score <= last))
    );
}

#[test]
fn fuzzy_search_lights_each_row_it_returns() {
    let names = vec!["brave-otter".to_string(), "otter-brave".to_string()];
    let results = petnames::fuzzy_search("otter", &names);
    let lit: Vec<(&str, &[u32])> = results
        .iter()
        .map(|row| (row.item.key(), row.item.title_highlight_offsets()))
        .collect();
    assert_eq!(
        lit,
        [
            ("otter-brave", &[0, 1, 2, 3, 4][..]),
            ("brave-otter", &[6, 7, 8, 9, 10][..]),
        ]
    );
}

#[test]
fn a_blank_query_answers_with_the_first_20_names_unlit() {
    let names = petnames::generate_petnames(50);
    let results = petnames::fuzzy_search("  ", &names);
    let keys: Vec<&str> = results.iter().map(|row| row.item.key()).collect();
    let first: Vec<&str> = names[..20].iter().map(String::as_str).collect();
    assert_eq!(keys, first);
    assert!(
        results
            .iter()
            .all(|row| row.score == 0 && row.item.title_highlight_offsets().is_empty())
    );
}

#[test]
fn a_query_without_a_match_finds_no_rows() {
    let names = vec!["brave-otter".to_string()];
    assert!(petnames::fuzzy_search("zzzzqq", &names).is_empty());
}
