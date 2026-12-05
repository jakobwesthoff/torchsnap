// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SqlStorageCap
//
// What a gadget's SQL storage is: the database file and the
// migrations that bring it to the gadget's schema. The cap
// opens nothing itself. Each instance of the gadget opens its
// own connection through `open` when the gadget starts, so a
// gadget that is off holds no database and its migrations
// never run while the app starts. The binary gate is encoded
// by the Option on ProvisionedCaps. Resource handle lifecycle
// (handle_reps, ResourceTable) is managed by the WASM bridge,
// not by this cap.
// =========================================================

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::storage::{SqlStorage, StatementBounds};

// =========================================================
// SqlStorageConfig
// =========================================================

/// Configuration for constructing a `SqlStorageCap`. Contains
/// the migration SQL content (already read from the gadget
/// source). The `db_path` is a provisioning concern computed
/// by the host from the gadget ID and app data directory.
pub struct SqlStorageConfig {
    pub migrations: Vec<String>,
}

// =========================================================
// SqlStorageCap
// =========================================================

pub struct SqlStorageCap {
    db_path: PathBuf,
    migrations: Vec<String>,
    /// How long the migrations of one `open` may run.
    migration_limit: Duration,
}

impl SqlStorageCap {
    pub fn new(db_path: PathBuf, migrations: Vec<String>, migration_limit: Duration) -> Self {
        Self {
            db_path,
            migrations,
            migration_limit,
        }
    }

    /// Where the gadget's database lives.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Opens a connection to the gadget's database, creating the file if
    /// needed, and runs the migrations it has not run yet. The migrations
    /// are gadget SQL, so they run under a guest statement's limits, with
    /// the migration limit as their deadline.
    pub fn open(&self) -> Result<SqlStorage> {
        let migrations: Vec<&str> = self.migrations.iter().map(String::as_str).collect();
        let bounds = StatementBounds {
            deadline: Instant::now() + self.migration_limit,
            max_result_bytes: crate::wasm::runtime::host::sql::MAX_RESULT_BYTES,
            abort: None,
        };
        SqlStorage::open_bounded(self.db_path.clone(), &migrations, &bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const LIMIT: Duration = Duration::from_secs(10);

    fn items_cap(dir: &TempDir) -> SqlStorageCap {
        SqlStorageCap::new(
            dir.path().join("sql").join("storage.sqlite3"),
            vec!["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT);".into()],
            LIMIT,
        )
    }

    // ─── SqlStorageConfig ─────────────────────────────────

    #[test]
    fn sql_storage_config_stores_migrations() {
        let config = SqlStorageConfig {
            migrations: vec!["CREATE TABLE t (id INTEGER);".into()],
        };
        assert_eq!(config.migrations.len(), 1);
        assert_eq!(config.migrations[0], "CREATE TABLE t (id INTEGER);");
    }

    #[test]
    fn sql_storage_config_empty_migrations() {
        let config = SqlStorageConfig { migrations: vec![] };
        assert!(config.migrations.is_empty());
    }

    // ─── SqlStorageCap ──────────────────────────────────

    #[test]
    fn the_cap_creates_nothing_until_it_is_opened() {
        let tmp = TempDir::new().expect("temp dir");
        let cap = items_cap(&tmp);

        assert!(!cap.db_path().exists());
        let storage = cap.open().expect("open");

        assert!(cap.db_path().exists());
        let affected = storage
            .execute(
                "INSERT INTO items (id, name) VALUES (?1, ?2)",
                &[
                    crate::storage::SqlValue::Integer(1),
                    crate::storage::SqlValue::Text("hello".into()),
                ],
            )
            .expect("the migration created the table");
        assert_eq!(affected, 1);
    }

    #[test]
    fn a_second_open_keeps_the_data_and_runs_no_migration_again() {
        let tmp = TempDir::new().expect("temp dir");
        let cap = items_cap(&tmp);
        cap.open()
            .expect("first open")
            .execute("INSERT INTO items (id, name) VALUES (1, 'kept')", &[])
            .expect("insert");

        // A `CREATE TABLE` that ran again would fail this open.
        let names: Vec<String> = cap
            .open()
            .expect("second open")
            .query_map("SELECT name FROM items", &[], |row| row.get(0))
            .expect("query");

        assert_eq!(names, ["kept"]);
    }

    #[test]
    fn a_migration_past_the_limit_fails_the_open() {
        let tmp = TempDir::new().expect("temp dir");
        let cap = SqlStorageCap::new(
            tmp.path().join("storage.sqlite3"),
            vec![
                "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                    .into(),
            ],
            Duration::from_millis(200),
        );

        let error = cap
            .open()
            .map(|_| ())
            .expect_err("the migration never ends");

        assert!(
            format!("{error:#}").contains("ran past the call's time limit"),
            "{error:#}"
        );
    }
}
