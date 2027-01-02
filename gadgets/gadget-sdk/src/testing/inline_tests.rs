// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget's test learns about its search answer: the rows and the
//! inline view as the host's check passes them, and a refusal as a failed
//! test.

use crate::test_support::without_views;
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::{Cmd, QueryResponse};
use torchsnap_gadget_ui_host::model::RefusalKind;

use super::*;
use crate::{Gadget, GadgetEvent, QueryRequest, StartContext};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Copy(String),
}

/// Answers "2+2" with an inline view, "blank" with one whose title shows
/// nothing, "far" with one that highlights past the end of its text, which
/// the host refuses, "badrow" with a row that does the same, whose
/// highlight the encoder leaves out, "blankrow" with a row whose title
/// shows nothing, "many" with more rows than the host takes, and anything
/// else with one row.
struct Answers;

/// The rows the answer to "many" holds: over the host's row limit.
const MANY: usize = torchsnap_gadget_ui::limits::MAX_QUERY_ROWS + 88;

/// A row whose title highlight lies past the end of its title.
fn far_row(key: String) -> torchsnap_gadget_ui::Scored<Msg> {
    ui::item(key.clone(), "A row")
        .title_highlights(vec![99])
        .primary("Open", Msg::Copy(key))
        .scored(10)
}

/// A text of `size`, highlighted at `highlights`.
fn text(content: &str, size: ui::tokens::TextSize, highlights: Vec<u32>) -> ui::Primitive<Msg> {
    ui::Primitive::from(ui::primitives::TextProps {
        text: ui::Block::sanitized(content),
        size,
        highlights,
        ..ui::primitives::TextProps::default()
    })
}

/// A value over its caption.
fn value(title: &str, caption: &str, highlights: Vec<u32>) -> ui::Primitive<Msg> {
    ui::Primitive::from(ui::primitives::DivProps {
        children: vec![
            text(title, ui::tokens::TextSize::TwoXl, highlights),
            text(caption, ui::tokens::TextSize::Sm, Vec::new()),
        ],
        ..ui::primitives::DivProps::default()
    })
}

fn answer(title: &str, caption: &str) -> ui::InlineTree<Msg> {
    ui::InlineTree::new(
        "result",
        ui::Line::sanitized(title),
        value(title, caption, Vec::new()),
    )
    .with_actions(
        ui::Actions::new()
            .primary("Copy to Clipboard", Msg::Copy(title.to_owned()))
            .copy(Msg::Copy(title.to_owned())),
    )
    .scored(1_000)
}

impl Gadget for Answers {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Answers, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<Msg>) -> Cmd<Msg> {
        Cmd::none()
    }

    fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        let query = request.query.as_str();
        let response = match query {
            "2+2" => QueryResponse::inline(answer("4", "2+2")),
            "blank" => QueryResponse::inline(answer("   ", "2+2")),
            "far" => QueryResponse::inline(
                ui::InlineTree::new(
                    "result",
                    ui::Line::sanitized("4"),
                    value("4", "2+2", vec![9]),
                )
                .scored(1_000),
            ),
            "badrow" => QueryResponse::results(vec![far_row("row".into())]),
            "blankrow" => QueryResponse::results(vec![ui::item("row", "   ").scored(10)]),
            "many" => QueryResponse::results(
                (0..MANY)
                    .map(|n| ui::item(format!("row-{n}"), "A row").scored(10))
                    .collect(),
            ),
            _ => QueryResponse::results(vec![
                ui::item("row", "A row")
                    .primary("Open", Msg::Copy("row".into()))
                    .scored(10),
            ]),
        };
        (response, Cmd::none())
    }
}

fn started() -> TestGadget<Answers> {
    start_from::<Answers>(std::path::Path::new("/nonexistent/answers")).expect("the gadget starts")
}

/// `Answers` started with the manifest of the SDK's fixture `name`.
fn started_with_manifest(name: &str) -> TestGadget<Answers> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    start_from::<Answers>(&dir).expect("the gadget starts")
}

