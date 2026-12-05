// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The parts of a gadget's `manifest.toml` the fakes need: the
//! `[settings]` defaults the host would hold for the gadget, and the
//! `[storage.sql]` migrations that give its database its tables.

use std::path::Path;

use super::host::sql_storage::shared_connection;
use super::state;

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
    manifest.apply_migrations(dir)
}

impl Manifest {
    /// The prefixes of `[gadget] prefixes`, none when the key is absent.
    pub(super) fn prefixes(&self) -> Vec<String> {
        self.table
            .get("gadget")
            .and_then(|gadget| gadget.get("prefixes"))
            .and_then(toml::Value::as_array)
            .map(|prefixes| {
                prefixes
                    .iter()
                    .filter_map(|prefix| prefix.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The `[settings]` table holds each setting's default. The host
    /// serves a setting as JSON text, and so do the fakes.
    fn seed_settings(&self) -> Result<(), String> {
        let Some(settings) = self.table.get("settings").and_then(toml::Value::as_table) else {
            return Ok(());
        };
        let mut json = Vec::with_capacity(settings.len());
        for (key, value) in settings {
            let text = serde_json::to_string(value)
                .map_err(|error| format!("setting `{key}` is not JSON: {error}"))?;
            json.push((key.clone(), text));
        }
        state::with(|s| s.settings.extend(json));
        Ok(())
    }

    /// Each file of `[storage.sql] migrations` runs once, in order, on the
    /// in-memory database. A file may hold several statements.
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
        let connection = shared_connection();
        for file in files {
            let relative = file
                .as_str()
                .ok_or_else(|| format!("migration entry {file} is not a path"))?;
            let path = dir.join(relative);
            let sql = std::fs::read_to_string(&path)
                .map_err(|error| format!("read migration {}: {error}", path.display()))?;
            connection
                .execute_batch(&sql)
                .map_err(|error| format!("apply migration {relative}: {error}"))?;
        }
        Ok(())
    }
}
