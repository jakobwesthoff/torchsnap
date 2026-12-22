// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// ----- the gadget against the fakes ----------------------

use torchsnap_gadget_sdk::platform::{Arch, Os};
use torchsnap_gadget_sdk::testing::{self, Fakes};

const PLIST: &str = "/Applications/Amphetamine.app/Contents/Info.plist";

fn start_on(os: Os, amphetamine_installed: bool) -> testing::TestGadget<AwakeGadget> {
    testing::start_with::<AwakeGadget>(|fakes| {
        fakes.set_platform(os, Arch::Aarch64);
        if amphetamine_installed {
            fakes.put_file(PLIST, b"<plist/>");
        }
    })
    .expect("awake starts on any host")
}

fn has_backend(gadget: &mut testing::TestGadget<AwakeGadget>) -> bool {
    testing::with_gadget(gadget, |awake| awake.backend.is_some())
}

fn error_records() -> usize {
    Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Error))
        .count()
}

#[test]
fn only_macos_with_amphetamine_installed_selects_a_backend() {
    assert!(has_backend(&mut start_on(Os::Macos, true)));
    assert!(!has_backend(&mut start_on(Os::Macos, false)));
    assert!(!has_backend(&mut start_on(Os::Linux, false)));
    assert!(
        !has_backend(&mut start_on(Os::Linux, true)),
        "the plist alone does not make another platform supported"
    );
}

#[test]
fn without_a_backend_the_gadget_stays_silent_for_its_keywords() {
    let gadget = start_on(Os::Macos, false);
    assert!(testing::query(&gadget, "awake").0.is_nothing());
}

#[test]
fn a_query_that_is_no_keyword_takes_no_part() {
    let gadget = start_on(Os::Macos, true);
    assert!(testing::query(&gadget, "weather").0.is_nothing());
}

// ----- the status probe as a task ------------------------

use torchsnap_gadget_sdk::StartError;
use torchsnap_gadget_sdk::command::{CommandError, CommandResult};
use torchsnap_gadget_sdk::testing::RequestKind;

fn osascript_output(stdout: &str) -> Result<CommandResult, CommandError> {
    Ok(CommandResult::new(Some(0), stdout, ""))
}

fn failed_osascript(stderr: &str) -> Result<CommandResult, CommandError> {
    Ok(CommandResult::new(Some(1), "", stderr))
}

/// The script of the `index`-th request the gadget started.
fn script_of(index: usize) -> String {
    match &Fakes::current().started_requests()[index].1 {
        testing::StartedRequest::Command { binary, options } => {
            assert_eq!(binary, "osascript");
            assert_eq!(options.args[0], "-e");
            options.args[1].clone()
        }
        other => panic!("expected a command, got {other:?}"),
    }
}

fn warnings() -> Vec<String> {
    Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Warn))
        .map(|record| record.message)
        .collect()
}

fn row_keys(gadget: &testing::TestGadget<AwakeGadget>, query: &str) -> Vec<String> {
    testing::query(gadget, query)
        .0
        .rows()
        .iter()
        .map(|row| row.item.key().to_owned())
        .collect()
}

/// A gadget whose first probe is answered with `stdout`.
fn probed(stdout: &str) -> testing::TestGadget<AwakeGadget> {
    let mut gadget = start_on(Os::Macos, true);
    let _ = row_keys(&gadget, "awake");
    let cmd = testing::answer_command(&mut gadget, 0, osascript_output(stdout));
    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    gadget
}

/// Make the cached status `by` older than it is.
fn age_status(gadget: &mut testing::TestGadget<AwakeGadget>, by: Duration) {
    testing::with_gadget(gadget, |awake| {
        let mut probe = awake.probe.borrow_mut();
        let (fetched_at, _) = probe.status.as_mut().expect("a status was probed");
        *fetched_at = fetched_at
            .checked_sub(by)
            .expect("the clock has run for longer than the age");
    });
}

#[test]
fn a_first_search_shows_nothing_and_starts_the_status_probe() {
    let gadget = start_on(Os::Macos, true);

    assert!(row_keys(&gadget, "awake").is_empty());

    let waiting = testing::pending();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].kind, RequestKind::Command);
    assert_eq!(waiting[0].target, "osascript");
    assert_eq!(script_of(0), backend::STATUS_SCRIPT);
}

