// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Marks the panics that host code catches on purpose.
//!
//! The process-wide panic hook runs before a panic unwinds, so it cannot
//! tell a panic that ends the process from one that a `catch_unwind` a few
//! frames up turns into a log record. Code that recovers from a panic runs
//! its work inside [`recovering`], and the hook asks [`is_recovering`].
//!
//! Both flags are `const` thread-locals of a type without a destructor and
//! are read with `try_with`: the hook reads them while a thread may be
//! tearing down its thread-locals, and a failing access inside a hook
//! aborts the process.

use std::cell::Cell;

thread_local! {
    /// How many [`recovering`] scopes this thread is inside.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    /// Set by the hook when it classified a panic as recovered because of
    /// a scope, and cleared when that scope ends.
    static IN_FLIGHT: Cell<bool> = const { Cell::new(false) };
    /// Set while this thread is inside a call of std's backtrace code.
    static IN_BACKTRACE: Cell<bool> = const { Cell::new(false) };
}

/// Marks the calling thread as inside std's backtrace code until dropped.
///
/// Capturing and resolving a backtrace both hold one process-wide lock in
/// std, which is not reentrant. A panic raised inside that code runs the
/// hook before it unwinds, and a hook that captures a backtrace of its own
/// would wait for the lock its thread holds. The hook asks
/// [`in_backtrace`] and skips its capture.
pub struct BacktraceGuard {
    was: bool,
}

impl BacktraceGuard {
    pub fn enter() -> Self {
        let was = IN_BACKTRACE.replace(true);
        Self { was }
    }
}

impl Drop for BacktraceGuard {
    fn drop(&mut self) {
        crate::best_effort::discard(
            IN_BACKTRACE.try_with(|flag| flag.set(self.was)),
            "a destroyed thread-local holds no flag to restore",
        );
    }
}

/// Whether the calling thread is inside std's backtrace code, as far as
/// [`BacktraceGuard`] knows. False when the thread-local is gone.
pub fn in_backtrace() -> bool {
    IN_BACKTRACE.try_with(Cell::get).unwrap_or(false)
}

/// Ends one scope when dropped, also by unwinding.
struct Scope;

impl Drop for Scope {
    fn drop(&mut self) {
        // A thread that is already tearing down its thread-locals has no
        // scope left to end.
        crate::best_effort::discard(
            DEPTH.try_with(|depth| depth.set(depth.get().saturating_sub(1))),
            "a destroyed thread-local has no scope left to end",
        );
        crate::best_effort::discard(
            IN_FLIGHT.try_with(|flag| flag.set(false)),
            "a destroyed thread-local has no panic left in flight",
        );
    }
}

/// Runs `work` as code whose panics the caller catches. Wrap it the way
/// the catch sits: `catch_unwind(|| recovering(work))`, so the scope ends
/// while the panic unwinds out of `work`.
pub fn recovering<R>(work: impl FnOnce() -> R) -> R {
    DEPTH.with(|depth| depth.set(depth.get() + 1));
    let _scope = Scope;
    work()
}

/// Whether the calling thread is inside a [`recovering`] scope. False when
/// the thread-local is gone.
pub fn is_recovering() -> bool {
    DEPTH.try_with(|depth| depth.get() > 0).unwrap_or(false)
}

/// The hook's classification of a panic by scope: `Recovered` when the
/// thread is inside a scope and no earlier panic of that scope is still
/// unwinding. A second panic while one unwinds (a destructor that panics)
/// ends the process, so it counts as a crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeVerdict {
    Recovered,
    Crash,
    NoScope,
}

/// Classifies the panic in flight on this thread and records the verdict
/// for the next one. Call from the panic hook only.
pub fn classify_in_scope() -> ScopeVerdict {
    if !is_recovering() {
        return ScopeVerdict::NoScope;
    }
    let already = IN_FLIGHT.try_with(Cell::get).unwrap_or(false);
    if already {
        return ScopeVerdict::Crash;
    }
    crate::best_effort::discard(
        IN_FLIGHT.try_with(|flag| flag.set(true)),
        "a destroyed thread-local cannot hold the flag",
    );
    ScopeVerdict::Recovered
}

#[cfg(test)]
mod tests {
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
}
