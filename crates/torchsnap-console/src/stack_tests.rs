// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_test_support::stack_serial;

#[test]
fn a_window_admits_its_limit_per_second_and_starts_over_with_the_next() {
    let window = SecondWindow::new(3);
    let admitted: Vec<bool> = (0..5).map(|_| window.admit(7)).collect();
    assert_eq!(admitted, [true, true, true, false, false]);

    assert!(window.admit(8), "a new second starts a new count");
    assert!(window.admit(8) && window.admit(8));
    assert!(!window.admit(8));
}

#[test]
fn a_capture_names_the_function_that_took_it() {
    let _serial = stack_serial();
    let text = Stack::capture_unbudgeted().text();
    // The dev profile has line tables; a release build keeps the symbol
    // table only, and both carry the function name.
    assert!(
        text.contains("a_capture_names_the_function_that_took_it"),
        "{text}"
    );
}

#[test]
fn only_error_and_warn_capture() {
    let _serial = stack_serial();
    let budget = CaptureBudget::new();
    let before = Stack::captured_by_this_thread();
    for level in [Level::Trace, Level::Debug, Level::Info] {
        assert!(Stack::capture_for(level, &budget).is_none(), "{level:?}");
    }
    assert_eq!(Stack::captured_by_this_thread(), before);
    assert!(Stack::capture_for(Level::Error, &budget).is_some());
    assert!(Stack::capture_for(Level::Warn, &budget).is_some());
}

#[test]
fn an_exhausted_budget_takes_no_capture() {
    let _serial = stack_serial();
    let window = SecondWindow::new(1);
    let before = Stack::captured_by_this_thread();

    assert!(Stack::capture_within(&window, 5).is_some());
    assert!(Stack::capture_within(&window, 5).is_none());

    assert_eq!(Stack::captured_by_this_thread(), before + 1);
}

#[test]
fn warns_cannot_use_up_the_errors_share() {
    let _serial = stack_serial();
    let budget = CaptureBudget::new();
    let warns = (0..100)
        .filter(|_| Stack::capture_for(Level::Warn, &budget).is_some())
        .count();
    let errors = (0..100)
        .filter(|_| Stack::capture_for(Level::Error, &budget).is_some())
        .count();
    // Within one real second at most; a rollover between the calls
    // can only add captures.
    assert!(warns >= MAX_WARN_CAPTURES_PER_SECOND as usize, "{warns}");
    assert!(errors >= MAX_ERROR_CAPTURES_PER_SECOND as usize, "{errors}");
    assert!(
        warns <= 2 * MAX_WARN_CAPTURES_PER_SECOND as usize,
        "{warns}"
    );
    assert!(
        errors <= 2 * MAX_ERROR_CAPTURES_PER_SECOND as usize,
        "{errors}"
    );
}

#[test]
fn nothing_captures_while_a_thread_resolves() {
    let _serial = stack_serial();
    let stack = Stack::capture_unbudgeted();
    let (started, started_rx) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel::<()>();
    // Hold the count the way `text` does, without the slow part.
    let holder = std::thread::spawn(move || {
        let _resolving = Resolving::begin();
        started.send(()).expect("the test is waiting");
        release_rx.recv().expect("the test releases");
    });
    started_rx.recv().expect("the holder started");

    let window = SecondWindow::new(100);
    assert!(Stack::capture_within(&window, 3).is_none());

    release.send(()).expect("the holder is waiting");
    holder.join().expect("the holder ends cleanly");
    assert!(Stack::capture_within(&window, 3).is_some());
    drop(stack);
}

#[test]
fn nothing_captures_inside_backtrace_code() {
    let _serial = stack_serial();
    let window = SecondWindow::new(100);
    let _inside = BacktraceGuard::enter();
    assert!(Stack::capture_within(&window, 3).is_none());
}

#[test]
fn text_counts_as_resolving_and_ends_the_count_when_done() {
    let _serial = stack_serial();
    let stack = Stack::capture_unbudgeted();
    assert_eq!(RESOLVING.load(Ordering::SeqCst), 0);
    let text = stack.text();
    assert!(!text.is_empty());
    assert_eq!(RESOLVING.load(Ordering::SeqCst), 0);
}

#[test]
fn a_stack_prints_without_resolving_and_equals_only_itself() {
    let one = Stack::capture_unbudgeted();
    let same = one.clone();
    let other = Stack::capture_unbudgeted();

    assert_eq!(format!("{one:?}"), "Stack(captured)");
    assert_eq!(one, same);
    assert_ne!(one, other);
}
