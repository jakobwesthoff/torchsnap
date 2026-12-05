// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget's test learns about its search answer: the rows and the
//! inline view as the host's check passes them, the repairs it made to
//! the rows, and a refusal as a failed test.

use crate::test_support::without_views;
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::{Cmd, QueryResponse};
use torchsnap_gadget_ui_host::model::{DiagnosticKind, RefusalKind};

use super::*;
use crate::{Gadget, GadgetEvent, QueryRequest, StartContext};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Copy(String),
}

/// Answers "2+2" with an inline view, "blank" with one whose title shows
/// nothing, "far" with one that highlights past the end of its text, which
/// the host refuses, "badrow" with a row that does, which the host
/// repairs, "many" with 20 such rows, and anything else with one row.
struct Answers;

/// A row whose title highlight lies past the end of its title, which the
/// host drops.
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

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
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
            "many" => {
                QueryResponse::results((0..20).map(|n| far_row(format!("row-{n}"))).collect())
            }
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
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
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
fn validate_reports_the_repairs_the_host_makes_to_rows() {
    let gadget = started();
    Fakes::current().allow_repairs(true);
    let (response, _) = query(&gadget, "badrow");

    let checked = validate(&response).expect("a repair is no refusal");

    assert_eq!(checked.rows.expect("the rows").items().len(), 1);
    assert_eq!(
        checked
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.kind)
            .collect::<Vec<_>>(),
        [DiagnosticKind::HighlightsDropped]
    );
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

// ---- repairs ------------------------------------------------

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
fn a_search_the_host_repairs_fails_the_test_and_names_the_repair() {
    let gadget = started();

    let message = failure_of(|| query(&gadget, "badrow"));

    assert!(message.contains("HighlightsDropped"), "{message}");
    assert!(
        message.contains("Fakes::current().allow_repairs(true)"),
        "{message}"
    );
}

#[test]
fn search_with_prefix_fails_on_a_repair_too() {
    let gadget = started();

    let message = failure_of(|| query_with_prefix(&gadget, "=", "badrow"));

    assert!(message.contains("HighlightsDropped"), "{message}");
}

#[test]
fn a_repaired_row_names_the_rows_of_the_answer() {
    let gadget = started();

    let message = failure_of(|| query(&gadget, "badrow"));

    assert!(
        message.contains("the host repairs the rows of the answer to \"badrow\""),
        "{message}"
    );
}

#[test]
fn more_repairs_than_the_validator_keeps_end_with_the_count() {
    let gadget = started();

    let message = failure_of(|| query(&gadget, "many"));

    // 20 rows with one repair each; the validator keeps 16.
    assert!(message.contains("; and 4 more."), "{message}");

    Fakes::current().allow_repairs(true);
    let (response, _) = query(&gadget, "many");
    let checked = validate(&response).expect("a repair is no refusal");
    assert_eq!((checked.diagnostics.len(), checked.omitted), (16, 4));
}

#[test]
fn a_test_that_allows_repairs_passes_and_reads_them() {
    let gadget = started();
    Fakes::current().allow_repairs(true);

    let _ = query(&gadget, "badrow");

    let repairs = repairs();
    assert_eq!(repairs.len(), 1, "{repairs:?}");
    assert_eq!(repairs[0].tree, "the rows of the answer to \"badrow\"");
    assert_eq!(
        repairs[0].diagnostic.kind,
        DiagnosticKind::HighlightsDropped
    );
    assert_eq!(repairs[0].diagnostic.path, "/row");
}

#[test]
fn a_fresh_start_forbids_repairs_again() {
    let _ = started();
    Fakes::current().allow_repairs(true);

    let gadget = started();

    let message = failure_of(|| query(&gadget, "badrow"));
    assert!(message.contains("HighlightsDropped"), "{message}");
}

#[test]
fn a_restart_keeps_the_allowance_and_the_repairs() {
    let mut gadget = started();
    Fakes::current().allow_repairs(true);
    let _ = query(&gadget, "badrow");

    restart(&mut gadget).expect("the gadget restarts");
    let _ = query(&gadget, "badrow");

    assert_eq!(repairs().len(), 2);
}

#[test]
fn allow_repairs_false_forbids_them_again() {
    let gadget = started();
    Fakes::current().allow_repairs(true);
    Fakes::current().allow_repairs(false);

    let message = failure_of(|| query(&gadget, "badrow"));
    assert!(message.contains("HighlightsDropped"), "{message}");
}

#[test]
fn a_search_without_repairs_records_none() {
    let gadget = started();
    let _ = query(&gadget, "2+2");
    assert!(repairs().is_empty());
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
            ui::status_line(&ui::Line::sanitized("one")),
            ui::Primitive::from(ui::primitives::MarkdownProps {
                source: ui::Block::sanitized("**two**"),
            }),
        ],
        ..ui::primitives::DivProps::default()
    });
    assert_eq!(texts(&tree), ["one", "**two**"]);
}