#[test]
fn validate_gives_the_inline_view_the_host_would_show() {
    let gadget = started();
    let (response, _) = query(&gadget, "2+2");

    let checked = validate(&response).expect("the host takes the answer");

    assert!(checked.rows.is_none(), "no rows tree, no part in the list");
    let inline = checked.inline.expect("an inline view");
    assert_eq!(
        (inline.key.as_str(), inline.title.as_str()),
        ("result", "4")
    );
    assert_eq!(inline.score, 1_000);
    assert_eq!(texts(&inline.content), ["4", "2+2"]);
    assert!(inline.actions.primary.is_some() && inline.actions.copy.is_some());
}

#[test]
fn validate_gives_the_rows_the_host_would_list() {
    let gadget = started();
    let (response, _) = query(&gadget, "anything");

    let checked = validate(&response).expect("the host takes the answer");

    let rows = checked.rows.expect("a rows tree");
    assert_eq!(rows.items().len(), 1);
    assert_eq!(rows.items()[0].title(), "A row");
    assert!(checked.inline.is_none());
}

#[test]
fn the_encoder_leaves_out_a_highlight_past_its_text_so_the_host_takes_the_row() {
    let gadget = started();
    let (response, _) = query(&gadget, "badrow");

    let checked = validate(&response).expect("the host takes the answer");

    let rows = checked.rows.expect("the rows");
    assert_eq!(rows.items().len(), 1);
    assert!(rows.items()[0].title_highlights().is_empty());
}

#[test]
fn validate_refuses_a_row_that_shows_nothing_with_the_rule() {
    // The harness fails a search the host refuses, so the answer is built
    // here and checked by `validate`.
    let response = Answers.query(&QueryRequest::new("blankrow")).0;

    let refusal = validate(&response).expect_err("a blank title is refused");

    assert_eq!(refusal.kind, RefusalKind::BlankTitle);
    assert!(refusal.detail.starts_with("/row: "), "{}", refusal.detail);
}

#[test]
fn validate_names_the_rule_the_host_refuses_a_view_by() {
    let blank: QueryResponse<Msg> = QueryResponse::inline(answer("   ", "2+2"));
    let refusal = validate(&blank).expect_err("a blank title is refused");
    assert_eq!(refusal.kind, RefusalKind::BlankTitle);
}

#[test]
fn an_inline_view_that_highlights_past_its_text_is_refused_not_repaired() {
    let far: QueryResponse<Msg> = QueryResponse::inline(ui::InlineTree::new(
        "result",
        ui::Line::sanitized("4"),
        value("4", "2+2", vec![9]),
    ));
    let refusal = validate(&far).expect_err("the host repairs no inline view");
    assert_eq!(refusal.kind, RefusalKind::BadValue);
    assert!(refusal.detail.contains("highlights"), "{}", refusal.detail);
}

#[test]
fn a_search_the_host_would_refuse_fails_the_test_with_the_rule() {
    let gadget = started();

    let failure = catch_unwind(AssertUnwindSafe(|| query(&gadget, "blank")))
        .expect_err("the search fails the test");

    let message = failure
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(message.contains("BlankTitle"), "{message}");
}

// ---- refusals ------------------------------------------------

