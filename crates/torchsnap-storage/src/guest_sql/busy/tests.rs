// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// What SQLite answers its busy handler's call number `count` for a lock
/// that no statement's clock watches.
fn answer(count: c_int) -> c_int {
    let slot = Arc::new(ClockSlot::default());
    // SAFETY: the pointer is of a slot that lives through the call.
    unsafe { wait_for_lock(Arc::as_ptr(&slot).cast_mut().cast::<c_void>(), count) }
}

#[test]
fn a_statement_waits_again_while_its_wait_is_under_the_budget() {
    let last_step = i32::try_from(LOCK_TIMEOUT.as_millis() / STEP_INTERVAL.as_millis())
        .expect("a few steps")
        - 1;

    assert_eq!(answer(0), 1);
    assert_eq!(answer(last_step), 1);
}

#[test]
fn a_statement_gives_up_once_it_waited_the_whole_budget() {
    let all_steps =
        i32::try_from(LOCK_TIMEOUT.as_millis() / STEP_INTERVAL.as_millis()).expect("a few steps");

    assert_eq!(answer(all_steps), 0);
    assert_eq!(answer(all_steps + 1), 0);
}

/// SQLite never counts below zero; a count that does not fit the steps is
/// read as a wait past the budget.
#[test]
fn a_negative_count_is_a_wait_past_the_budget() {
    assert_eq!(answer(-1), 0);
}

/// Panics in its step and keeps whether the panic counted as recovered.
#[derive(Default)]
struct PanickingStep {
    recovering: std::sync::atomic::AtomicBool,
}

impl LockWait for PanickingStep {
    fn pause(&self) {
        self.recovering.store(
            torchsnap_base::panics::is_recovering(),
            std::sync::atomic::Ordering::SeqCst,
        );
        panic!("the wait fails");
    }
}

/// A panic may not unwind into SQLite. It ends the wait, and the panic hook
/// does not take it for a crash of the app.
#[test]
fn a_panic_in_the_wait_gives_up_and_counts_as_recovered() {
    let step = Arc::new(PanickingStep::default());
    let slot = Arc::new(ClockSlot::new(super::super::bounds::WorkerSeams {
        wait: Arc::clone(&step) as Arc<dyn LockWait>,
        ..Default::default()
    }));

    // SAFETY: the pointer is of a slot that lives through the call.
    let answer = unsafe { wait_for_lock(Arc::as_ptr(&slot).cast_mut().cast::<c_void>(), 0) };

    assert_eq!(answer, 0);
    assert!(step.recovering.load(std::sync::atomic::Ordering::SeqCst));
}

unsafe extern "C" {
    /// SQLite's deferred close, which `libsqlite3-sys` has no binding for.
    fn sqlite3_close_v2(db: *mut ffi::sqlite3) -> c_int;
}

/// A connection that was closed while a statement of it was still
/// unfinalized stays allocated, and SQLite refuses its use.
#[test]
fn a_connection_sqlite_refuses_fails_the_install_with_its_code() {
    super::super::alloc::ensure_installed().expect("the memory bound installs");
    let mut db = std::ptr::null_mut();
    let mut statement = std::ptr::null_mut();
    // SAFETY: plain SQLite calls on a handle this test owns; the zombie
    // handle is freed with the statement's finalize at the end.
    let conn = unsafe {
        assert_eq!(
            ffi::sqlite3_open(c":memory:".as_ptr(), &raw mut db),
            ffi::SQLITE_OK
        );
        assert_eq!(
            ffi::sqlite3_prepare_v2(
                db,
                c"SELECT 1".as_ptr(),
                -1,
                &raw mut statement,
                std::ptr::null_mut()
            ),
            ffi::SQLITE_OK
        );
        assert_eq!(sqlite3_close_v2(db), ffi::SQLITE_OK);
        Connection::from_handle(db).expect("wrapping a handle does not touch it")
    };

    let error = install(&conn, &Arc::new(ClockSlot::default()))
        .expect_err("SQLite refuses the closed connection");

    assert_eq!(
        error.to_string(),
        format!("install the busy handler ({})", ffi::SQLITE_MISUSE)
    );
    drop(conn);
    // SAFETY: the statement is finalized once; this frees the closed
    // connection.
    unsafe { ffi::sqlite3_finalize(statement) };
}
