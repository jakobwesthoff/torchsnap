// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gadget-owned `networks` history table.
//!
//! Persists every network the daemon has ever surfaced plus
//! every entry imported from the macOS UI's
//! `saved_networks.json`. Joined networks are upserted on
//! every observation; entries that have been left
//! (`DELETE /network/{id}`) survive as
//! "Stored, not currently joined" so the launcher can
//! still surface them as candidates for re-Connect.
//!
//! A remembered network is its id and its name (see `migrations/`).

use serde::Deserialize;
use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle, SqlValue};

/// One row from the `networks` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub id: String,
    pub name: String,
}

/// Remember a network the daemon lists or was asked to join.
pub fn upsert_observed(db: &SqlHandle, id: &str, name: &str) -> Result<(), String> {
    // An empty name leaves a known one in place. It is what the daemon
    // reports right after a first-time Connect, while it is still in
    // `RequestingConfiguration` and has not pulled the network's config
    // from the controller. Overwriting would force the user back to
    // searching by id.
    db.execute(
        "INSERT INTO networks (id, name) VALUES (?, ?)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name
         WHERE excluded.name <> ''",
        &[SqlValue::from(id), SqlValue::from(name)],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Read every row.
pub fn list_all(db: &SqlHandle) -> Result<Vec<HistoryRow>, String> {
    let rows = db
        .query("SELECT id, name FROM networks", &[])
        .map_err(|e| e.to_string())?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(HistoryRow {
                id: row.text(0)?.to_string(),
                name: row.text(1)?.to_string(),
            })
        })
        .collect())
}

/// Drop a single row. Used by Forget actions.
pub fn forget(db: &SqlHandle, id: &str) -> Result<(), String> {
    db.execute("DELETE FROM networks WHERE id = ?", &[SqlValue::from(id)])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Merge entries from the macOS UI's `saved_networks.json`
/// into the table. `INSERT OR IGNORE` semantics — entries the
/// gadget already knows about are not overwritten so daemon
/// observations remain authoritative once we have them.
/// Returns the number of newly-inserted rows.
pub fn import_saved_networks(db: &SqlHandle, json: &str) -> Result<usize, String> {
    let entries = parse_saved_networks(json)?;
    let mut inserted = 0;
    for entry in entries {
        let result = db
            .execute(
                "INSERT OR IGNORE INTO networks (id, name) VALUES (?, ?)",
                &[
                    SqlValue::from(entry.id.as_str()),
                    SqlValue::from(entry.name.as_str()),
                ],
            )
            .map_err(|e| e.to_string())?;
        // `db.execute` returns rows-affected; `INSERT OR IGNORE`
        // returns 0 when the row already existed.
        if result > 0 {
            inserted += 1;
        }
    }
    Ok(inserted)
}

/// Decoded entry from `saved_networks.json`. The macOS UI
/// stores each value as a flat-keyed object; the inner
/// `settings` field holds a stringified `Network` JSON we do
/// not currently need (we only seed the history with id+name
/// and pick up live state on the next refresh).
#[derive(Debug, Deserialize)]
struct SavedNetworkEntry {
    id: String,
    #[serde(default)]
    name: String,
}

fn parse_saved_networks(json: &str) -> Result<Vec<SavedNetworkEntry>, String> {
    // The file's top-level shape is
    // `{ "<id>": { id, name, settings }, ... }`. We only need
    // the values, so collect them after parsing.
    let map: std::collections::HashMap<String, SavedNetworkEntry> =
        serde_json::from_str(json).map_err(|e| format!("parse saved_networks.json: {e}"))?;
    Ok(map.into_values().collect())
}

/// Re-export so the lib crate has a single import surface.
pub use sql_storage::connection;

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
