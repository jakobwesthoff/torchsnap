// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use torchsnap_gadget_manifest::test_support::gid;

use super::*;

// -----------------------------------------------------
// records
// -----------------------------------------------------

#[test]
fn a_change_wakes_the_subscribers_only_when_a_record_differs() {
    let status = GadgetStatusStore::default();
    let mut records = status.subscribe();
    let mut woke = || {
        let changed = records.has_changed().expect("the store lives");
        records.mark_unchanged();
        changed
    };
    let id = gid("broken");

    status.turned_off(&id);
    status.set_problem(&id, None);
    status.start_ended(&id);
    assert!(!woke(), "nothing to clear");

    status.starting(&id);
    assert!(woke());
    status.start_ended(&id);
    assert!(woke());

    status.failed_to_start(&id, "no clipboard".into());
    assert!(woke());
    status.failed_to_start(&id, "no clipboard".into());
    assert!(!woke(), "the same reason");
    status.failed_to_start(&id, "no display".into());
    assert!(woke());
    status.starting(&id);
    assert!(woke());

    status.crashed(&id, "unreachable".into());
    assert!(woke());
    status.crashed(&id, "unreachable".into());
    assert!(!woke());

    status.announce();
    assert!(woke(), "announced without a change");
}

#[test]
fn a_problem_keeps_the_latest_text_per_gadget() {
    let status = GadgetStatusStore::default();

    status.set_problem(&gid("flaky"), Some("token expired".into()));
    status.set_problem(&gid("flaky"), Some("service down".into()));
    status.set_problem(&gid("other"), Some("no network".into()));

    assert_eq!(
        status.problems(),
        BTreeMap::from([
            (gid("flaky"), "service down".to_string()),
            (gid("other"), "no network".to_string()),
        ])
    );
}

/// A record with every field set, the gadget not running for `reason`.
fn full_record(status: &GadgetStatusStore, id: &GadgetId, reason: &NotRunning) {
    let console = Collector::new(true).log().for_gadget(id.as_str());
    match reason {
        NotRunning::FailedToStart(text) => status.failed_to_start(id, text.clone()),
        NotRunning::Crashed(cause) => status.crashed(id, cause.clone()),
        NotRunning::Starting => status.starting(id),
    }
    status.set_problem(id, Some("token expired".into()));
    status.set_host_note(id, HostNoteKind::SlowCall, "slow".into(), &console);
    status.set_host_note(id, HostNoteKind::SqlWorker, "worker".into(), &console);
}

fn record_after(reason: &NotRunning, change: fn(&GadgetStatusStore, &GadgetId)) -> GadgetStatus {
    let status = GadgetStatusStore::default();
    let id = gid("things");
    full_record(&status, &id, reason);
    change(&status, &id);
    let record = status.subscribe().borrow().get(&id).cloned();
    record.unwrap_or_default()
}

#[test]
fn each_step_clears_its_own_part_of_the_record() {
    let failed = NotRunning::FailedToStart("no clipboard".into());
    let crashed = NotRunning::Crashed("unreachable".into());

    for reason in [&failed, &crashed] {
        let full = record_after(reason, |_, _| {});
        assert_eq!(full.not_running.as_ref(), Some(reason));

        assert_eq!(
            record_after(reason, GadgetStatusStore::turned_on),
            GadgetStatus {
                problem: None,
                ..full.clone()
            }
        );
        assert_eq!(
            record_after(reason, GadgetStatusStore::starting),
            GadgetStatus {
                not_running: Some(NotRunning::Starting),
                ..full.clone()
            }
        );
        assert_eq!(
            record_after(reason, GadgetStatusStore::start_ended),
            full,
            "a failure or a crash outlasts the end of the start"
        );
        assert_eq!(
            record_after(reason, |status, id| {
                status.starting(id);
                status.start_ended(id);
            }),
            GadgetStatus {
                not_running: None,
                ..full.clone()
            }
        );
        assert_eq!(
            record_after(reason, GadgetStatusStore::turned_off),
            GadgetStatus {
                not_running: None,
                problem: None,
                ..full.clone()
            },
            "the host notes stay"
        );
        assert_eq!(
            record_after(reason, |status, id| status.crashed(id, "again".into())),
            GadgetStatus {
                not_running: Some(NotRunning::Crashed("again".into())),
                problem: None,
                ..full.clone()
            }
        );
        assert_eq!(
            record_after(reason, GadgetStatusStore::clear_host_notes_on_start),
            GadgetStatus {
                host_notes: BTreeMap::from([(HostNoteKind::SqlWorker, "worker".to_owned())]),
                ..full
            }
        );
    }
}

// -----------------------------------------------------
// host notes
// -----------------------------------------------------

use torchsnap_base::console::{Collector, Level};

/// The messages and levels of the records `collector` holds.
fn records(collector: &Collector) -> Vec<(Level, String)> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.host")
        .map(|record| (record.level, record.message.clone()))
        .collect()
}