#[test]
fn a_search_while_the_probe_runs_starts_no_second_one() {
    let gadget = start_on(Os::Macos, true);
    let _ = row_keys(&gadget, "awake");
    let _ = row_keys(&gadget, "awake 30m");

    assert_eq!(testing::pending().len(), 1);
    assert!(Fakes::current().cancelled_requests().is_empty());
}

#[test]
fn the_answer_of_the_probe_shows_the_row_and_asks_for_a_new_search() {
    let gadget = probed("false|-3|false");

    assert_eq!(row_keys(&gadget, "awake"), [ID_START]);
    assert!(testing::pending().is_empty(), "the status is fresh");
}

#[test]
fn a_query_that_is_no_keyword_starts_no_probe() {
    let gadget = start_on(Os::Macos, true);
    let _ = row_keys(&gadget, "weather");
    assert!(testing::pending().is_empty());
}

#[test]
fn a_status_the_probe_cannot_read_shows_the_error_entry() {
    let mut gadget = start_on(Os::Macos, true);
    let _ = row_keys(&gadget, "awake");

    let cmd = testing::answer_command(
        &mut gadget,
        0,
        Err(CommandError::SpawnFailed("no osascript".into())),
    );

    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    let (response, _) = testing::query(&gadget, "awake");
    assert_eq!(response.rows().len(), 1);
    assert_eq!(response.rows()[0].item.key(), ID_ERROR);
    assert!(response.rows()[0].item.actions().primary.is_none());
}

#[test]
fn a_stale_status_stays_on_screen_while_a_new_probe_runs() {
    let mut gadget = probed("false|-3|false");
    age_status(&mut gadget, AWAKE_CACHE_TTL);

    assert_eq!(row_keys(&gadget, "awake"), [ID_START]);

    assert_eq!(testing::pending().len(), 1);
    assert_eq!(script_of(1), backend::STATUS_SCRIPT);
}

#[test]
fn a_status_younger_than_the_ttl_starts_no_probe() {
    let mut gadget = probed("false|-3|false");
    age_status(&mut gadget, AWAKE_CACHE_TTL - Duration::from_secs(1));

    let _ = row_keys(&gadget, "awake");

    assert!(testing::pending().is_empty());
}

#[test]
fn a_refreshed_status_that_differs_asks_for_a_new_search_and_one_that_does_not_does_not() {
    let mut gadget = probed("false|-3|false");
    age_status(&mut gadget, AWAKE_CACHE_TTL);
    let _ = row_keys(&gadget, "awake");
    let same = testing::answer_command(&mut gadget, 0, osascript_output("false|-3|false"));
    assert!(same.effects().is_empty());

    age_status(&mut gadget, AWAKE_CACHE_TTL);
    let _ = row_keys(&gadget, "awake");
    let changed = testing::answer_command(&mut gadget, 0, osascript_output("true|0|false"));

    assert_eq!(changed.effects(), [Effect::RerunQuery]);
    assert_eq!(row_keys(&gadget, "awake"), [ID_STOP]);
}

#[test]
fn a_probe_that_ends_in_a_failed_command_shows_the_error_entry() {
    let mut gadget = start_on(Os::Macos, true);
    let _ = row_keys(&gadget, "awake");

    let _ = testing::answer_command(
        &mut gadget,
        0,
        Err(CommandError::SpawnFailed("no such program".into())),
    );

    assert_eq!(row_keys(&gadget, "awake"), [ID_ERROR]);
}

// ----- actions as tasks -----------------------------------

#[test]
fn starting_a_session_dismisses_at_once_and_runs_the_script_in_a_task() {
    let mut gadget = probed("false|-3|false");

    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Op::Start {
            minutes: Some(30),
            display_sleep_allowed: false,
        }),
    );

    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::pending().len(), 1);
    assert_eq!(script_of(1), backend::start_script(Some(30), false));
    let finished = testing::answer_command(&mut gadget, 0, osascript_output(""));
    assert!(finished.effects().is_empty());
    assert!(warnings().is_empty());
}

#[test]
fn ending_a_session_runs_the_stop_script() {
    let mut gadget = probed("true|0|false");

    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));

    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(script_of(1), backend::STOP_SCRIPT);
}

