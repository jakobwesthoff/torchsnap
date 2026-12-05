// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The limits SQLite keeps on a gadget's connection and statements.

use rusqlite::limits::Limit;

/// The most columns one statement of a gadget may have. A row's size is
/// checked column by column, so this keeps that check short.
pub const MAX_GUEST_COLUMNS: i32 = torchsnap_gadget_ui::limits::SQL_COLUMNS as i32;

/// The most arguments one function call of a gadget may take. A call is one
/// instruction that nothing interrupts, and a variadic JSON call walks its
/// document once per path argument. SQLite's own default until 3.48.
pub const MAX_GUEST_FUNCTION_ARGS: i32 = 127;

/// The most instructions one statement of a gadget may compile to. A
/// statement without a loop is never looked at by the progress handler, so
/// this is what keeps its work finite when its caller gave it up. SQLite
/// refuses a program when the next doubling of its room for instructions
/// would pass the limit, and that room starts at what its first allocation
/// holds, so the largest program that compiles depends on SQLite's
/// allocator and the limit is its upper bound. On Apple Silicon it is
/// 16 382 instructions on the host and 16 384 in the SDK's fake.
pub const MAX_GUEST_INSTRUCTIONS: i32 = 16_384;

/// The longest SQL text of one statement of a gadget.
pub const MAX_GUEST_SQL_BYTES: i32 = 1024 * 1024;

/// How deeply the trigger programs of one statement, and the actions of
/// foreign keys, may fire each other. Each program that has fired another
/// keeps its registers until that one returns, and each has an instruction
/// limit of its own.
pub const TRIGGER_DEPTH: i32 = 16;

/// What a gadget reads when SQLite ran out of memory although the gadget's
/// budget did not refuse anything.
pub const TOO_LARGE: &str = "the statement compiles to more than 16 384 instructions \
                         or needs more memory than SQLite could get";

/// The limits on what one statement of a gadget may hold, a migration's
/// as well: the longest value (`max_value_bytes`), the columns and the
/// arguments of one function call.
pub fn value_limits(max_value_bytes: usize) -> [(Limit, i32); 3] {
    [
        (
            Limit::SQLITE_LIMIT_LENGTH,
            i32::try_from(max_value_bytes).unwrap_or(i32::MAX),
        ),
        (Limit::SQLITE_LIMIT_COLUMN, MAX_GUEST_COLUMNS),
        (Limit::SQLITE_LIMIT_FUNCTION_ARG, MAX_GUEST_FUNCTION_ARGS),
    ]
}

/// The limits on the size of one statement a call sends.
pub const STATEMENT_SIZE_LIMITS: [(Limit, i32); 2] = [
    (Limit::SQLITE_LIMIT_VDBE_OP, MAX_GUEST_INSTRUCTIONS),
    (Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_GUEST_SQL_BYTES),
];

/// The most instructions one statement of a gadget's migration may compile
/// to. A migration that seeds a table compiles larger than a call's
/// statement: two instructions a row of a `VALUES` list. SQLite checks the
/// limit as for a call's statement (`MAX_GUEST_INSTRUCTIONS`); on Apple
/// Silicon the largest program that compiles has 32 766 instructions on the
/// host and 32 768 in the SDK's fake.
pub const MAX_MIGRATION_INSTRUCTIONS: i32 = 32_768;

/// The longest SQL text of one statement of a gadget's migration, with the
/// comments and whitespace before it: the largest migration file the host
/// reads (`MAX_ASSET_BYTES` in `torchsnap-core`). A migration file runs
/// with a NUL at its end, so SQLite counts the length per statement.
pub const MAX_MIGRATION_SQL_BYTES: i32 = 32 * 1024 * 1024;

/// The limits on the size of one statement of a gadget's migration.
pub const MIGRATION_SIZE_LIMITS: [(Limit, i32); 2] = [
    (Limit::SQLITE_LIMIT_VDBE_OP, MAX_MIGRATION_INSTRUCTIONS),
    (Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_MIGRATION_SQL_BYTES),
];

/// What a gadget reads when a statement of its migration ran out of
/// SQLite's memory, which a program past the instruction limit does too.
pub const MIGRATION_TOO_LARGE: &str = "the migration statement compiles to more than 32 768 \
                                       instructions or needs more memory than SQLite could get";

/// Marks the failure of a migration statement that ran out of SQLite's
/// memory, so the host does not name a call's limit for it.
#[derive(Debug)]
pub struct MigrationTooLarge;

impl std::fmt::Display for MigrationTooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(MIGRATION_TOO_LARGE)
    }
}

impl std::error::Error for MigrationTooLarge {}

#[cfg(test)]
mod tests;