/// The message `call` fails the test with.
fn failure_of<R>(call: impl FnOnce() -> R) -> String {
    let failure = catch_unwind(AssertUnwindSafe(call))
        .map(|_| ())
        .expect_err("the search fails the test");
    failure
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_search_with_a_row_the_host_refuses_fails_the_test_and_names_the_row() {
    let gadget = started();

    let message = failure_of(|| query(&gadget, "blankrow"));

    assert!(
        message.contains("the host refuses the answer to \"blankrow\" (BlankTitle): /row: "),
        "{message}"
    );
}

#[test]
fn search_with_prefix_fails_on_a_refused_row_too() {
    let gadget = started();

    let message = failure_of(|| query_with_prefix(&gadget, "=", "blankrow"));

    assert!(message.contains("BlankTitle"), "{message}");
}

#[test]
fn more_rows_than_the_host_takes_pass_the_harness_cut_to_its_limit() {
    let gadget = started();

    let (response, _) = query(&gadget, "many");

    let rows = validate(&response).expect("the host takes the answer").rows;
    assert_eq!(
        rows.expect("the rows").items().len(),
        torchsnap_gadget_ui::limits::MAX_QUERY_ROWS
    );
}

#[test]
fn dump_writes_the_inline_view_as_the_host_receives_it() {
    let expected = r#"{
  "actions": {
    "copy": {
      "command": "{\"Copy\":\"4\"}"
    },
    "primary": {
      "command": "{\"Copy\":\"4\"}",
      "label": "Copy to Clipboard"
    }
  },
  "content": {
    "div": {
      "children": [
        {
          "text": {
            "size": "2xl",
            "text": "4"
          }
        },
        {
          "text": {
            "size": "sm",
            "text": "2+2"
          }
        }
      ]
    }
  },
  "key": "result",
  "score": 1000,
  "title": "4"
}
"#;
    assert_eq!(dump(&answer("4", "2+2")), expected);
}

// ---- the inline-view permission -----------------------------

#[test]
fn an_inline_answer_without_the_permission_fails_with_the_hosts_reason() {
    let gadget = started_with_manifest("grants-none");

    let message = failure_of(|| query(&gadget, "2+2"));

    assert!(
        message.contains("the gadget has no `inline-view` permission"),
        "{message}"
    );
    assert!(message.contains("inline-view = true"), "{message}");
}

#[test]
fn an_inline_answer_with_the_permission_passes() {
    let gadget = started_with_manifest("grants-inline-view");
    let (response, _) = query(&gadget, "2+2");
    assert!(response.inline.is_some());
}

#[test]
fn rows_without_the_permission_pass() {
    let gadget = started_with_manifest("grants-none");
    let (response, _) = query(&gadget, "anything");
    assert_eq!(response.rows().len(), 1);
}

#[test]
fn the_permission_check_comes_before_validation() {
    // The host drops the view before it validates it, so a view it would
    // also refuse fails on the permission.
    let gadget = started_with_manifest("grants-none");

    let message = failure_of(|| query(&gadget, "blank"));

    assert!(message.contains("`inline-view` permission"), "{message}");
}

without_views!(Answers);

#[test]
fn texts_read_texts_and_markdown_in_tree_order() {
    let tree: ui::Primitive<String> = ui::Primitive::from(ui::primitives::DivProps {
        children: vec![
            ui::status_line(ui::Line::sanitized("one")),
            ui::Primitive::from(ui::primitives::MarkdownProps {
                source: ui::Block::sanitized("**two**"),
            }),
        ],
        ..ui::primitives::DivProps::default()
    });
    assert_eq!(texts(&tree), ["one", "**two**"]);
}

#[test]
fn an_inline_view_that_shows_a_blob_that_is_not_stored_is_warned_about() {
    let fakes = crate::testing::fakes();
    let picture = ui::Primitive::from(ui::primitives::ImageProps {
        source: ui::primitives::ImageSource::Blob("pic".to_owned()),
        alt: ui::primitives::Alt::Decorative,
        fit: Default::default(),
    });
    let inline: ui::InlineTree<Msg> =
        ui::InlineTree::new("picture", ui::Line::sanitized("A picture"), picture);

    validate(&QueryResponse::inline(inline)).expect("the host takes the answer");

    let warnings: Vec<String> = fakes
        .take_logs()
        .into_iter()
        .map(|record| record.message)
        .collect();
    assert_eq!(
        warnings,
        ["Showed the placeholder for a picture: its blob \"pic\" is not stored"]
    );
}
