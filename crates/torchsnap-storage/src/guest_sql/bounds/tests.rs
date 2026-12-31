// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::guest_sql::alloc;
use crate::sql_storage::open_confined;

fn bounds_in(ms: u64, max_result_bytes: usize) -> StatementBounds {
    StatementBounds {
        deadline: std::time::Instant::now() + std::time::Duration::from_millis(ms),
        max_result_bytes,
        max_value_bytes: max_result_bytes,
        abort: None,
    }
}

/// The full anyhow chain, since the outer context hides SQLite's message.
fn error_chain(err: &anyhow::Error) -> String {
    format!("{err:#}")
}

#[test]
fn a_limit_that_fails_to_set_puts_back_the_ones_set_before_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let conn = open_confined(&dir.path().join("storage.sqlite3")).expect("open");
    let length = conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read");
    let columns = conn.limit(Limit::SQLITE_LIMIT_COLUMN).expect("read");

    let error = set_limits(
        &conn,
        &[
            (Limit::SQLITE_LIMIT_LENGTH, 1000),
            (Limit::SQLITE_LIMIT_COLUMN, 10),
            (Limit::SQLITE_LIMIT_FUNCTION_ARG, -1),
        ],
    )
    .expect_err("a negative limit is refused");

    assert!(
        error_chain(&error).starts_with("set SQLITE_LIMIT_FUNCTION_ARG"),
        "{error:#}"
    );
    assert_eq!(
        conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read"),
        length
    );
    assert_eq!(
        conn.limit(Limit::SQLITE_LIMIT_COLUMN).expect("read"),
        columns
    );
}

/// The first handler a connection takes is allocated by SQLite, which a
/// gadget at its memory budget is refused.
#[test]
fn a_deadline_that_cannot_be_installed_leaves_the_connection_as_it_was() {
    let dir = tempfile::tempdir().expect("create temp dir");
    alloc::ensure_installed().expect("the memory bound installs");
    let owner = alloc::Owner::new(8 * 1024 * 1024);
    let _charge = alloc::charge_thread_to(std::sync::Arc::clone(&owner));
    let mut conn = open_confined(&dir.path().join("storage.sqlite3")).expect("open");
    let length = conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read");
    let cut = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let clock = std::sync::Arc::new(ClockSlot::default());
    owner.hold(owner.budget() - owner.used());

    let error = InstalledBounds::install(
        &mut conn,
        &bounds_in(10_000, 4096),
        GuestStatement {
            cut: &cut,
            clock: &clock,
        },
    )
    .err()
    .expect("the handler cannot be installed");

    assert!(
        error_chain(&error).starts_with("install the statement deadline"),
        "{error:#}"
    );
    assert_eq!(
        conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read"),
        length
    );
    assert!(clock.current().is_none(), "the clock was cleared again");
}
