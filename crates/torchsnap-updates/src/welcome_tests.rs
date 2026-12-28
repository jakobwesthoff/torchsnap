// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use serde_json::json;
use torchsnap_base::settings::{Durability, FileSettingsStore};

fn store_in(dir: &tempfile::TempDir) -> FileSettingsStore {
    FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
        .expect("empty dir opens")
}

#[test]
fn never_seen_is_due() {
    assert!(welcome_due(None));
}

#[test]
fn an_older_revision_is_due() {
    assert!(welcome_due(Some(&json!(WELCOME_REVISION - 1))));
}

#[test]
fn the_current_revision_is_not_due() {
    assert!(!welcome_due(Some(&json!(WELCOME_REVISION))));
}

#[test]
fn a_newer_revision_is_not_due() {
    assert!(!welcome_due(Some(&json!(WELCOME_REVISION + 1))));
}

#[test]
fn a_malformed_revision_is_due() {
    assert!(welcome_due(Some(&json!("1"))));
    assert!(welcome_due(Some(&json!(-1))));
    assert!(welcome_due(Some(&json!(1.5))));
    assert!(welcome_due(Some(&json!(null))));
    assert!(welcome_due(Some(&json!(true))));
}

#[test]
fn due_reads_the_stored_revision() {
    let dir = tempfile::tempdir().unwrap();
    let settings = store_in(&dir);
    let state = WelcomeState::default();
    assert!(state.is_due(&settings));

    settings.set(WelcomeSeenRevision::KEY, json!(WELCOME_REVISION));
    assert!(!state.is_due(&settings));

    settings.set(WelcomeSeenRevision::KEY, json!("garbage"));
    assert!(state.is_due(&settings));
}

#[test]
fn cannot_finish_before_the_last_step() {
    let state = WelcomeState::default();
    assert_eq!(state.finish(), None);
    assert!(!state.may_close());
}

#[test]
fn finishing_on_the_last_step_carries_the_update_answer() {
    let state = WelcomeState::default();
    state.ready_to_finish(false);
    assert_eq!(
        state.finish(),
        Some(Finish {
            automatic_checks: false
        })
    );
    assert!(state.may_close());
}

#[test]
fn going_back_from_the_last_step_cannot_finish() {
    let state = WelcomeState::default();
    state.ready_to_finish(true);
    state.not_ready();
    assert_eq!(state.finish(), None);
}

#[test]
fn the_latest_answer_counts() {
    let state = WelcomeState::default();
    state.ready_to_finish(true);
    state.ready_to_finish(false);
    assert_eq!(
        state.finish(),
        Some(Finish {
            automatic_checks: false
        })
    );
}

#[test]
fn finishing_happens_once() {
    let state = WelcomeState::default();
    state.ready_to_finish(true);
    assert!(state.finish().is_some());
    assert_eq!(state.finish(), None);
}

#[test]
fn a_closed_window_starts_over() {
    let state = WelcomeState::default();
    state.ready_to_finish(true);
    state.finish();
    state.closed();
    assert!(!state.may_close());
    assert_eq!(state.finish(), None);
}

#[test]
fn closing_while_ready_drops_the_ready_state() {
    let state = WelcomeState::default();
    state.ready_to_finish(true);
    state.closed();
    assert_eq!(state.finish(), None);
}

#[test]
fn the_close_is_refused_while_the_last_step_shows() {
    let state = WelcomeState::default();
    state.ready_to_finish(true);
    assert!(!state.may_close());
}

#[test]
fn the_shortcut_is_a_normal_press_outside_the_last_step() {
    let state = WelcomeState::default();
    assert_eq!(state.launcher_shortcut_pressed(), None);
    assert!(!state.may_close());

    state.ready_to_finish(true);
    state.not_ready();
    assert_eq!(state.launcher_shortcut_pressed(), None);
}

#[test]
fn the_shortcut_finishes_on_the_last_step_once() {
    let state = WelcomeState::default();
    state.ready_to_finish(true);
    assert_eq!(
        state.launcher_shortcut_pressed(),
        Some(Finish {
            automatic_checks: true
        })
    );
    assert!(state.may_close());
    assert_eq!(state.launcher_shortcut_pressed(), None);
}

#[test]
fn the_shortcut_carries_the_update_answer() {
    let state = WelcomeState::default();
    state.ready_to_finish(false);
    let finish = state.launcher_shortcut_pressed().expect("ready");
    assert!(!finish.automatic_checks);
}

#[test]
fn the_first_check_waits_sixty_seconds_when_checks_are_on() {
    let on = Finish {
        automatic_checks: true,
    };
    assert_eq!(on.first_check_delay(), Some(Duration::from_secs(60)));
    let off = Finish {
        automatic_checks: false,
    };
    assert_eq!(off.first_check_delay(), None);
}

#[test]
fn storing_writes_both_answers_to_disk() {
    let dir = tempfile::tempdir().unwrap();
    let settings = store_in(&dir);
    Finish {
        automatic_checks: false,
    }
    .store(&settings)
    .unwrap();

    let reopened = store_in(&dir);
    assert_eq!(
        reopened.get(UpdatesAutomaticChecks::KEY),
        Some(json!(false))
    );
    assert_eq!(
        reopened.get(WelcomeSeenRevision::KEY),
        Some(json!(WELCOME_REVISION))
    );
    assert!(!WelcomeState::default().is_due(&reopened));
}

#[test]
fn storing_overwrites_a_malformed_revision() {
    let dir = tempfile::tempdir().unwrap();
    let settings = store_in(&dir);
    settings.set(WelcomeSeenRevision::KEY, json!("x"));
    Finish {
        automatic_checks: true,
    }
    .store(&settings)
    .unwrap();
    assert_eq!(
        settings.get(WelcomeSeenRevision::KEY),
        Some(json!(WELCOME_REVISION))
    );
}

#[test]
fn quitting_before_finishing_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let settings = store_in(&dir);
    {
        let state = WelcomeState::default();
        state.ready_to_finish(true);
        // The user quits here: nothing ran `Finish::store`, and the
        // state alone never writes.
    }

    assert_eq!(settings.get(WelcomeSeenRevision::KEY), None);
    assert_eq!(settings.get(UpdatesAutomaticChecks::KEY), None);
    assert!(!dir.path().join("settings.json").exists());
    assert!(WelcomeState::default().is_due(&settings));
}

#[test]
fn finishing_the_state_alone_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let settings = store_in(&dir);
    let state = WelcomeState::default();
    state.ready_to_finish(true);
    state.finish().expect("ready");
    assert_eq!(settings.get(WelcomeSeenRevision::KEY), None);
}