#[test]
fn a_failing_start_is_a_warn_record_naming_the_task_and_the_reason() {
    let mut gadget = probed("false|-3|false");
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Op::Start {
            minutes: None,
            display_sleep_allowed: false,
        }),
    );

    let _ = testing::answer_command(&mut gadget, 0, failed_osascript("not authorised"));

    let warned = warnings();
    assert!(
        warned
            .iter()
            .any(|m| m.contains("start") && m.contains("not authorised")),
        "{warned:?}"
    );
}

#[test]
fn a_failing_stop_is_a_warn_record_naming_the_task() {
    let mut gadget = probed("true|0|false");
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));

    let _ = testing::answer_command(
        &mut gadget,
        0,
        Err(CommandError::SpawnFailed("no osascript".into())),
    );

    let warned = warnings();
    assert!(
        warned
            .iter()
            .any(|m| m.contains("stop") && m.contains("could not launch osascript")),
        "{warned:?}"
    );
}

#[test]
fn an_action_the_host_cannot_start_warns_with_the_reason_it_gives() {
    let mut gadget = probed("true|0|false");
    Fakes::current().refuse_next_start(RequestKind::Command, StartError::Busy("full".into()));

    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));

    let warned = warnings();
    assert!(
        warned.iter().any(|m| m.contains("stop")
            && m.contains("could not start osascript: the host is busy: full")),
        "{warned:?}"
    );
    assert!(testing::pending().is_empty(), "nothing was started");
}

#[test]
fn an_action_forgets_the_status_so_the_next_search_probes_again() {
    let mut gadget = probed("false|-3|false");
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));
    let _ = testing::answer_command(&mut gadget, 0, osascript_output(""));

    assert!(row_keys(&gadget, "awake").is_empty());

    assert_eq!(testing::pending().len(), 1);
    assert_eq!(script_of(2), backend::STATUS_SCRIPT);
}

#[test]
fn an_action_cancels_a_probe_that_still_runs() {
    let mut gadget = start_on(Os::Macos, true);
    let _ = row_keys(&gadget, "awake");
    let probe = testing::pending()[0].id;

    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));

    assert_eq!(Fakes::current().cancelled_requests(), [probe]);
    assert!(row_keys(&gadget, "awake").is_empty());
    assert_eq!(
        testing::pending().len(),
        2,
        "the stop script and a new probe wait"
    );
}

#[test]
fn without_a_backend_an_action_fails_with_that_message_and_no_record_of_its_own() {
    let mut gadget = start_on(Os::Linux, false);
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));
    assert_eq!(
        cmd.effects(),
        [Effect::ShowMessage(
            "keep-awake backend not available".into()
        )]
    );
    assert_eq!(error_records(), 0);
    assert!(testing::pending().is_empty());
}

#[test]
fn a_probe_message_survives_the_json_the_host_carries_it_in() {
    for status in [
        Ok(SessionStatus::Inactive),
        Ok(SessionStatus::AppNotRunning),
        Ok(SessionStatus::Active {
            kind: SessionKind::Timed { remaining_secs: 90 },
            display_sleep_allowed: true,
        }),
        Ok(SessionStatus::Active {
            kind: SessionKind::External,
            display_sleep_allowed: false,
        }),
        Err("boom".to_owned()),
    ] {
        let op = Op::Probed(status);
        let text = serde_json::to_string(&op).expect("encodes");
        let back: Op = serde_json::from_str(&text).expect("decodes");
        assert_eq!(back, op);
    }
}

// ----- construction helpers ------------------------------

fn timed(remaining_secs: u32, display: bool) -> Result<SessionStatus, String> {
    Ok(SessionStatus::Active {
        kind: SessionKind::Timed { remaining_secs },
        display_sleep_allowed: display,
    })
}

fn infinite(display: bool) -> Result<SessionStatus, String> {
    Ok(SessionStatus::Active {
        kind: SessionKind::Infinite,
        display_sleep_allowed: display,
    })
}

fn external(display: bool) -> Result<SessionStatus, String> {
    Ok(SessionStatus::Active {
        kind: SessionKind::External,
        display_sleep_allowed: display,
    })
}

fn inactive() -> Result<SessionStatus, String> {
    Ok(SessionStatus::Inactive)
}

fn app_not_running() -> Result<SessionStatus, String> {
    Ok(SessionStatus::AppNotRunning)
}

