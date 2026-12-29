// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Frecency Database Schema
//
// The frecency_events table with its age-sweep index, and the
// migrations of the item ids stored in it.
// =========================================================

/// Schema migrations for the frecency database. Each entry is
/// one forward migration step, applied in order by SqlStorage.
pub const MIGRATIONS: &[&str] = &[
    // Migration 1: initial schema
    //
    // WITHOUT ROWID stores rows directly in the PRIMARY KEY B-tree
    // instead of a separate rowid heap + secondary index. Since our
    // three columns ARE the primary key, this eliminates the redundant
    // rowid-based table storage entirely.
    //
    // All lookup queries filter by (gadget_id, item_id) which is a
    // prefix of the PK, so they're served directly from this single
    // B-tree with no extra index needed.
    //
    // The standalone timestamp index supports the startup age sweep
    // (WHERE timestamp < cutoff) which the PK ordering cannot
    // accelerate.
    "CREATE TABLE frecency_events (
        gadget_id TEXT    NOT NULL,
        item_id   TEXT    NOT NULL,
        timestamp INTEGER NOT NULL,
        PRIMARY KEY (gadget_id, item_id, timestamp)
    ) WITHOUT ROWID;

    CREATE INDEX idx_frecency_age
        ON frecency_events (timestamp);",
    // Migration 2: System Settings names a row by the host's hash of the
    // system's id, so the events of its pages take that id. They may still
    // sit under the gadget's id from before its rename, as the rename opens
    // the database, and so runs this, before it moves them.
    "UPDATE OR IGNORE frecency_events SET item_id = blake3(item_id)
        WHERE gadget_id IN ('app-torchsnap-system-preferences', 'system-preferences');",
    // Migration 3: the same for the applications of App Launcher.
    "UPDATE OR IGNORE frecency_events SET item_id = blake3(item_id)
        WHERE gadget_id IN ('app-torchsnap-launcher', 'app-launcher');",
];
