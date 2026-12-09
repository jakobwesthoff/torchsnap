// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use torchsnap_gadget_manifest::test_support::gid;

use super::*;

// -----------------------------------------------------
// EnableFailures
// -----------------------------------------------------

#[test]
fn on_change_runs_only_when_the_failures_change() {
    let failures = EnableFailures::default();
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    failures.set_on_change(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    failures.clear(&gid("broken"));
    failures.record(&gid("broken"), "no clipboard".into());
    failures.record(&gid("broken"), "no clipboard".into());
    failures.record(&gid("broken"), "no display".into());
    failures.clear(&gid("broken"));
    failures.clear(&gid("broken"));

    assert_eq!(changes.load(Ordering::SeqCst), 3);
}

#[test]
fn on_change_may_read_the_failures() {
    let failures = Arc::new(EnableFailures::default());
    let seen = Arc::new(Mutex::new(Vec::new()));
    {
        let reader = Arc::downgrade(&failures);
        let seen = Arc::clone(&seen);
        failures.set_on_change(move || {
            let failures = reader.upgrade().expect("failures outlive the callback");
            seen.lock().expect("not poisoned").push(failures.snapshot());
        });
    }

    failures.record(&gid("broken"), "no clipboard".into());

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        [BTreeMap::from([(
            gid("broken"),
            "no clipboard".to_string()
        )])]
    );
}

// -----------------------------------------------------
// CrashNotes
// -----------------------------------------------------

#[test]
fn a_crash_note_is_announced_once_per_change() {
    let notes = CrashNotes::default();
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    notes.set_on_change(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    notes.record(&gid("broken"), "unreachable".into());
    notes.record(&gid("broken"), "unreachable".into());
    notes.clear(&gid("broken"));
    notes.clear(&gid("broken"));

    assert_eq!(changes.load(Ordering::SeqCst), 2);
}

// -----------------------------------------------------
// ProblemNotes
// -----------------------------------------------------

#[test]
fn a_problem_note_is_announced_once_per_change() {
    let notes = ProblemNotes::default();
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    notes.set_on_change(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    notes.record(&gid("flaky"), "token expired".into());
    notes.record(&gid("flaky"), "token expired".into());
    notes.clear(&gid("flaky"));
    notes.clear(&gid("flaky"));

    assert_eq!(changes.load(Ordering::SeqCst), 2);
}

#[test]
fn a_problem_note_keeps_the_latest_text_per_gadget() {
    let notes = ProblemNotes::default();

    notes.record(&gid("flaky"), "token expired".into());
    notes.record(&gid("flaky"), "service down".into());
    notes.record(&gid("other"), "no network".into());

    assert_eq!(
        notes.snapshot(),
        BTreeMap::from([
            (gid("flaky"), "service down".to_string()),
            (gid("other"), "no network".to_string()),
        ])
    );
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
    let notes = ProblemNotes::default();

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
    let notes = ProblemNotes::default();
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
    assert!(notes.host_notes().is_empty());
    assert_eq!(
        records(&collector).last(),
        Some(&(Level::Info, "Its calls are fast again".to_owned()))
    );
}

#[test]
fn host_notes_and_the_gadgets_own_problem_never_clear_each_other() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = ProblemNotes::default();
    notes.record(&gid("things"), "token expired".into());
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );

    notes.clear(&gid("things"));
    assert_eq!(
        notes_of(&notes, &gid("things")).len(),
        1,
        "clear-problem keeps it"
    );

    notes.record(&gid("things"), "token expired".into());
    notes.clear_host_note(&gid("things"), HostNoteKind::SlowCall, "fast", &console);
    assert_eq!(
        notes.snapshot().get("things").map(String::as_str),
        Some("token expired")
    );
}

#[test]
fn a_host_note_is_cleaned_and_cut_like_a_problem() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = ProblemNotes::default();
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
    let notes = ProblemNotes::default();
    let changes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&changes);
    notes.set_on_change(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "slow".into(),
        &console,
    );
    notes.set_host_note(
        &gid("things"),
        HostNoteKind::SlowCall,
        "slow".into(),
        &console,
    );
    notes.clear_host_note(&gid("things"), HostNoteKind::SlowCall, "fast", &console);
    assert_eq!(changes.load(Ordering::SeqCst), 2);
}

#[test]
fn a_gadgets_host_notes_handle_sets_and_clears_the_notes_of_its_gadget() {
    let collector = Collector::new(true);
    let notes = Arc::new(ProblemNotes::default());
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
    assert!(notes.host_notes().is_empty());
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
        Arc::new(ProblemNotes::default()),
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
    let notes = ProblemNotes::default();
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

    let listed: Vec<GadgetId> = notes.host_notes().into_keys().collect();
    assert_eq!(listed, ["others"], "no empty entry stays behind");
}
