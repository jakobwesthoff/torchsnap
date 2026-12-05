// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::time::Instant;

use super::*;

/// A wait whose redraws are counted rather than run.
fn waits(debounce: &mut Debounce, at: Instant, redraws: &Cell<Vec<Duration>>) -> bool {
    debounce.waited(at, |rest| {
        let mut asked = redraws.take();
        asked.push(rest);
        redraws.set(asked);
        Task::ready(())
    })
}

#[test]
fn a_wait_holds_until_the_loading_wait_has_passed() {
    let (start, redraws) = (Instant::now(), Cell::new(Vec::new()));
    let mut debounce = Debounce::default();
    assert!(!waits(&mut debounce, start, &redraws));
    assert!(!waits(
        &mut debounce,
        start + LOADING_AFTER - Duration::from_millis(1),
        &redraws
    ));
    assert!(waits(&mut debounce, start + LOADING_AFTER, &redraws));
    assert!(waits(&mut debounce, start + LOADING_AFTER * 3, &redraws));
}

#[test]
fn a_wait_asks_once_for_the_redraw_at_its_end() {
    let (start, redraws) = (Instant::now(), Cell::new(Vec::new()));
    let mut debounce = Debounce::default();
    waits(&mut debounce, start, &redraws);
    waits(&mut debounce, start + Duration::from_millis(50), &redraws);
    assert_eq!(redraws.take(), [LOADING_AFTER]);
}

#[test]
fn a_new_wait_counts_from_its_own_start() {
    let (start, redraws) = (Instant::now(), Cell::new(Vec::new()));
    let mut first = Debounce::default();
    waits(&mut first, start, &redraws);
    let later = start + LOADING_AFTER * 2;
    let mut second = Debounce::default();
    assert!(waits(&mut first, later, &redraws));
    assert!(
        !waits(&mut second, later, &redraws),
        "it starts at its first frame"
    );
}
