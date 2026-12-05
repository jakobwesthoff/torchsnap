// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::ffi;
use rusqlite::limits::Limit;

use super::{MIGRATION_SIZE_LIMITS, STATEMENT_SIZE_LIMITS, value_limits};

/// The limits as SQLite's codes, since `Limit` has no equality.
fn codes(limits: &[(Limit, i32)]) -> Vec<(i32, i32)> {
    limits
        .iter()
        .map(|&(limit, value)| (limit as i32, value))
        .collect()
}

#[test]
fn a_statement_and_a_migration_hold_values_columns_and_arguments() {
    assert_eq!(
        codes(&value_limits(16 * 1024 * 1024)),
        [
            (ffi::SQLITE_LIMIT_LENGTH, 16 * 1024 * 1024),
            (ffi::SQLITE_LIMIT_COLUMN, 2_000),
            (ffi::SQLITE_LIMIT_FUNCTION_ARG, 127),
        ]
    );
}

#[test]
fn a_value_limit_past_what_sqlite_takes_is_its_largest() {
    assert_eq!(
        codes(&value_limits(usize::MAX))[0],
        (ffi::SQLITE_LIMIT_LENGTH, i32::MAX)
    );
}

#[test]
fn a_call_s_statement_holds_its_instructions_and_its_sql_length() {
    assert_eq!(
        codes(&STATEMENT_SIZE_LIMITS),
        [
            (ffi::SQLITE_LIMIT_VDBE_OP, 16_384),
            (ffi::SQLITE_LIMIT_SQL_LENGTH, 1024 * 1024),
        ]
    );
}

#[test]
fn a_migration_s_statement_holds_its_instructions_and_its_sql_length() {
    assert_eq!(
        codes(&MIGRATION_SIZE_LIMITS),
        [
            (ffi::SQLITE_LIMIT_VDBE_OP, 32_768),
            (ffi::SQLITE_LIMIT_SQL_LENGTH, 32 * 1024 * 1024),
        ]
    );
}