#[test]
fn a_host_note_is_kept_by_its_kind_and_written_once_per_text() {
    let collector = Collector::new(true);
    let console = collector.log().for_gadget("things");
    let notes = GadgetStatusStore::default();

    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::Pictures,
        "Its pictures are paused".into(),
        &console,
    );
    assert_eq!(
        notes_of(&notes, &gid("things")),
        [
            (HostNoteKind::Pictures, "Its pictures are paused".to_owned()),
            (HostNoteKind::SlowCall, "Its calls are slow".to_owned()),
        ],
        "in the order of their kind"
    );
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "Its calls are slower".into(),
        &console,
    );
    assert_eq!(
        records(&collector),
        [
            (Level::Warn, "Its calls are slow".to_owned()),
            (Level::Warn, "Its pictures are paused".to_owned()),
            (Level::Warn, "Its calls are slower".to_owned()),
        ],
        "an unchanged text writes no second record"
    );
}

#[test]
fn clearing_a_host_note_writes_its_resolution_only_when_one_was_there() {
    let collector = Collector::new(true);
    let console = collector.log().for_gadget("things");
    let notes = GadgetStatusStore::default();
    notes.clear_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "Its calls are fast again",
        &console,
    );
    assert!(records(&collector).is_empty());

    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );
    notes.clear_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "Its calls are fast again",
        &console,
    );
    assert!(notes.subscribe().borrow().is_empty());
    assert_eq!(
        records(&collector).last(),
        Some(&(Level::Info, "Its calls are fast again".to_owned()))
    );
}

#[test]
fn host_notes_and_the_gadgets_own_problem_never_clear_each_other() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = GadgetStatusStore::default();
    notes.set_problem(&gid("things"), Some("token expired".into()));
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );

    notes.set_problem(&gid("things"), None);
    assert_eq!(
        notes_of(&notes, &gid("things")).len(),
        1,
        "clear-problem keeps it"
    );

    notes.set_problem(&gid("things"), Some("token expired".into()));
    notes.clear_host_note(&gid("things"), HostNoteKind::SlowCall, "fast", &console);
    assert_eq!(
        notes.problems().get("things").map(String::as_str),
        Some("token expired")
    );
}

#[test]
fn a_host_note_is_cleaned_and_cut_like_a_problem() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = GadgetStatusStore::default();
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        format!("a\u{202e}b{}", "x".repeat(600)),
        &console,
    );
    let [(_, text)] = &notes_of(&notes, &gid("things"))[..] else {
        panic!("one note");
    };
    assert!(text.starts_with("ab"));
    assert_eq!(text.chars().count(), 500);
}

#[test]
fn a_change_of_a_host_note_is_announced() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = GadgetStatusStore::default();
    let mut records = notes.subscribe();
    let mut woke = || {
        let changed = records.has_changed().expect("the store lives");
        records.mark_unchanged();
        changed
    };
    let set = || {
        notes.set_host_note(
            &gid("things"),
            HostNoteKind::SlowCall,
            "slow".into(),
            &console,
        );
    };

    set();
    assert!(woke());
    set();
    assert!(!woke());
    notes.clear_host_note(&gid("things"), HostNoteKind::SlowCall, "fast", &console);
    assert!(woke());
}

#[test]
fn a_gadgets_host_notes_handle_sets_and_clears_the_notes_of_its_gadget() {
    let collector = Collector::new(true);
    let notes = Arc::new(GadgetStatusStore::default());
    let handle = HostNotes::new(
        &gid("things"),
        Arc::clone(&notes),
        collector.log().for_gadget("things"),
    );
    let copy = handle.clone();

    copy.set(HostNoteKind::SlowCall, "Its calls are slow");
    assert_eq!(
        notes_of(&notes, &gid("things")),
        [(HostNoteKind::SlowCall, "Its calls are slow".to_owned())]
    );
    handle.clear(HostNoteKind::SlowCall, "Its calls are fast again");
    assert!(notes.subscribe().borrow().is_empty());
    let gadgets: Vec<_> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.host")
        .map(|record| record.gadget.clone())
        .collect();
    assert_eq!(
        gadgets,
        [Some("things".to_owned()), Some("things".to_owned())]
    );
}

#[test]
fn the_debug_form_of_a_host_notes_handle_names_the_gadget_and_nothing_else() {
    let handle = HostNotes::new(
        &gid("things"),
        Arc::new(GadgetStatusStore::default()),
        Collector::new(true).log().for_gadget("things"),
    );
    assert_eq!(
        format!("{handle:?}"),
        "HostNotes { gadget_id: \"things\", .. }"
    );
}

#[test]
fn a_start_that_clears_the_last_note_of_a_gadget_drops_the_gadget_from_the_list() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = GadgetStatusStore::default();
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::Pictures,
        "held".into(),
        &console,
    );
    notes.set_host_note(
        &gid("others"),
        HostNoteKind::SlowCall,
        "slow".into(),
        &console,
    );

    notes.clear_host_notes_on_start(&gid("things"));

    let listed: Vec<GadgetId> = notes.subscribe().borrow().keys().cloned().collect();
    assert_eq!(listed, ["others"], "no empty entry stays behind");
}
