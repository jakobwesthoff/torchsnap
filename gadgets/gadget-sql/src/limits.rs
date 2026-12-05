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
/// this is what keeps its work finite when its caller gave it up.
pub const MAX_GUEST_INSTRUCTIONS: i32 = 25_000;

/// The longest SQL text of one statement of a gadget.
pub const MAX_GUEST_SQL_BYTES: i32 = 1024 * 1024;

/// How deeply the trigger programs of one statement, and the actions of
/// foreign keys, may fire each other. Each program that has fired another
/// keeps its registers until that one returns, and each has an instruction
/// limit of its own.
pub const TRIGGER_DEPTH: i32 = 16;

/// What a gadget reads when SQLite ran out of memory although the gadget's
/// budget did not refuse anything.
pub const TOO_LARGE: &str = "the statement compiles to more than 25 000 instructions \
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

/// The limits on the size of one statement a call sends. Migrations do not
/// get them: a migration that seeds a table may compile larger than any
/// statement a call sends.
pub const STATEMENT_SIZE_LIMITS: [(Limit, i32); 2] = [
    (Limit::SQLITE_LIMIT_VDBE_OP, MAX_GUEST_INSTRUCTIONS),
    (Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_GUEST_SQL_BYTES),
];

#[cfg(test)]
mod tests;
