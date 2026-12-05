// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// What a gadget's SQL may use
//
// A gadget's connection gets the host's confinement (no attach, no
// process-wide pragma, defensive mode) and, on top, allowlists that fail
// closed: a pragma that is not listed here is refused for reading and
// setting. A pragma can change how much memory or time a connection
// takes from statement to statement (`temp_store`, `cache_size`,
// `mmap_size`) or undo a bound (`case_sensitive_like`), and SQLite adds
// pragmas from version to version.
// =========================================================

use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

/// Settings a gadget may read and change. Each changes only the gadget's
/// own connection or database file, and none of them takes memory or time.
const SETTABLE_PRAGMAS: &[&str] = &[
    "user_version",
    "application_id",
    "foreign_keys",
    "defer_foreign_keys",
    "recursive_triggers",
    "query_only",
];

/// Pragmas that read the schema; their argument names the table or index
/// to look at.
const SCHEMA_PRAGMAS: &[&str] = &[
    "table_info",
    "table_xinfo",
    "table_list",
    "index_list",
    "index_info",
    "index_xinfo",
    "foreign_key_list",
    "foreign_key_check",
];

/// Settings a gadget may read but not change: the host sets them, and an
/// argument would change them.
const READ_ONLY_PRAGMAS: &[&str] = &[
    "journal_mode",
    "synchronous",
    "busy_timeout",
    "cache_size",
    "temp_store",
    "page_size",
    "page_count",
    "freelist_count",
    "auto_vacuum",
    "encoding",
    "schema_version",
    "data_version",
    "collation_list",
];

fn listed(list: &[&str], name: &str) -> bool {
    list.iter().any(|listed| listed.eq_ignore_ascii_case(name))
}

/// Whether a gadget may run `PRAGMA name` with `value` (`None` reads it).
fn pragma_allowed(name: &str, value: Option<&str>) -> bool {
    if listed(SETTABLE_PRAGMAS, name) || listed(SCHEMA_PRAGMAS, name) {
        return true;
    }
    // The host runs every gadget database in WAL mode; a migration that
    // asks for it again changes nothing and keeps working.
    if name.eq_ignore_ascii_case("journal_mode")
        && value.is_some_and(|value| value.eq_ignore_ascii_case("wal"))
    {
        return true;
    }
    listed(READ_ONLY_PRAGMAS, name) && value.is_none()
}

/// The authorizer of a gadget's connection: the host's confinement first,
/// then the allowlists.
pub(super) fn authorize_guest(ctx: AuthContext<'_>) -> Authorization {
    if super::super::sql_storage::authorize(ctx) == Authorization::Deny {
        return Authorization::Deny;
    }
    match ctx.action {
        AuthAction::Pragma {
            pragma_name,
            pragma_value,
        } if !pragma_allowed(pragma_name, pragma_value) => Authorization::Deny,
        _ => Authorization::Allow,
    }
}
