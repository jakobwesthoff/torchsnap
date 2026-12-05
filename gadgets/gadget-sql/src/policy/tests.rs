// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::Connection;

use super::{decided_lists, undecided_functions};

/// The SQLite of the gadgets workspace, which the SDK's fake runs; core's
/// tests check the host's.
#[test]
fn every_sqlite_function_is_allowed_or_denied_for_gadgets() {
    let conn = Connection::open_in_memory().expect("an in-memory database opens");
    let listed: i64 = conn
        .query_row(
            "SELECT count(DISTINCT name) FROM pragma_function_list",
            [],
            |row| row.get(0),
        )
        .expect("SQLite lists its functions");

    let undecided = undecided_functions(&conn).expect("SQLite lists its functions");

    assert!(listed > 100, "{listed} functions");
    assert!(
        undecided.is_empty(),
        "allow or deny these in `policy.rs`: {undecided:?}"
    );
}

#[test]
fn decided_lists_counts_the_lists_that_name_a_function() {
    assert_eq!(decided_lists("lower"), 1);
    assert_eq!(decided_lists("UNHEX"), 1);
    assert_eq!(decided_lists("sqlite_future"), 0);
}