fn start_query(minutes: Option<u32>, display: bool) -> Query {
    Query::Start(StartRequest {
        minutes,
        display_sleep_allowed: display,
    })
}

fn start_action(minutes: Option<u32>, display: bool) -> Option<(String, Op)> {
    Some((
        "Start".to_string(),
        Op::Start {
            minutes,
            display_sleep_allowed: display,
        },
    ))
}

// ----- Status × status -----------------------------------

#[test]
fn status_inactive_offers_infinite_start() {
    let spec = build_spec(&inactive(), &Query::Status);
    assert_eq!(spec.id, ID_START);
    assert_eq!(spec.title, "Keep Mac awake");
    assert_eq!(
        spec.subtitle,
        "No active session · starts an infinite session"
    );
    assert_eq!(spec.action, start_action(None, false));
}

#[test]
fn status_app_not_running_offers_infinite_start() {
    let spec = build_spec(&app_not_running(), &Query::Status);
    assert_eq!(spec.id, ID_START);
    assert_eq!(spec.title, "Keep Mac awake");
    assert_eq!(
        spec.subtitle,
        "No active session · starts an infinite session"
    );
    assert_eq!(spec.action, start_action(None, false));
}

#[test]
fn status_active_timed_offers_stop() {
    let spec = build_spec(&timed(5281, false), &Query::Status);
    assert_eq!(spec.id, ID_STOP);
    assert_eq!(spec.title, "End keep-awake session");
    assert_eq!(spec.subtitle, "Active · 1h 28m remaining");
    assert_eq!(spec.action, Some(("End session".to_string(), Op::Stop)));
}

#[test]
fn status_active_infinite_offers_stop() {
    let spec = build_spec(&infinite(false), &Query::Status);
    assert_eq!(spec.id, ID_STOP);
    assert_eq!(spec.title, "End keep-awake session");
    assert_eq!(spec.subtitle, "Active · infinite session");
    assert_eq!(spec.action, Some(("End session".to_string(), Op::Stop)));
}

#[test]
fn status_active_external_offers_stop() {
    let spec = build_spec(&external(false), &Query::Status);
    assert_eq!(spec.id, ID_STOP);
    assert_eq!(spec.title, "End keep-awake session");
    assert_eq!(
        spec.subtitle,
        "Active · managed by Amphetamine — may restart via Trigger"
    );
    assert_eq!(spec.action, Some(("End session".to_string(), Op::Stop)));
}

#[test]
fn status_active_timed_display_allowed_appends_display_note() {
    let spec = build_spec(&timed(5281, true), &Query::Status);
    assert_eq!(
        spec.subtitle,
        "Active · 1h 28m remaining · display may sleep"
    );
}

// ----- Start × Inactive ----------------------------------

#[test]
fn start_timed_inactive() {
    let spec = build_spec(&inactive(), &start_query(Some(30), false));
    assert_eq!(spec.id, ID_START);
    assert_eq!(spec.title, "Keep Mac awake for 30 minutes");
    assert_eq!(spec.subtitle, "Starts a new session");
    assert_eq!(spec.action, start_action(Some(30), false));
}

#[test]
fn start_timed_display_inactive() {
    let spec = build_spec(&inactive(), &start_query(Some(120), true));
    assert_eq!(spec.title, "Keep Mac awake for 2 hours");
    assert_eq!(spec.subtitle, "Starts a new session · display may sleep");
    assert_eq!(spec.action, start_action(Some(120), true));
}

#[test]
fn start_infinite_inactive() {
    let spec = build_spec(&inactive(), &start_query(None, false));
    assert_eq!(spec.id, ID_START);
    assert_eq!(spec.title, "Keep Mac awake");
    assert_eq!(spec.subtitle, "Starts an infinite session");
    assert_eq!(spec.action, start_action(None, false));
}

#[test]
fn start_infinite_display_inactive() {
    let spec = build_spec(&inactive(), &start_query(None, true));
    assert_eq!(spec.title, "Keep Mac awake");
    assert_eq!(
        spec.subtitle,
        "Starts an infinite session · display may sleep"
    );
    assert_eq!(spec.action, start_action(None, true));
}

// ----- Start × Active (restart) --------------------------

