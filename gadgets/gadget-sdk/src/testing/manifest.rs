// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The parts of a gadget's `manifest.toml` the fakes need: the
//! `[settings]` defaults the host would hold for the gadget, the
//! `[storage.sql]` migrations that give its database its tables, and the
//! `[permissions]` that limit what the gadget may call.

use std::path::Path;

use super::host::sql_storage::shared_connection;
use super::state::{self, OpenerGrant, Permissions};

/// What the manifest in `dir` declares.
pub(super) struct Manifest {
    table: toml::Table,
}

/// Read `dir/manifest.toml`, or `None` when there is no such file.
pub(super) fn read(dir: &Path) -> Result<Option<Manifest>, String> {
    let path = dir.join("manifest.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let table = text
        .parse::<toml::Table>()
        .map_err(|error| format!("parse {}: {error}", path.display()))?;
    Ok(Some(Manifest { table }))
}

/// Seed the fakes of this thread from the manifest in `dir`. No
/// manifest is not an error: the gadget has nothing to seed.
pub(super) fn load(dir: &Path) -> Result<(), String> {
    let Some(manifest) = read(dir)? else {
        return Ok(());
    };
    manifest.seed_settings()?;
    manifest.seed_permissions();
    manifest.apply_migrations(dir)
}

impl Manifest {
    /// Whether `[gadget]` has a `prefixes` key, which the host refuses.
    pub(super) fn declares_prefixes(&self) -> bool {
        self.table
            .get("gadget")
            .and_then(toml::Value::as_table)
            .is_some_and(|gadget| gadget.contains_key("prefixes"))
    }

    /// The gadget's `[gadget] id`, if the manifest names one.
    pub(super) fn id(&self) -> Option<&str> {
        self.table
            .get("gadget")
            .and_then(|gadget| gadget.get("id"))
            .and_then(toml::Value::as_str)
    }

    /// The `[permissions]` the host would provision. A manifest without
    /// the table grants nothing.
    fn seed_permissions(&self) {
        let table = self
            .table
            .get("permissions")
            .and_then(toml::Value::as_table);
        let flag = |key: &str| {
            table
                .and_then(|permissions| permissions.get(key))
                .and_then(toml::Value::as_bool)
                .unwrap_or(false)
        };
        let strings = |value: Option<&toml::Value>| -> Vec<String> {
            value
                .and_then(toml::Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let section = |key: &str| table.and_then(|permissions| permissions.get(key));
        let opener = section("opener").map(|opener| OpenerGrant {
            schemes: strings(opener.get("schemes")),
            open_path: opener
                .get("open-path")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
            reveal_path: opener
                .get("reveal-path")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
        });
        let granted = Permissions {
            opener,
            http: section("http").map(|http| strings(http.get("origins"))),
            filesystem: section("filesystem").map(|fs| strings(fs.get("read"))),
            command: section("command")
                .and_then(toml::Value::as_array)
                .is_some_and(|rules| !rules.is_empty()),
            clipboard: flag("clipboard"),
            settings: flag("settings"),
            frecency: flag("frecency"),
            sql_storage: flag("sql-storage"),
            website_metadata: flag("website-metadata"),
            path_resolver: flag("path-resolver"),
            inline_view: flag("inline-view"),
        };
        state::with(|s| s.permissions = Some(granted));
    }

    /// The `[settings]` table holds each setting's default. The host
    /// serves a setting as JSON text, and so do the fakes.
    fn seed_settings(&self) -> Result<(), String> {
        let mut json = Vec::new();
        let settings = self.table.get("settings").and_then(toml::Value::as_table);
        for (key, value) in settings.into_iter().flatten() {
            let text = serde_json::to_string(value)
                .map_err(|error| format!("setting `{key}` is not JSON: {error}"))?;
            json.push((key.clone(), text));
        }
        // A declared shortcut stores its combo under `shortcut.<id>`, and
        // holds the manifest's default until the user records another.
        let shortcuts = self.table.get("shortcuts").and_then(toml::Value::as_table);
        for (id, shortcut) in shortcuts.into_iter().flatten() {
            if let Some(combo) = shortcut.get("default").and_then(toml::Value::as_str) {
                let text = serde_json::to_string(combo)
                    .map_err(|error| format!("shortcut `{id}` is not JSON: {error}"))?;
                json.push((format!("shortcut.{id}"), text));
            }
        }
        state::with(|s| s.settings.extend(json));
        Ok(())
    }

    /// The files of `[storage.sql] migrations` that have not run yet run in
    /// order on the in-memory database, in one transaction, as the host
    /// runs them. A file may hold several statements. Every file is read
    /// before the first runs.
    fn apply_migrations(&self, dir: &Path) -> Result<(), String> {
        let Some(files) = self
            .table
            .get("storage")
            .and_then(|storage| storage.get("sql"))
            .and_then(|sql| sql.get("migrations"))
            .and_then(toml::Value::as_array)
        else {
            return Ok(());
        };
        let mut migrations = Vec::with_capacity(files.len());
        for file in files {
            let relative = file
                .as_str()
                .ok_or_else(|| format!("migration entry {file} is not a path"))?;
            let path = dir.join(relative);
            let sql = std::fs::read_to_string(&path)
                .map_err(|error| format!("read migration {}: {error}", path.display()))?;
            migrations.push((relative, sql));
        }
        let named: Vec<(&str, &str)> = migrations
            .iter()
            .map(|(name, sql)| (*name, sql.as_str()))
            .collect();
        // The fake has no deadline, so nothing stops its migrations.
        torchsnap_gadget_sql::migrate::run(&shared_connection(), &named, &|| false)
            .map_err(|error| format!("apply migrations: {error:#}"))
    }
}
