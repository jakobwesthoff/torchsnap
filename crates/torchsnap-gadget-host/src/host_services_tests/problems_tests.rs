// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The problems a gadget reports.

use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::MockGadget;
use crate::test_support::mock_gadget::keep_answer;
use crate::test_support::mock_gadget::scored_entry;
use std::collections::BTreeMap;
use std::sync::Arc;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::{ActionOutcome, Effect};
use torchsnap_gadget_services::host_api::gadget_status::GadgetStatus;
use torchsnap_ui_kit::Actions;
use torchsnap_ui_kit::Slot;

// =========================================================
// Problems a gadget reports
// =========================================================

#[test]
fn a_reported_problem_is_kept_for_settings_and_announced_and_goes_no_further() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);
    let mut status = fixture.host.status();

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("token expired".into())],
    );

    assert!(woke(&mut status), "settings follow the status");
    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("stamper")
            .map(String::as_str),
        Some("token expired")
    );
    assert!(
        !launcher_was_asked(&fixture),
        "the launcher is not asked to do anything"
    );
}

#[test]
fn a_reported_problem_is_cleaned_and_cut_at_500_characters() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem(format!(
            "x\u{202e}y{}",
            "z".repeat(600)
        ))],
    );

    let kept = fixture
        .host
        .status
        .problems()
        .remove("stamper")
        .expect("kept");
    assert_eq!(kept.chars().count(), 500);
    assert!(kept.starts_with("xyz"), "{kept}");
}

#[test]
fn a_reported_problem_without_words_still_shows_a_text() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("  \n".into())],
    );

    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("stamper")
            .map(String::as_str),
        Some("The gadget did not say what is wrong")
    );
}

/// Whether the host woke the subscribers of its status since the last
/// call.
fn woke(status: &mut tokio::sync::watch::Receiver<BTreeMap<GadgetId, GadgetStatus>>) -> bool {
    let changed = status.has_changed().expect("the host lives");
    status.mark_unchanged();
    changed
}

fn launcher_was_asked(fixture: &Fixture) -> bool {
    fixture
        .services
        .calls()
        .iter()
        .any(|call| call.starts_with("apply_gadget_effects"))
}

#[test]
fn a_cleared_problem_is_removed_and_announced_and_goes_no_further() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);
    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("token expired".into())],
    );
    let mut status = fixture.host.status();

    sink.apply(&gid("stamper"), None, vec![Effect::ClearProblem]);

    assert_eq!(fixture.host.status.problems().get("stamper"), None);
    assert!(woke(&mut status));
    assert!(
        !launcher_was_asked(&fixture),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn clearing_without_a_problem_announces_nothing() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);
    let mut status = fixture.host.status();

    sink.apply(&gid("stamper"), None, vec![Effect::ClearProblem]);

    assert!(!woke(&mut status));
    assert!(
        !launcher_was_asked(&fixture),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn a_report_and_a_clear_in_one_answer_apply_in_their_order() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("lost".into()), Effect::ClearProblem],
    );
    assert_eq!(fixture.host.status.problems().get("stamper"), None);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ClearProblem, Effect::ReportProblem("lost".into())],
    );
    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("stamper")
            .map(String::as_str),
        Some("lost")
    );
}

#[test]
fn the_other_effects_of_a_background_call_still_reach_the_host_services() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("lost".into()), Effect::OpenSettings],
    );

    assert!(
        fixture
            .services
            .calls()
            .contains(&"apply_gadget_effects stamper None [\"open-settings\"]".to_string()),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn a_crash_drops_the_problem_note_of_the_gadget() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    fixture
        .store
        .set("enabled.crasher", serde_json::json!(true));
    fixture
        .host
        .status
        .set_problem(&gid("crasher"), Some("lost".into()));

    assert!(
        !probe.crash("wasm trap: unreachable"),
        "it is started again"
    );

    assert!(fixture.host.status.problems().is_empty());
}

/// A host over a gadget whose action answers `outcome`, after the
/// action ran.
fn executed_fixture(outcome: ActionOutcome) -> Fixture {
    executed_fixture_after(outcome, |_| {})
}

/// [`executed_fixture`] with `prepare` run on the host before the
/// action.
fn executed_fixture_after(outcome: ActionOutcome, prepare: impl FnOnce(&Fixture)) -> Fixture {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(
        MockGadget::new("gadget-a").with_execute_response(outcome),
    ));
    let generation = fixture.host.entry_store.begin_search();
    let mut entry = scored_entry("e1", 1);
    entry.actions = Actions::new().primary("Do", "do-it".to_string());
    keep_answer(&fixture.host.entry_store, generation, "gadget-a", entry);
    prepare(&fixture);
    fixture
        .host
        .execute(&address("gadget-a", "e1"), Slot::Primary, None)
        .expect("executes");
    fixture
}

#[test]
fn an_action_that_reports_a_problem_leaves_a_note() {
    let fixture = executed_fixture(outcome_of(vec![Effect::ReportProblem("lost".into())]));

    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("gadget-a")
            .map(String::as_str),
        Some("lost")
    );
}

#[test]
fn a_shortcut_that_reports_a_problem_leaves_a_note() {
    let (_calls, _records, fixture) =
        press_shortcut_answering_in(outcome_of(vec![Effect::ReportProblem("lost".into())]));

    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("things")
            .map(String::as_str),
        Some("lost")
    );
}

#[test]
fn an_action_that_clears_its_problem_removes_the_note() {
    let fixture = executed_fixture_after(outcome_of(vec![Effect::ClearProblem]), |fixture| {
        fixture
            .host
            .status
            .set_problem(&gid("gadget-a"), Some("lost".into()));
    });

    assert_eq!(fixture.host.status.problems().get("gadget-a"), None);
}

#[test]
fn a_shortcut_that_clears_its_problem_removes_the_note() {
    let (_calls, _records, fixture) =
        press_shortcut_answering_after(outcome_of(vec![Effect::ClearProblem]), |fixture| {
            fixture
                .host
                .status
                .set_problem(&gid("things"), Some("lost".into()));
        });

    assert_eq!(fixture.host.status.problems().get("things"), None);
}
