// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;

#[test]
fn a_scope_marks_its_thread_and_ends_with_the_work() {
    assert!(!is_recovering());
    recovering(|| assert!(is_recovering()));
    assert!(!is_recovering());
}

#[test]
fn scopes_nest() {
    recovering(|| {
        recovering(|| assert!(is_recovering()));
        assert!(is_recovering(), "the outer scope is still open");
    });
    assert!(!is_recovering());
}

#[test]
fn a_scope_ends_when_the_work_panics() {
    let outcome = catch_unwind(|| recovering(|| panic!("work panics")));
    assert!(outcome.is_err());
    assert!(!is_recovering());
}

#[test]
fn the_mark_belongs_to_one_thread() {
    recovering(|| {
        let other = std::thread::spawn(is_recovering)
            .join()
            .expect("the probe thread does not panic");
        assert!(!other);
    });
}

#[test]
fn the_backtrace_mark_nests_and_ends_with_its_guard() {
    assert!(!in_backtrace());
    {
        let _outer = BacktraceGuard::enter();
        {
            let _inner = BacktraceGuard::enter();
            assert!(in_backtrace());
        }
        assert!(in_backtrace(), "the outer guard is still alive");
    }
    assert!(!in_backtrace());
}

#[test]
fn the_backtrace_mark_ends_when_the_work_panics() {
    let outcome = catch_unwind(|| {
        let _guard = BacktraceGuard::enter();
        panic!("inside backtrace code");
    });
    assert!(outcome.is_err());
    assert!(!in_backtrace());
}

#[test]
fn outside_a_scope_the_verdict_is_no_scope() {
    assert_eq!(classify_in_scope(), ScopeVerdict::NoScope);
}

#[test]
fn a_second_panic_inside_one_scope_is_a_crash_and_the_scope_end_resets() {
    recovering(|| {
        assert_eq!(classify_in_scope(), ScopeVerdict::Recovered);
        assert_eq!(classify_in_scope(), ScopeVerdict::Crash);
    });
    recovering(|| assert_eq!(classify_in_scope(), ScopeVerdict::Recovered));
}

#[test]
fn the_flags_can_be_read_from_a_thread_local_destructor() {
    struct ReadsOnDrop(std::sync::mpsc::Sender<(bool, ScopeVerdict)>);
    impl Drop for ReadsOnDrop {
        fn drop(&mut self) {
            self.0
                .send((is_recovering(), classify_in_scope()))
                .expect("the receiver outlives the thread");
        }
    }
    thread_local! {
        static HOLDER: std::cell::RefCell<Option<ReadsOnDrop>> =
            const { std::cell::RefCell::new(None) };
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        HOLDER.with(|holder| *holder.borrow_mut() = Some(ReadsOnDrop(tx)));
    })
    .join()
    .expect("the thread ends without a panic");
    assert_eq!(
        rx.recv().expect("the destructor ran"),
        (false, ScopeVerdict::NoScope)
    );
}

#[test]
fn unwinding_out_of_catch_unwind_with_the_scope_inside_resets_the_flag() {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        recovering(|| {
            assert_eq!(classify_in_scope(), ScopeVerdict::Recovered);
            panic!("recovered");
        })
    }));
    assert!(outcome.is_err());
    recovering(|| assert_eq!(classify_in_scope(), ScopeVerdict::Recovered));
}

#[test]
fn a_panic_message_is_read_from_both_payload_types() {
    let text = catch_unwind(|| panic!("plain")).unwrap_err();
    let formatted = catch_unwind(|| panic!("{}", "formatted")).unwrap_err();
    assert_eq!(panic_message(text.as_ref()), "plain");
    assert_eq!(panic_message(formatted.as_ref()), "formatted");
}
