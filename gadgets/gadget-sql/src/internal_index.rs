// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Indexes on a full-text table's internal tables
//
// FTS5 and FTS4 keep a full-text table's data in tables of their own, named
// after it: `<table>_data`, `_idx`, `_docsize`, `_content` and `_config`
// for FTS5, `_content`, `_segments`, `_segdir`, `_docsize` and `_stat` for
// FTS4. An FTS5 `'rebuild'` over an expression index on one of them
// recurses without end and overflows the stack of the thread that runs it,
// which aborts the process; a 256 MiB stack overflows as a small one does.
// Nothing in SQLite stops a gadget from indexing one.
//
// The authorizer sees the table of each `CREATE INDEX` that SQLite reads
// from the text, and cannot ask the schema, which it may not use. It
// records the index, and `refuse_recorded` asks the schema once the
// statement is prepared and before it runs.
//
// Some orders of the same objects cannot be built: SQLite refuses to create
// a full-text table over a table that already has the name of one of its
// internal tables (FTS4's `_stat` excepted, which the host asks for when it
// sees the `CREATE VIRTUAL TABLE`), and to rename one onto the names of
// tables that exist (`tests.rs` shows each). A rename can still make a table
// of a full-text table's new name one of its internal tables, when the
// table has none of that name of its own: FTS3 has no `_stat`. So the host
// does not rely on listing the routes. After a statement that changed the
// schema, which the authorizer notes, `refuse_schema_after` reads the whole
// schema for an index or a trigger on an internal table.
// =========================================================

use std::cell::RefCell;

use rusqlite::{Connection, OptionalExtension as _};

/// The internal tables of the full-text tables, by what follows the name.
const SUFFIXES: [&str; 8] = [
    "data", "idx", "docsize", "content", "config", "segments", "segdir", "stat",
];

/// The indexes one statement may create, as far as this records. A VACUUM
/// creates every index of the database again, and no gadget statement
/// creates more than a few.
const MAX_RECORDED: usize = 64;

/// What SQLite read in a statement that matters here.
enum Created {
    /// A `CREATE INDEX`. `database` is `main`, `temp`, or `None` for a
    /// temporary index, whose table is in whichever schema has it.
    Index {
        database: Option<String>,
        index: String,
        table: String,
    },
    /// A `CREATE VIRTUAL TABLE`, whose internal tables are made when the
    /// statement runs, or taken over when a table of the name exists.
    VirtualTable { database: String, name: String },
}

thread_local! {
    /// Whether the authorizer saw a statement change the schema since
    /// `forget_recorded`.
    static SCHEMA_CHANGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };

    /// What the authorizer saw while the running thread prepared a
    /// statement. The authorizer runs on the thread that prepares.
    static CREATED: RefCell<Vec<Created>> = const { RefCell::new(Vec::new()) };
}

/// Called by the gadget's authorizer for a `CREATE INDEX` action.
pub(crate) fn record(database: Option<&str>, index: &str, table: &str, temporary: bool) {
    push(Created::Index {
        database: (!temporary).then(|| database.unwrap_or("main").to_owned()),
        index: index.to_owned(),
        table: table.to_owned(),
    });
}

/// Called by the gadget's authorizer for a `CREATE VIRTUAL TABLE` action.
pub(crate) fn record_virtual_table(database: Option<&str>, name: &str) {
    push(Created::VirtualTable {
        database: database.unwrap_or("main").to_owned(),
        name: name.to_owned(),
    });
}

fn push(created: Created) {
    CREATED.with_borrow_mut(|all| {
        if all.len() < MAX_RECORDED {
            all.push(created);
        }
    });
}

/// Called by the gadget's authorizer for an action that changes the schema.
pub(crate) fn note_schema_change() {
    SCHEMA_CHANGED.set(true);
}

/// Drops what was recorded, before a statement is prepared.
pub fn forget_recorded() {
    CREATED.with_borrow_mut(Vec::clear);
    SCHEMA_CHANGED.set(false);
}

/// After a statement ran: when it changed the schema, the first index or
/// trigger that now sits on an internal table of a virtual table, whichever
/// way it got there (`schema_index_on_internal_table`). A full-text table's
/// rename makes the tables of the new name its internal tables, indexed or
/// not; the host cannot list every route, so it looks at the result.
pub fn refuse_schema_after(conn: &Connection) -> rusqlite::Result<Option<InternalIndex>> {
    if !SCHEMA_CHANGED.replace(false) {
        return Ok(None);
    }
    schema_index_on_internal_table(conn)
}

/// An index, or a trigger, on an internal table of a full-text table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InternalIndex {
    /// `index` or `trigger`.
    pub kind: &'static str,
    /// The name of the index or the trigger.
    pub index: String,
    pub table: String,
    pub virtual_table: String,
}

