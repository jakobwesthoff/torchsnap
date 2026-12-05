// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget's test learns about its search answer: the rows and the
//! inline view as the host's validator passes them, the repairs it made,
//! and a refusal as a failed test.

use std::panic::{AssertUnwindSafe, catch_unwind};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::ui::{self, DiagnosticKind, RefusalKind};
use torchsnap_gadget_ui::{Cmd, SearchResponse};

use super::*;
use crate::{Gadget, GadgetEvent, StartContext};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Copy(String),
}

/// Answers "2+2" with an inline view, "blank" with one whose title shows
/// nothing, "far" with one that highlights past the end of its text, and
/// anything else with one row.
struct Answers;

fn answer(title: &str, caption: &str) -> ui::ScoredInline<Msg> {
    ui::inline("result", title, ui::content::value(title, caption))
        .primary("Copy to Clipboard", Msg::Copy(title.to_owned()))
        .copy(Msg::Copy(title.to_owned()))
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

    fn search(&self, query: &str, _prefix: Option<&str>) -> (SearchResponse<Msg>, Cmd<Msg>) {
        let response = match query {
            "2+2" => SearchResponse::inline(answer("4", "2+2")),
            "blank" => SearchResponse::inline(answer("   ", "2+2")),
            "far" => SearchResponse::inline(
                ui::inline(
                    "result",
                    "4",
                    ui::vstack()
                        .child(ui::text("4").display().highlights(vec![9]))
                        .child(ui::text("2+2").caption().muted()),
                )
                .scored(1_000),
            ),
            _ => SearchResponse::results(vec![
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

#[test]
fn validate_gives_the_inline_view_the_host_would_show() {
    let gadget = started();
    let (response, _) = search(&gadget, "2+2");

    let checked = validate(&response).expect("the host takes the answer");

    assert!(checked.rows.is_none(), "no rows tree, no part in the list");
    let inline = checked.inline.expect("an inline view");
    assert_eq!((inline.key(), inline.title()), ("result", "4"));
    assert_eq!(inline.score(), 1_000);
    assert_eq!(content_text(inline.content()), ["4", "2+2"]);
    assert!(inline.actions().primary.is_some() && inline.actions().copy.is_some());
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn validate_gives_the_rows_the_host_would_list() {
    let gadget = started();
    let (response, _) = search(&gadget, "anything");

    let checked = validate(&response).expect("the host takes the answer");

    let rows = checked.rows.expect("a rows tree");
    assert_eq!(rows.items().len(), 1);
    assert_eq!(rows.items()[0].title(), "A row");
    assert!(checked.inline.is_none());
}

#[test]
fn validate_reports_the_repairs_the_host_makes() {
    let gadget = started();
    let (response, _) = search(&gadget, "far");

    let checked = validate(&response).expect("a repair is no refusal");

    let inline = checked.inline.expect("an inline view");
    assert_eq!(content_text(inline.content()), ["4", "2+2"]);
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
    let blank: SearchResponse<Msg> = SearchResponse::inline(answer("   ", "2+2"));
    let refusal = validate(&blank).expect_err("a blank title is refused");
    assert_eq!(refusal.kind, RefusalKind::BlankTitle);
}

#[test]
fn a_search_the_host_would_refuse_fails_the_test_with_the_rule() {
    let gadget = started();

    let failure = catch_unwind(AssertUnwindSafe(|| search(&gadget, "blank")))
        .expect_err("the search fails the test");

    let message = failure
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(message.contains("BlankTitle"), "{message}");
}

#[test]
fn dump_writes_the_inline_view_as_the_host_receives_it() {
    let expected = "\
ts.inline #result title=\"4\" score=1000 action.primary.label=\"Copy to Clipboard\" \
action.primary.command=\"{\\\"Copy\\\":\\\"4\\\"}\" action.copy.command=\"{\\\"Copy\\\":\\\"4\\\"}\"
  ts.stack axis=\"vertical\" gap=\"medium\" align=\"start\"
    ts.text text=\"4\" style=\"display\" tone=\"normal\"
    ts.text text=\"2+2\" style=\"caption\" tone=\"muted\"
";
    assert_eq!(dump(&answer("4", "2+2")), expected);
}

without_views!(Answers);
