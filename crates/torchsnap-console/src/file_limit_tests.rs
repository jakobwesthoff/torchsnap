// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn at(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

#[test]
fn a_window_takes_600_lines_and_320_kib_per_gadget_and_class() {
    assert_eq!(FILE_LINES_PER_WINDOW, 600);
    assert_eq!(MAX_FILE_BYTES_PER_WINDOW, 320 * 1024);
    assert_eq!(FILE_WINDOW, Duration::from_secs(60));
}

#[test]
fn a_gadget_needs_more_than_thirty_minutes_to_replace_the_retained_files() {
    // The worst case: both classes write a full budget, twice around
    // the edge of a fixed window. The budget counts the overhead of a
    // line, so a line is charged what it is written at.
    let classes = 2;
    let around_the_edge = 2;
    let per_minute = classes * around_the_edge * MAX_FILE_BYTES_PER_WINDOW;
    let minutes = FILE_RETAINED_BYTES as f64 / per_minute as f64;
    assert!(minutes > 30.0, "{minutes} minutes");
    assert!(
        FILE_LINES_PER_WINDOW as usize * LINE_OVERHEAD < MAX_FILE_BYTES_PER_WINDOW,
        "the line budget alone must not use up the byte budget"
    );
}

#[test]
fn the_line_budget_passes_and_the_rest_of_the_window_is_dropped() {
    let mut limiter = FileLimiter::default();
    let start = Instant::now();
    for _ in 0..FILE_LINES_PER_WINDOW {
        assert_eq!(
            limiter.admit("g", LimitClass::Guest, true, 10, start),
            Admit::Admitted { resumed: 0 }
        );
    }
    assert_eq!(
        limiter.admit("g", LimitClass::Guest, true, 10, start),
        Admit::FirstDropped
    );
    assert_eq!(
        limiter.admit("g", LimitClass::Guest, true, 10, start),
        Admit::Dropped
    );
}

#[test]
fn the_byte_budget_ends_the_window_before_the_line_budget() {
    let mut limiter = FileLimiter::default();
    let start = Instant::now();
    assert_eq!(
        limiter.admit(
            "g",
            LimitClass::Guest,
            true,
            MAX_FILE_BYTES_PER_WINDOW,
            start
        ),
        Admit::Admitted { resumed: 0 }
    );
    assert_eq!(
        limiter.admit("g", LimitClass::Guest, true, 1, start),
        Admit::FirstDropped
    );
}

#[test]
fn the_next_window_admits_again_and_reports_the_count_once() {
    let mut limiter = FileLimiter::default();
    let start = Instant::now();
    for _ in 0..FILE_LINES_PER_WINDOW + 2 {
        limiter.admit("g", LimitClass::Guest, true, 10, start);
    }

    assert_eq!(
        limiter.admit("g", LimitClass::Guest, true, 10, at(start, 60)),
        Admit::Admitted { resumed: 2 }
    );
    assert_eq!(
        limiter.admit("g", LimitClass::Guest, true, 10, at(start, 61)),
        Admit::Admitted { resumed: 0 }
    );
}

#[test]
fn warnings_and_errors_have_a_budget_apart_from_info_and_below() {
    let mut limiter = FileLimiter::default();
    let start = Instant::now();
    for _ in 0..=FILE_LINES_PER_WINDOW {
        limiter.admit("g", LimitClass::Guest, false, 10, start);
    }

    assert_eq!(
        limiter.admit("g", LimitClass::Guest, false, 10, start),
        Admit::Dropped,
        "the verbose budget is spent"
    );
    assert_eq!(
        limiter.admit("g", LimitClass::Guest, true, 10, start),
        Admit::Admitted { resumed: 0 },
        "an error still passes"
    );
}

#[test]
fn gadgets_and_classes_have_their_own_budget() {
    let mut limiter = FileLimiter::default();
    let start = Instant::now();
    for _ in 0..=FILE_LINES_PER_WINDOW {
        limiter.admit("g", LimitClass::Guest, true, 10, start);
    }
    assert_eq!(
        limiter.admit("other", LimitClass::Guest, true, 10, start),
        Admit::Admitted { resumed: 0 }
    );
    assert_eq!(
        limiter.admit("g", LimitClass::Capability, true, 10, start),
        Admit::Admitted { resumed: 0 }
    );
}

#[test]
fn a_line_over_the_byte_budget_in_a_fresh_window_is_admitted_alone() {
    let mut limiter = FileLimiter::default();
    let start = Instant::now();
    assert_eq!(
        limiter.admit(
            "g",
            LimitClass::Guest,
            true,
            MAX_FILE_BYTES_PER_WINDOW + 1,
            start
        ),
        Admit::Admitted { resumed: 0 },
        "the first line of a window always fits"
    );
}
