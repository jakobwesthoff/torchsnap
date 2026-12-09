// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use std::sync::mpsc;

use super::*;

#[test]
fn compiles_run_on_at_most_four_slots() {
    assert!((1..=4).contains(&compile_slots()));
}

#[test]
fn a_compile_waits_while_every_slot_is_taken_and_runs_once_one_is_free() {
    let slots = Arc::new(CompileSlots::new(2));
    let first = slots.take();
    let _second = slots.take();

    let (taken, waiting) = mpsc::channel();
    let third = {
        let slots = Arc::clone(&slots);
        std::thread::spawn(move || {
            let _slot = slots.take();
            torchsnap_base::best_effort::discard(taken.send(()), "the test waits for it");
        })
    };
    let while_full = waiting.recv_timeout(Duration::from_millis(100));
    drop(first);
    let once_free = waiting.recv_timeout(Duration::from_secs(10));

    assert!(
        while_full.is_err(),
        "the third compile ran while two held the slots"
    );
    assert!(
        once_free.is_ok(),
        "the third compile did not run once a slot was free"
    );
    third.join().expect("no panic");
}

#[cfg(unix)]
#[test]
fn a_status_reads_as_its_signal_or_its_exit_code() {
    use std::os::unix::process::ExitStatusExt as _;
    let ended = |raw| Ended {
        status: std::process::ExitStatus::from_raw(raw),
        stderr_tail: String::new(),
    };

    assert_eq!(status(&ended(11)), "signal 11");
    assert_eq!(status(&ended(101 << 8)), "exit code 101");
}
