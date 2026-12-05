// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Functions a gadget may not call, replaced on its connection
//
// The authorizer sees a function only when SQLite resolves the expression
// that calls it. SQLite never resolves a column's default before it
// computes it, and resolves a CHECK constraint, an index expression or a
// generated column of a database it loads without asking the authorizer.
// So the authorizer's allowlist cannot keep a denied function out of a
// gadget's schema, and SQLite's internal functions, which only the
// resolver refuses, are reachable there too.
//
// The gadget's connection therefore replaces every function the allowlist
// does not name by one that fails when it is called. SQLite looks a
// function up among the connection's own functions first, so the
// replacement wins wherever SQLite would have called the original. The
// nested parse of `ALTER TABLE` prefers the built-in functions, so its
// internal functions keep working there, and so does an internal function
// that an expression of the gadget's schema names when that parse reads
// it: a CHECK that `ADD CHECK` adds, or a generated column that the row
// check of `ADD CHECK` or `SET NOT NULL` computes. The replacement does not
// stop those, so a gadget's SQL may not name one (`statement.rs`), and the
// host does not open a database whose schema names one.
//
// The set is computed from `pragma_function_list` on the open connection,
// so a function a later SQLite or an extension adds is replaced without
// being named here. The internal functions are named, since the list
// hides them.
// =========================================================

use std::collections::BTreeSet;
use std::ffi::{CString, c_int, c_void};

use anyhow::Context as _;
use rusqlite::{Connection, ffi};

use super::policy;

/// SQLite's internal functions for rewriting the schema in `ALTER TABLE`,
/// which `pragma_function_list` does not list. A gadget's SQL may not name
/// them at all (`statement::refuse_alter_functions`).
pub const ALTER_FUNCTIONS: &[&str] = &[
    "sqlite_rename_column",
    "sqlite_rename_table",
    "sqlite_rename_test",
    "sqlite_rename_quotefix",
    "sqlite_drop_column",
    "sqlite_drop_constraint",
    "sqlite_fail",
    "sqlite_add_constraint",
    "sqlite_find_constraint",
];

/// SQLite's internal functions for testing its expression code, which it
/// computes while it compiles a statement and which `pragma_function_list`
/// does not list either.
const EXPRESSION_TEST_FUNCTIONS: &[&str] = &[
    "implies_nonnull_row",
    "expr_compare",
    "expr_implies_expr",
    "affinity",
];

/// A function as `pragma_function_list` lists it.
#[derive(Debug)]
pub(super) struct Listed {
    pub(super) name: String,
    /// Whether SQLite itself defines it, rather than an extension that
    /// registered it on the connection.
    pub(super) builtin: bool,
    pub(super) arguments: c_int,
    pub(super) encoding: String,
}

/// A function the gadget's connection replaces by one that refuses.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Denial {
    pub(super) name: String,
    pub(super) arguments: c_int,
    pub(super) encoding: c_int,
}

/// The replacements for the functions in `listed` that a gadget may not
/// call, and for SQLite's internal functions, which the allowlist names for
/// the nested parse of `ALTER TABLE` and which are replaced all the same.
///
/// A replacement for a built-in function takes any number of arguments:
/// SQLite prefers a connection's function of any arity over a built-in one,
/// so one replacement hides every arity. An extension's function lives on
/// the connection itself, where a function registered for its exact
/// number of arguments wins over one for any number, so it is replaced at
/// the number it is listed with.
pub(super) fn denials(listed: &[Listed]) -> Vec<Denial> {
    let any_arity = |name: &str| Denial {
        name: name.to_ascii_lowercase(),
        arguments: -1,
        encoding: ffi::SQLITE_UTF8,
    };
    let mut denials: BTreeSet<Denial> = ALTER_FUNCTIONS
        .iter()
        .chain(EXPRESSION_TEST_FUNCTIONS)
        .copied()
        .map(any_arity)
        .collect();
    for function in listed {
        if policy::function_allowed(&function.name) {
            continue;
        }
        if function.builtin {
            denials.insert(any_arity(&function.name));
        } else {
            denials.insert(Denial {
                name: function.name.to_ascii_lowercase(),
                arguments: function.arguments,
                encoding: match function.encoding.as_str() {
                    "utf16le" => ffi::SQLITE_UTF16LE,
                    "utf16be" => ffi::SQLITE_UTF16BE,
                    _ => ffi::SQLITE_UTF8,
                },
            });
        }
    }
    denials.into_iter().collect()
}

/// Replaces every function a gadget may not call on `conn`. Fails when
/// SQLite refuses one replacement, so a connection is never left with
/// part of them.
pub fn install(conn: &Connection) -> anyhow::Result<()> {
    let listed = list_functions(conn).context("list SQLite's functions")?;
    for denial in denials(&listed) {
        replace(conn, &denial).with_context(|| format!("replace {}()", denial.name))?;
    }
    Ok(())
}

fn list_functions(conn: &Connection) -> anyhow::Result<Vec<Listed>> {
    let mut statement =
        conn.prepare("SELECT name, builtin, narg, enc FROM pragma_function_list")?;
    let listed = statement
        .query_map([], |row| {
            Ok(Listed {
                name: row.get(0)?,
                builtin: row.get(1)?,
                arguments: row.get(2)?,
                encoding: row.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(listed)
}

fn replace(conn: &Connection, denial: &Denial) -> anyhow::Result<()> {
    let name = CString::new(denial.name.as_str())?;
    let message = Box::into_raw(Box::new(CString::new(format!(
        "{}() is not allowed in a gadget's SQL",
        denial.name
    ))?));
    // SAFETY: the handle is the open connection's, which runs no statement
    // during the open; SQLite owns `message` from here and hands it to
    // `destroy`, also when the call fails. Deterministic and innocuous, the
    // replacement is accepted wherever the original was, so it is the one
    // that runs and its error is what the gadget reads.
    let rc = unsafe {
        ffi::sqlite3_create_function_v2(
            conn.handle(),
            name.as_ptr(),
            denial.arguments,
            denial.encoding | ffi::SQLITE_DETERMINISTIC | ffi::SQLITE_INNOCUOUS,
            message.cast::<c_void>(),
            Some(refuse),
            None,
            None,
            Some(destroy),
        )
    };
    if rc != ffi::SQLITE_OK {
        anyhow::bail!("SQLite refused the replacement ({rc})");
    }
    Ok(())
}

unsafe extern "C" fn refuse(
    ctx: *mut ffi::sqlite3_context,
    _argc: c_int,
    _argv: *mut *mut ffi::sqlite3_value,
) {
    // SAFETY: SQLite passes the message given at registration, which lives
    // until `destroy`, and the context of the running call.
    unsafe {
        let message = &*ffi::sqlite3_user_data(ctx).cast::<CString>();
        ffi::sqlite3_result_error(ctx, message.as_ptr(), -1);
    }
}

unsafe extern "C" fn destroy(message: *mut c_void) {
    // SAFETY: `message` is the box `replace` handed to SQLite.
    drop(unsafe { Box::from_raw(message.cast::<CString>()) });
}

#[cfg(test)]
mod tests;
