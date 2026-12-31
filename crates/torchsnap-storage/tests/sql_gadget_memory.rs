// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The memory bound of gadget databases wraps SQLite's allocator for the
//! whole process, so what it does at SQLite's start and to SQLite's own
//! counter is tested in a binary of its own: the unit tests share one
//! process and one counter.

use std::sync::Arc;
use std::time::{Duration, Instant};

use torchsnap_storage::{DatabaseLimits, GuestDatabase, SqlStorage, StatementBounds};

fn bounds() -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + Duration::from_secs(10),
        max_result_bytes: 16 * 1024 * 1024,
        max_value_bytes: 16 * 1024 * 1024,
        abort: None,
    }
}

fn open_gadget_database(dir: &tempfile::TempDir) -> Result<GuestDatabase, String> {
    GuestDatabase::open(
        &dir.path().join("gadget.sqlite3"),
        vec!["CREATE TABLE items (name TEXT);".to_owned()],
        bounds(),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .map_err(|error| error.to_string())
}

fn sqlite_memory_used() -> i64 {
    // SAFETY: reads SQLite's own counter.
    unsafe { rusqlite::ffi::sqlite3_memory_used() }
}

/// Set in the child process of
/// [`a_gadget_database_does_not_open_when_sqlite_started_without_its_bound`].
const CHILD: &str = "TORCHSNAP_SQL_MEMORY_CHILD";

/// SQLite takes an allocator only before it starts. When something opened
/// SQLite first, a gadget database must not open without its bound, while
/// the host's own stores still open.
#[test]
fn a_gadget_database_does_not_open_when_sqlite_started_without_its_bound() {
    if std::env::var_os(CHILD).is_some() {
        let dir = tempfile::tempdir().expect("create temp dir");
        rusqlite::Connection::open(dir.path().join("first.sqlite3"))
            .expect("SQLite starts without the bound");

        let refused = open_gadget_database(&dir)
            .map(|_| ())
            .expect_err("the gadget database refuses to open");
        assert!(
            refused.contains("the SQLite memory bound could not be installed"),
            "{refused}"
        );
        SqlStorage::open(
            dir.path().join("host.sqlite3"),
            &["CREATE TABLE notes (body TEXT);"],
        )
        .expect("a host store opens");
        return;
    }

    // A process of its own, where nothing has started SQLite yet.
    let status = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "a_gadget_database_does_not_open_when_sqlite_started_without_its_bound",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .status()
        .expect("the child runs");
    assert!(status.success(), "the child failed: {status}");
}

/// What a gadget database allocates goes back when it closes: the header
/// in front of each block is freed with it, and SQLite's counter reads as
/// before.
#[test]
fn closing_a_gadget_database_gives_back_all_its_memory() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let dir = tempfile::tempdir().expect("create temp dir");
    // A first database starts SQLite and its process-wide structures.
    drop(open_gadget_database(&dir).expect("open"));
    let before = sqlite_memory_used();

    let database = open_gadget_database(&dir).expect("open");
    database
        .execute(
            "INSERT INTO items VALUES (hex(randomblob(100000)))".to_owned(),
            vec![],
            bounds(),
        )
        .expect("insert");
    database
        .query("SELECT name FROM items".to_owned(), vec![], bounds())
        .expect("query");
    drop(database);

    assert_eq!(sqlite_memory_used(), before);
}