#[test]
fn start_timed_over_active_timed_is_restart() {
    let spec = build_spec(&timed(5281, false), &start_query(Some(30), false));
    assert_eq!(spec.id, ID_START);
    assert_eq!(spec.title, "Restart: Keep Mac awake for 30 minutes");
    assert_eq!(spec.subtitle, "Replaces: 1h 28m remaining");
    assert_eq!(spec.action, start_action(Some(30), false));
}

#[test]
fn start_infinite_over_active_infinite_is_restart() {
    let spec = build_spec(&infinite(false), &start_query(None, false));
    assert_eq!(spec.title, "Restart: Keep Mac awake");
    assert_eq!(spec.subtitle, "Replaces: infinite session");
    assert_eq!(spec.action, start_action(None, false));
}

#[test]
fn start_over_active_external_is_restart() {
    let spec = build_spec(&external(false), &start_query(Some(90), false));
    assert_eq!(spec.title, "Restart: Keep Mac awake for 1 hour 30 minutes");
    assert_eq!(
        spec.subtitle,
        "Replaces: managed by Amphetamine — may restart via Trigger"
    );
    assert_eq!(spec.action, start_action(Some(90), false));
}

#[test]
fn restart_display_note_reflects_active_session_not_request() {
    // Request has display=false, but the running session has
    // display=true: the note comes from the session replaced.
    let spec = build_spec(&timed(5281, true), &start_query(Some(30), false));
    assert_eq!(
        spec.subtitle,
        "Replaces: 1h 28m remaining · display may sleep"
    );
    assert_eq!(spec.action, start_action(Some(30), false));
}

// ----- Hint × status -------------------------------------

#[test]
fn hint_inactive_keeps_start_shape_with_hint_subtitle() {
    let spec = build_spec(&inactive(), &Query::Hint);
    assert_eq!(spec.id, ID_START);
    assert_eq!(spec.title, "Keep Mac awake");
    assert_eq!(spec.subtitle, HINT_SUBTITLE);
    assert_eq!(spec.action, start_action(None, false));
}

#[test]
fn hint_active_keeps_stop_shape_with_hint_subtitle() {
    let spec = build_spec(&infinite(false), &Query::Hint);
    assert_eq!(spec.id, ID_STOP);
    assert_eq!(spec.title, "End keep-awake session");
    assert_eq!(spec.subtitle, HINT_SUBTITLE);
    assert_eq!(spec.action, Some(("End session".to_string(), Op::Stop)));
}

// ----- Err × parsed --------------------------------------

#[test]
fn error_status_has_no_action() {
    let status: Result<SessionStatus, String> = Err("boom".to_string());
    let spec = build_spec(&status, &Query::Status);
    assert_eq!(spec.id, ID_ERROR);
    assert_eq!(spec.title, "Amphetamine error");
    assert_eq!(spec.subtitle, "boom");
    assert_eq!(spec.action, None);
}

#[test]
fn error_start_has_no_action() {
    let status: Result<SessionStatus, String> = Err("boom".to_string());
    let spec = build_spec(&status, &start_query(Some(30), false));
    assert_eq!(spec.id, ID_ERROR);
    assert_eq!(spec.action, None);
}

#[test]
fn error_hint_has_no_action() {
    let status: Result<SessionStatus, String> = Err("boom".to_string());
    let spec = build_spec(&status, &Query::Hint);
    assert_eq!(spec.id, ID_ERROR);
    assert_eq!(spec.action, None);
}

// ----- duration words ------------------------------------

#[test]
fn duration_words_formats() {
    assert_eq!(duration_words(30), "30 minutes");
    assert_eq!(duration_words(60), "1 hour");
    assert_eq!(duration_words(90), "1 hour 30 minutes");
    assert_eq!(duration_words(120), "2 hours");
    assert_eq!(duration_words(1), "1 minute");
    assert_eq!(duration_words(61), "1 hour 1 minute");
}

// ----- remaining words -----------------------------------

#[test]
fn remaining_words_formats() {
    assert_eq!(remaining_words(5281), "1h 28m");
    assert_eq!(remaining_words(119), "1m");
    assert_eq!(remaining_words(3600), "1h");
    assert_eq!(remaining_words(45), "<1m");
    assert_eq!(remaining_words(60), "1m");
}

// ----- Op serde round-trip -------------------------------

