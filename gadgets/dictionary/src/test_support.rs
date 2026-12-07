// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Word lists and a started gadget for the tests of the views. Every line
//! is written for the tests in Ding's format.

use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle};
use torchsnap_gadget_sdk::testing::{self, TestGadget};

use crate::Dictionary;
use crate::import::{Leftovers, META_ACTIVE_GEN, Pending, SourceInfo, Statements, clean_up};
use crate::import_job::{Checkpoint, ImportJob, facts_of};
use crate::parser::parse_line;
use crate::sql::{SqlValue, meta_get};
use crate::status::ImportSource;

pub const LAUFEN: &str = "laufen {vi} | laufend | gelaufen | er/sie läuft | zu laufen anfangen; zu rennen beginnen | zum Bus laufen | Er lief wie der Blitz. :: to run {ran; run} | running | run | he/she runs | to break into a run; to start running | to run for the bus | He ran like lightning.";
pub const SCHLOSS_LOCK: &str =
    "Schloss {n} (Schließmechanismus) | Schlösser {pl} :: lock (locking mechanism) | locks";
pub const SCHLOSS_CASTLE: &str = "Schloss {n} [arch.] | Schlösser {pl} :: castle | castles";
pub const LAUFEND: &str = "laufend /lfd./ [econ.] :: current";

/// The text of a word list with a header that is true for `lines`.
pub fn word_list(lines: &[&str]) -> String {
    let parts: usize = lines
        .iter()
        .map(|line| parse_line(line).expect("the test line parses").part_count())
        .sum();
    format!(
        "# Version: devel 2026-12-03\n# License: GPL Version 2 or later; GNU General Public License\n# Stats: {parts} entries ({} main + 0 additional)\n{}\n",
        lines.len(),
        lines.join("\n")
    )
}

/// Puts `lines` into the database of the current fakes as the import
/// does, one row at a time and without the job, so a test of the search or
/// of a view has data without running a whole import. The old generation
/// goes away, as it does after a switch.
pub fn import_lines(lines: &[&str]) {
    let db = sql_storage::connection();
    import_into(&db, lines);
}

pub fn import_into(db: &SqlHandle, lines: &[&str]) {
    let active = meta_get(db, META_ACTIVE_GEN)
        .expect("meta reads")
        .and_then(|text| text.parse::<i64>().ok())
        .unwrap_or(0);
    let info = SourceInfo {
        name: "de-en.txt.gz".to_owned(),
        size: 9_147_781,
        imported_at: 1_765_100_000,
    };
    let mut checkpoint = Checkpoint::new(ImportSource::File, info);
    checkpoint.generation = active + 1;
    let next_id = db
        .query("SELECT COALESCE(MAX(id), 0) + 1 FROM entry", &[])
        .expect("ids read");
    if let SqlValue::Integer(next) = next_id[0][0] {
        checkpoint.parsing.next_entry_id = next;
    }

    let mut pending = Pending::default();
    for line in word_list(lines).lines() {
        checkpoint
            .parsing
            .take_line(Ok(line.to_owned()), &mut pending);
    }
    checkpoint.parsing.accept().expect("the test list is whole");
    let statements = Statements::new(checkpoint.generation);
    for (sql, rows) in statements.sql().into_iter().zip(pending.tables()) {
        for row in rows.iter() {
            db.execute(sql, row).expect("a row is written");
        }
    }
    for (key, value) in facts_of(&checkpoint) {
        db.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
            &[SqlValue::Text(key.to_owned()), SqlValue::Text(value)],
        )
        .expect("a fact is written");
    }
    while clean_up(db, Leftovers::Below(checkpoint.generation)).expect("old rows go") > 0 {}
}

/// The gadget on fresh fakes, with the word lists of its manifest's grant.
pub fn started() -> TestGadget<Dictionary> {
    testing::start_with::<Dictionary>(|fakes| fakes.set_path_variable("gadget-data", "/data"))
        .expect("the gadget starts")
}

// =========================================================
// The gadget and its job
// =========================================================

/// Where the host keeps the copy of the file the user picked.
pub const PICKED_COPY: &str = "/data/files/data-file";

/// What the host does when the user picks `bytes` in the file item: it
/// copies the file and writes the record.
pub fn pick(gadget: &mut TestGadget<Dictionary>, name: &str, bytes: &[u8], picked_at: i64) {
    testing::Fakes::current().put_file(PICKED_COPY, bytes);
    let record = serde_json::json!({
        "name": name,
        "size": bytes.len(),
        "picked_at": picked_at,
    });
    testing::Fakes::current().set_setting("data-file", &record.to_string());
    drop(testing::update(
        gadget,
        torchsnap_gadget_sdk::GadgetEvent::SettingChanged {
            key: "data-file".to_owned(),
            value: record,
        },
    ));
}

/// What the host does when the user removes the file: the setting is the
/// empty string.
pub fn remove_file(gadget: &mut TestGadget<Dictionary>) {
    testing::Fakes::current().set_setting("data-file", "\"\"");
    drop(testing::update(
        gadget,
        torchsnap_gadget_sdk::GadgetEvent::SettingChanged {
            key: "data-file".to_owned(),
            value: serde_json::Value::String(String::new()),
        },
    ));
}

/// Runs the import job to its end, or `max_chunks`, and returns how many
/// chunks ran after the first.
pub fn run_import(gadget: &mut TestGadget<Dictionary>, max_chunks: usize) -> usize {
    testing::run_job::<Dictionary, ImportJob>(gadget, max_chunks)
}

/// A word list of `lines` entries with a Stats line that is true for it.
pub fn numbered_list(lines: usize) -> String {
    let entries: Vec<String> = (0..lines)
        .map(|n| format!("Haus{n:04} {{n}} | Häuser{n:04} {{pl}} :: house{n:04} | houses{n:04}"))
        .collect();
    let refs: Vec<&str> = entries.iter().map(String::as_str).collect();
    word_list(&refs)
}

/// How many rows a table holds.
pub fn count(table: &str) -> i64 {
    match sql_storage::connection()
        .query(&format!("SELECT COUNT(*) FROM {table}"), &[])
        .expect("counts")[0][0]
    {
        SqlValue::Integer(count) => count,
        ref other => panic!("not a count: {other:?}"),
    }
}

/// How many rows of a generation a table holds.
pub fn count_of(table: &str, generation: i64) -> i64 {
    match sql_storage::connection()
        .query(
            &format!("SELECT COUNT(*) FROM {table} WHERE gen = ?"),
            &[SqlValue::Integer(generation)],
        )
        .expect("counts")[0][0]
    {
        SqlValue::Integer(count) => count,
        ref other => panic!("not a count: {other:?}"),
    }
}

/// How many pages of the database file are free.
pub fn free_pages() -> i64 {
    match sql_storage::connection()
        .query("SELECT freelist_count FROM pragma_freelist_count()", &[])
        .expect("reads the free pages")[0][0]
    {
        SqlValue::Integer(count) => count,
        ref other => panic!("not a count: {other:?}"),
    }
}

/// The active generation, if a dictionary is installed.
pub fn active_generation() -> Option<String> {
    meta_get(&sql_storage::connection(), META_ACTIVE_GEN).expect("meta reads")
}

/// The last failure the status records.
pub fn failure() -> Option<String> {
    meta_get(&sql_storage::connection(), crate::import::META_FAILURE).expect("meta reads")
}

/// The job's status row.
pub fn job_status() -> Option<torchsnap_gadget_sdk::jobs::JobStatus> {
    torchsnap_gadget_sdk::jobs::status::<ImportJob>()
}
