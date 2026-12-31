// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// What a gadget's SQL may use
//
// A gadget's connection gets the host's confinement (no attach, no
// process-wide pragma, defensive mode) and, on top, allowlists that fail
// closed: a pragma or function that is not listed here is refused. A
// pragma can change how much memory or time a connection takes from
// statement to statement (`temp_store`, `cache_size`, `mmap_size`).
// `case_sensitive_like` registers SQLite's own `like` on the connection
// again, and when that registration fails (a statement of the connection
// still runs, or memory runs out) SQLite sets its flags on the built-in
// `like` that every connection of the process shares, the host's stores
// and other gadgets included. A function
// call is one instruction of SQLite's virtual machine, which nothing
// interrupts. Most functions listed take time that grows no faster than
// their arguments. The ones whose time grows with the product of
// their arguments' sizes are listed too: a statement given up in one of
// their calls keeps its worker thread until the call returns, which costs
// that gadget a core and nothing else. SQLite adds
// pragmas and functions from version to version; a test fails for a
// function that is in neither list.
// =========================================================

use anyhow::Context as _;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::{Connection, ffi};

use crate::blob::RESERVED_PREFIX;

/// Settings a gadget may read and change. Each changes only the gadget's
/// own connection or database file, and none of them takes memory or time.
const SETTABLE_PRAGMAS: &[&str] = &[
    "user_version",
    "application_id",
    "foreign_keys",
    "defer_foreign_keys",
    "query_only",
    // A trigger that fires itself stays under the depth of triggers
    // (`limits::MAX_TRIGGER_DEPTH`), and SQLite looks at the interrupt each
    // time it enters a trigger program.
    "recursive_triggers",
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
    // `ALTER TABLE ... ADD COLUMN` checks the rows against a new column
    // with a CHECK constraint, a generated NOT NULL column or any column of
    // a STRICT table in a nested query of `pragma_quick_check` of that
    // table, which asks this authorizer. With no value, or a number of
    // errors as its value, it checks the whole database, FTS5 and R*Tree
    // indexes included. `integrity_check` checks each index against its
    // table as well. The time of either is in proportion to the gadget's
    // own database, and SQLite looks at the progress handler on each B-tree
    // page it checks and in the loops of the index check, so the
    // statement's deadline stops them.
    if name.eq_ignore_ascii_case("quick_check") || name.eq_ignore_ascii_case("integrity_check") {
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

// =========================================================
// Functions
//
// Each entry was read in SQLite 3.53.2 at its largest number of
// arguments. "Linear" means the time grows with the total length of the
// arguments, which `SQLITE_LIMIT_LENGTH` and `SQLITE_LIMIT_FUNCTION_ARG`
// bound; what a call allocates counts against the gadget's memory budget.
// =========================================================

/// Functions a gadget may call.
const ALLOWED_FUNCTIONS: &[&str] = &[
    // Scalar functions over one or a few values: linear.
    "abs",
    "char",
    "coalesce",
    "concat",
    "concat_ws",
    "format",
    "hex",
    "if",
    "ifnull",
    "iif",
    "length",
    "likelihood",
    "likely",
    "lower",
    "max",
    "min",
    "nullif",
    "octet_length",
    "printf",
    "quote",
    "random",
    "randomblob",
    "round",
    "sign",
    "soundex",
    "substr",
    "substring",
    "subtype",
    "typeof",
    "unicode",
    "unistr",
    "unistr_quote",
    "unlikely",
    "upper",
    "zeroblob",
    // In time that grows with the product of their arguments' lengths: the
    // needle times the haystack, the trimmed text times the set of
    // characters, the pattern times the value. SQLite searches an index for
    // a pattern's prefix only with its own `like` and `glob`.
    "instr",
    "ltrim",
    "replace",
    "rtrim",
    "trim",
    "glob",
    "like",
    // R*Tree's check of a whole index, in time in proportion to the index.
    // It reads the index through statements of its own, which the
    // progress handler sees, so the statement's deadline stops it.
    "rtreecheck",
    // The connection's own counters and SQLite's version: constant.
    "changes",
    "last_insert_rowid",
    "total_changes",
    "sqlite_source_id",
    "sqlite_version",
    // Aggregates: one step per row, each linear in its row.
    "avg",
    "count",
    "group_concat",
    "string_agg",
    "sum",
    "total",
    // Window functions: one step per row.
    "cume_dist",
    "dense_rank",
    "first_value",
    "lag",
    "last_value",
    "lead",
    "nth_value",
    "ntile",
    "percent_rank",
    "rank",
    "row_number",
    // Date and time: linear in the format and modifiers.
    "current_date",
    "current_time",
    "current_timestamp",
    "date",
    "datetime",
    "julianday",
    "strftime",
    "time",
    "timediff",
    "unixepoch",
    // JSON: parsing, building and one walk per path, each linear.
    "->",
    "->>",
    "json",
    "jsonb",
    "json_array",
    "jsonb_array",
    "json_array_insert",
    "jsonb_array_insert",
    "json_array_length",
    "json_error_position",
    "json_extract",
    "jsonb_extract",
    "json_group_array",
    "jsonb_group_array",
    "json_group_object",
    "jsonb_group_object",
    "json_insert",
    "jsonb_insert",
    "json_object",
    "jsonb_object",
    "json_quote",
    "json_remove",
    "jsonb_remove",
    "json_replace",
    "jsonb_replace",
    "json_set",
    "jsonb_set",
    "json_type",
    "json_valid",
    // JSON and hex in time that grows with the product of their arguments'
    // sizes: `json_patch` searches the target object once per key of the
    // patch, `json_pretty` repeats its indent once per level of every line,
    // `unhex` searches its second argument once per character of the
    // first.
    "json_patch",
    "jsonb_patch",
    "json_pretty",
    "unhex",
    // Full-text search: the MATCH operator, the functions that score or
    // mark one row's text, and FTS3's `optimize`, which merges the index in
    // time proportional to the gadget's own database, as the FTS
    // `'optimize'`, `'rebuild'` and `'integrity-check'` commands do, which
    // reach SQLite as plain inserts.
    "match",
    "optimize",
    "snippet",
    "offsets",
    "matchinfo",
    "bm25",
    "highlight",
    "fts5",
    "fts5_source_id",
    "fts5_locale",
    "fts5_get_locale",
    "fts5_insttoken",
    // SQLite's own functions for rewriting the schema in `ALTER TABLE`,
    // `sqlite_fail` among them, with which `ALTER TABLE` checks the
    // existing rows when it adds a constraint or sets NOT NULL. SQLite asks
    // for them while it runs a gadget's `ALTER TABLE` and calls its own
    // there; anywhere else the gadget's connection replaces them by
    // functions that refuse (`overrides.rs`), and a gadget's SQL may not
    // name them (`statement.rs`). They do not show in
    // `pragma_function_list`.
    "sqlite_rename_table",
    "sqlite_rename_test",
    "sqlite_rename_quotefix",
    "sqlite_rename_column",
    "sqlite_drop_column",
    "sqlite_drop_constraint",
    "sqlite_fail",
    "sqlite_add_constraint",
    "sqlite_find_constraint",
];

/// Functions a gadget may not call, and why. The authorizer refuses every
/// function that is not allowed; this list lets [`undecided_functions`]
/// tell a function refused on purpose from one nobody has looked at.
const DENIED_FUNCTIONS: &[(&str, &str)] = &[
    (
        "rtreedepth",
        "reads R*Tree internals, which a gadget has no use for",
    ),
    (
        "rtreenode",
        "reads R*Tree internals, which a gadget has no use for",
    ),
    ("fts3_tokenizer", "reads or registers tokenizers by pointer"),
    ("load_extension", "loads native code"),
    (
        "sqlite_log",
        "writes to SQLite's log, which the whole process shares",
    ),
    ("sqlite_compileoption_get", "reports how SQLite was built"),
    ("sqlite_compileoption_used", "reports how SQLite was built"),
];

/// Whether a gadget may call `function`.
pub fn function_allowed(function: &str) -> bool {
    listed(ALLOWED_FUNCTIONS, function)
}

/// How many of the two lists name `function`.
fn decided_lists(function: &str) -> usize {
    usize::from(listed(ALLOWED_FUNCTIONS, function))
        + usize::from(
            DENIED_FUNCTIONS
                .iter()
                .any(|(denied, _)| denied.eq_ignore_ascii_case(function)),
        )
}

/// The functions `conn` lists in `pragma_function_list` that neither list
/// names, or that both name. The tests of each workspace call it on their
/// own SQLite, so a function a new SQLite adds fails the test where it
/// lands.
pub fn undecided_functions(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT DISTINCT name FROM pragma_function_list")?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(names
        .into_iter()
        .filter(|name| decided_lists(name) != 1)
        .collect())
}

/// The `dbstat` module walks every page of the database in one instruction
/// when it sums a table up.
fn is_dbstat(name: &str) -> bool {
    name.eq_ignore_ascii_case("dbstat")
}

/// Whether an action creates, drops or alters a table, an index, a view, a
/// trigger or a virtual table, in main or in temp.
fn changes_the_schema(action: &AuthAction<'_>) -> bool {
    matches!(
        action,
        AuthAction::CreateIndex { .. }
            | AuthAction::CreateTable { .. }
            | AuthAction::CreateTempIndex { .. }
            | AuthAction::CreateTempTable { .. }
            | AuthAction::CreateTempTrigger { .. }
            | AuthAction::CreateTempView { .. }
            | AuthAction::CreateTrigger { .. }
            | AuthAction::CreateView { .. }
            | AuthAction::CreateVtable { .. }
            | AuthAction::DropIndex { .. }
            | AuthAction::DropTable { .. }
            | AuthAction::DropTempIndex { .. }
            | AuthAction::DropTempTable { .. }
            | AuthAction::DropTempTrigger { .. }
            | AuthAction::DropTempView { .. }
            | AuthAction::DropTrigger { .. }
            | AuthAction::DropView { .. }
            | AuthAction::DropVtable { .. }
            | AuthAction::AlterTable { .. }
    )
}

// =========================================================
// The host's blob tables
//
// `blob.rs` keeps a gadget's blobs in tables of the gadget's own database,
// so that they commit with the gadget's rows. Names that start with their
// prefix are reserved: the gadget's SQL may read them in `sqlite_schema`
// and nothing else. `ANALYZE` and `REINDEX` stay allowed, as refusing them
// for these tables would break both for the whole database.
// =========================================================

fn is_reserved(name: &str) -> bool {
    name.as_bytes()
        .get(..RESERVED_PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(RESERVED_PREFIX.as_bytes()))
}

/// Whether an action names a reserved table, index, view or trigger.
fn names_reserved(action: &AuthAction<'_>) -> bool {
    match *action {
        AuthAction::CreateTable { table_name }
        | AuthAction::CreateTempTable { table_name }
        | AuthAction::DropTable { table_name }
        | AuthAction::DropTempTable { table_name }
        | AuthAction::CreateVtable { table_name, .. }
        | AuthAction::DropVtable { table_name, .. }
        | AuthAction::AlterTable { table_name, .. }
        | AuthAction::Read { table_name, .. }
        | AuthAction::Insert { table_name }
        | AuthAction::Update { table_name, .. }
        | AuthAction::Delete { table_name } => is_reserved(table_name),
        AuthAction::CreateIndex {
            index_name: name,
            table_name,
        }
        | AuthAction::CreateTempIndex {
            index_name: name,
            table_name,
        }
        | AuthAction::DropIndex {
            index_name: name,
            table_name,
        }
        | AuthAction::DropTempIndex {
            index_name: name,
            table_name,
        }
        | AuthAction::CreateTrigger {
            trigger_name: name,
            table_name,
        }
        | AuthAction::CreateTempTrigger {
            trigger_name: name,
            table_name,
        }
        | AuthAction::DropTrigger {
            trigger_name: name,
            table_name,
        }
        | AuthAction::DropTempTrigger {
            trigger_name: name,
            table_name,
        } => is_reserved(name) || is_reserved(table_name),
        AuthAction::CreateView { view_name }
        | AuthAction::CreateTempView { view_name }
        | AuthAction::DropView { view_name }
        | AuthAction::DropTempView { view_name } => is_reserved(view_name),
        _ => false,
    }
}

/// The authorizer of a gadget's connection: the reserved names are refused,
/// and everything else follows the gadget's rules.
pub fn authorize_guest(ctx: AuthContext<'_>) -> Authorization {
    if names_reserved(&ctx.action) {
        return Authorization::Deny;
    }
    authorize_by_rules(ctx)
}

/// The authorizer of the host's blob SQL on a gadget's connection: the
/// gadget's rules, with the reserved names open to the statement itself and
/// to the host's own trigger. A gadget can point a foreign key at a blob
/// table and put a trigger of its own behind it, which then runs as part of
/// the host's statement and may do no more than in a call of the gadget,
/// with one difference: SQLite names no trigger for some reads, so it can
/// read the gadget's own blobs. It cannot write them.
pub fn authorize_private(ctx: AuthContext<'_>) -> Authorization {
    let hosts_own = matches!(ctx.accessor, None | Some(crate::blob::DELETE_TRIGGER));
    if names_reserved(&ctx.action) && !hosts_own {
        return Authorization::Deny;
    }
    authorize_by_rules(ctx)
}

/// Runs `work`, the host's blob SQL, under [`authorize_private`] and puts
/// the gadget's authorizer back afterwards, also when `work` failed. A
/// gadget reads `last_insert_rowid` after its own insert, so that goes back
/// as well.
pub fn with_private_tables<T>(
    conn: &mut Connection,
    work: impl FnOnce(&Connection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let last_insert_rowid = conn.last_insert_rowid();
    // Replaced, never removed, for the reason `size::as_host` gives.
    conn.authorizer(Some(authorize_private))
        .context("open the blob tables to the host")?;
    let worked = work(conn);
    // SAFETY: the handle is `conn`'s, which is borrowed here, so no other
    // thread uses the connection.
    unsafe { ffi::sqlite3_set_last_insert_rowid(conn.handle(), last_insert_rowid) };
    conn.authorizer(Some(authorize_guest))
        .context("install the gadget's SQL allowlists again")?;
    worked
}

/// The host's confinement first, then the allowlists.
fn authorize_by_rules(ctx: AuthContext<'_>) -> Authorization {
    if crate::confine::authorize(ctx) == Authorization::Deny {
        return Authorization::Deny;
    }
    if changes_the_schema(&ctx.action) {
        crate::internal_index::note_schema_change();
    }
    let allowed = match ctx.action {
        AuthAction::Pragma {
            pragma_name,
            pragma_value,
        } => pragma_allowed(pragma_name, pragma_value),
        AuthAction::Function { function_name } => function_allowed(function_name),
        AuthAction::Read { table_name, .. } => !is_dbstat(table_name),
        AuthAction::CreateVtable {
            table_name,
            module_name,
        } => {
            crate::internal_index::record_virtual_table(ctx.database_name, table_name);
            !is_dbstat(module_name)
        }
        // The authorizer cannot ask the schema whether the table is an
        // internal table of a full-text table; the host asks once the
        // statement is prepared (`internal_index.rs`).
        AuthAction::CreateIndex {
            index_name,
            table_name,
        } => {
            crate::internal_index::record(ctx.database_name, index_name, table_name, false);
            true
        }
        AuthAction::CreateTempIndex {
            index_name,
            table_name,
        } => {
            crate::internal_index::record(None, index_name, table_name, true);
            true
        }
        _ => true,
    };
    if allowed {
        Authorization::Allow
    } else {
        Authorization::Deny
    }
}

/// The authorizer of the host's VACUUM of a gadget's database (`vacuum.rs`):
/// the gadget's rules, with an attach of the empty name allowed, which is
/// the transient database SQLite copies the database into, and with the
/// reserved names, as the copy takes the blob tables along.
pub fn authorize_vacuum(ctx: AuthContext<'_>) -> Authorization {
    if matches!(ctx.action, AuthAction::Attach { filename } if filename.is_empty()) {
        return Authorization::Allow;
    }
    authorize_by_rules(ctx)
}

/// The authorizer of a gadget's migration files: the gadget's, without
/// `BEGIN`, `COMMIT`, `END` and `ROLLBACK`. The host begins and commits the
/// transaction the pending migrations run in (`migrate.rs`), and a
/// savepoint nests inside it. rusqlite names no operation for `COMMIT` and
/// `END`, so every operation is refused.
pub fn authorize_migration(ctx: AuthContext<'_>) -> Authorization {
    if matches!(ctx.action, AuthAction::Transaction { .. }) {
        return Authorization::Deny;
    }
    authorize_guest(ctx)
}

#[cfg(test)]
mod tests;