impl std::fmt::Display for InternalIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the {} {} on {} is not allowed: indexes on the internal tables of the \
             full-text table {} are not allowed",
            self.kind, self.index, self.table, self.virtual_table
        )
    }
}

impl std::error::Error for InternalIndex {}

/// The first index that the statements prepared since `forget_recorded`
/// create on an internal table of a full-text table.
pub fn refuse_recorded(conn: &Connection) -> rusqlite::Result<Option<InternalIndex>> {
    let all = CREATED.with_borrow_mut(std::mem::take);
    for created in all {
        match created {
            Created::Index {
                database,
                index,
                table,
            } => {
                let owner = match database.as_deref() {
                    Some(database) => owner(conn, database, &table)?,
                    // A temporary index sits on a table of the temp schema,
                    // or else of main.
                    None => match owner(conn, "temp", &table)? {
                        Some(owner) => Some(owner),
                        None => owner(conn, "main", &table)?,
                    },
                };
                if let Some(virtual_table) = owner {
                    return Ok(Some(InternalIndex {
                        kind: "index",
                        index,
                        table,
                        virtual_table,
                    }));
                }
            }
            Created::VirtualTable { database, name } => {
                if let Some(found) =
                    index_on_a_table_named_like_an_internal_one(conn, &database, &name)?
                {
                    return Ok(Some(found));
                }
            }
        }
    }
    Ok(None)
}

/// An index of `schema` on a table that has the name of an internal table
/// of the virtual table `name`, which a module that makes its internal tables
/// with `IF NOT EXISTS` takes over: FTS4's `_stat` is one.
fn index_on_a_table_named_like_an_internal_one(
    conn: &Connection,
    schema: &str,
    name: &str,
) -> rusqlite::Result<Option<InternalIndex>> {
    let master = master_of(schema);
    for suffix in SUFFIXES {
        let table = format!("{name}_{suffix}");
        let index: Option<String> = conn
            .query_row(
                &format!(
                    "SELECT name FROM {master} WHERE type = 'index' AND sql IS NOT NULL \
                     AND tbl_name = ?1 COLLATE NOCASE LIMIT 1"
                ),
                [&table],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(index) = index {
            return Ok(Some(InternalIndex {
                kind: "index",
                index,
                table,
                virtual_table: name.to_owned(),
            }));
        }
    }
    Ok(None)
}

/// The schema table of `schema`. Only the two schemas a gadget has: an
/// attached one is refused.
fn master_of(schema: &str) -> &'static str {
    match schema {
        "temp" => "temp.sqlite_master",
        _ => "main.sqlite_master",
    }
}

/// The first index or trigger of the schemas of `conn` that sits on an
/// internal table of a full-text table. The host reads it right after it
/// opens a gadget's database, before the gadget's rules are on the
/// connection, since an older host let a gadget create one, and after a
/// statement that changed the schema. A temporary trigger can sit on a table
/// of main.
pub fn schema_index_on_internal_table(
    conn: &Connection,
) -> rusqlite::Result<Option<InternalIndex>> {
    for schema in ["main", "temp"] {
        let mut statement = conn.prepare(&format!(
            "SELECT type, name, tbl_name FROM {} WHERE type IN ('index', 'trigger') \
             AND sql IS NOT NULL",
            master_of(schema)
        ))?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let kind: String = row.get(0)?;
            let index: String = row.get(1)?;
            let table: String = row.get(2)?;
            let virtual_table = match owner(conn, schema, &table)? {
                Some(owner) => Some(owner),
                None if schema == "temp" => owner(conn, "main", &table)?,
                None => None,
            };
            if let Some(virtual_table) = virtual_table {
                return Ok(Some(InternalIndex {
                    kind: if kind == "trigger" {
                        "trigger"
                    } else {
                        "index"
                    },
                    index,
                    table,
                    virtual_table,
                }));
            }
        }
    }
    Ok(None)
}

/// The virtual table of `schema` that `table` is an internal table of: one
/// named like `table` without a suffix of `SUFFIXES`.
fn owner(conn: &Connection, schema: &str, table: &str) -> rusqlite::Result<Option<String>> {
    let master = master_of(schema);
    let bytes = table.as_bytes();
    for suffix in SUFFIXES {
        let Some(at) = table.len().checked_sub(suffix.len() + 1) else {
            continue;
        };
        if at == 0 || bytes[at] != b'_' || !bytes[at + 1..].eq_ignore_ascii_case(suffix.as_bytes())
        {
            continue;
        }
        // The byte before the suffix is an ASCII `_`, so this is a boundary.
        let base = &table[..at];
        let is_virtual = conn
            .query_row(
                &format!(
                    "SELECT 1 FROM {master} WHERE type = 'table' AND name = ?1 COLLATE NOCASE \
                     AND sql LIKE 'CREATE VIRTUAL TABLE%'"
                ),
                [base],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if is_virtual {
            return Ok(Some(base.to_owned()));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
