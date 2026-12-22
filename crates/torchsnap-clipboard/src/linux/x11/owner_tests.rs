// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::time::Duration;

fn claim() -> Command {
    Command::Claim { offer: Vec::new() }
}

#[test]
fn one_take_serves_every_queued_command() {
    let shared = OwnerShared::new();
    shared.lock().commands.push_back(claim());
    shared.lock().commands.push_back(Command::Stop);
    let taken = shared.take_commands();
    assert!(matches!(taken[..], [Command::Claim { .. }, Command::Stop]));
    assert!(shared.take_commands().is_empty());
}

#[test]
fn an_outcome_reported_from_the_owner_thread_reaches_the_caller() {
    let shared = Arc::new(OwnerShared::new());
    let owner_side = Arc::clone(&shared);
    let owner = std::thread::spawn(move || owner_side.report(Ok(())));
    shared
        .wait_for_outcome(Instant::now() + Duration::from_secs(10))
        .expect("the owner reported success");
    owner.join().expect("the report returns");
}

#[test]
fn an_owner_that_ended_fails_the_wait_at_once() {
    let shared = Arc::new(OwnerShared::new());
    let owner_side = Arc::clone(&shared);
    let owner = std::thread::spawn(move || owner_side.mark_ended());
    let started = Instant::now();
    assert!(matches!(
        shared.wait_for_outcome(started + Duration::from_secs(10)),
        Err(ClipboardError::X11OwnerEnded)
    ));
    assert!(started.elapsed() < Duration::from_secs(10));
    owner.join().expect("the end returns");
}

#[test]
fn no_outcome_by_the_deadline_times_out() {
    let shared = OwnerShared::new();
    assert!(matches!(
        shared.wait_for_outcome(Instant::now() + Duration::from_millis(20)),
        Err(ClipboardError::TimedOut)
    ));
}