#[test]
fn op_round_trips_through_json() {
    for op in [
        Op::Start {
            minutes: Some(30),
            display_sleep_allowed: false,
        },
        Op::Start {
            minutes: None,
            display_sleep_allowed: true,
        },
        Op::Stop,
    ] {
        let encoded = serde_json::to_string(&op).expect("encode");
        let decoded: Op = serde_json::from_str(&encoded).expect("decode");
        assert_eq!(decoded, op);
    }
}

// ----- host-type mapping ---------------------------------

/// A distinctive non-default icon, standing in for whatever a
/// backend's `entry_icon()` returns, so tests can tell "the
/// icon `spec_to_entry` was given" apart from "the default
/// bolt icon" by construction rather than by value overlap.
fn app_icon() -> Icon {
    Icon::AppIcon("com.if.Amphetamine".to_string())
}

fn assert_is_app_icon(icon: Option<&Icon>) {
    assert!(
        matches!(icon, Some(Icon::AppIcon(id)) if id == "com.if.Amphetamine"),
        "expected the icon passed to spec_to_entry, got {icon:?}"
    );
}

#[test]
fn every_entry_shape_carries_base_score_and_the_icon_passed_in() {
    let specs = [
        build_spec(&inactive(), &Query::Status),
        build_spec(&infinite(false), &Query::Status),
        build_spec(&inactive(), &start_query(Some(30), false)),
        build_spec(&timed(5281, false), &start_query(None, false)),
        build_spec(&inactive(), &Query::Hint),
        build_spec(&Err("boom".to_string()), &Query::Status),
    ];
    for spec in specs {
        let entry = spec_to_entry(spec, app_icon());
        assert_eq!(entry.score, BASE_SCORE);
        assert_is_app_icon(entry.item.icon_ref());
    }
}

#[test]
fn start_shaped_entries_use_start_id_and_carry_payload() {
    for spec in [
        build_spec(&inactive(), &Query::Status),
        build_spec(&inactive(), &start_query(Some(30), false)),
        build_spec(&timed(5281, false), &start_query(None, false)),
        build_spec(&inactive(), &Query::Hint),
    ] {
        let entry = spec_to_entry(spec, default_icon());
        assert_eq!(entry.item.key(), ID_START);
        let primary = entry
            .item
            .actions()
            .primary
            .as_ref()
            .expect("start command");
        assert!(matches!(primary.command, Op::Start { .. }));
        assert_eq!(entry.item.actions().iter().count(), 1);
    }
}

#[test]
fn stop_shaped_entries_use_stop_id() {
    for spec in [
        build_spec(&infinite(false), &Query::Status),
        build_spec(&timed(5281, false), &Query::Hint),
    ] {
        let entry = spec_to_entry(spec, default_icon());
        assert_eq!(entry.item.key(), ID_STOP);
        let primary = entry.item.actions().primary.as_ref().expect("stop command");
        assert_eq!(primary.command, Op::Stop);
    }
}

#[test]
fn error_entry_carries_no_action() {
    let entry = spec_to_entry(
        build_spec(&Err("boom".to_string()), &Query::Status),
        default_icon(),
    );
    assert_eq!(entry.item.key(), ID_ERROR);
    assert_eq!(entry.item.actions().iter().count(), 0);
}

// ----- resolve_icon ---------------------------------------

#[test]
fn resolve_icon_error_status_is_default_even_with_a_backend_icon() {
    let status: Result<SessionStatus, String> = Err("boom".to_string());
    assert!(matches!(resolve_icon(&status, None), Icon::HeroIcon(ref name) if name == "bolt"));
    assert!(matches!(
        resolve_icon(&status, Some(app_icon())),
        Icon::HeroIcon(ref name) if name == "bolt"
    ));
}

#[test]
fn resolve_icon_ok_status_falls_back_to_default_without_a_backend_icon() {
    assert!(matches!(
        resolve_icon(&inactive(), None),
        Icon::HeroIcon(ref name) if name == "bolt"
    ));
}

#[test]
fn resolve_icon_ok_status_uses_the_backend_icon_when_present() {
    assert!(matches!(
        resolve_icon(&inactive(), Some(app_icon())),
        Icon::AppIcon(ref id) if id == "com.if.Amphetamine"
    ));
}
