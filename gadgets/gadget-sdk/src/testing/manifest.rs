// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's `manifest.toml`, read with the host's own parse
//! (`torchsnap-gadget-manifest`), so a test fails where the host would
//! refuse the gadget, with the host's words. The fakes take from it the
//! `[settings]` defaults the host would hold for the gadget, the
//! `[storage.sql]` migrations that give its database its tables, and the
//! `[permissions]` that limit what the gadget may call.

use std::path::Path;

use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_manifest::chain::{Chain, refusal_line};

use super::host::sql_storage::shared_connection;
use super::state::{self, OpenerGrant, Permissions};

/// Read and parse `dir/manifest.toml` as the host does, or `None` when
/// there is no such file. A manifest the host refuses, or one for another
/// gadget API, which the host does not enable, is an `Err` with the host's
/// text.
pub(super) fn read(dir: &Path) -> Result<Option<Manifest>, String> {
    let path = dir.join("manifest.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let manifest = Manifest::parse(&text).map_err(|error| refused(&path, &error))?;
    manifest
        .check_gadget_api()
        .map_err(|mismatch| format!("the host refuses {}: {mismatch}", path.display()))?;
    Ok(Some(manifest))
}

/// The host's one line on a refused manifest, which its Gadgets page
/// shows, then the rest of the error on further lines: a TOML error's
/// first line says only where, and the lines below say what.
fn refused(path: &Path, error: &(dyn std::error::Error + 'static)) -> String {
    let line = refusal_line(error);
    let full = Chain(error).to_string();
    match full.split_once('\n').map(|(_, rest)| rest.trim_end()) {
        Some(rest) if !rest.is_empty() => {
            format!("the host refuses {}: {line}\n{rest}", path.display())
        }
        _ => format!("the host refuses {}: {line}", path.display()),
    }
}

/// Seed the fakes of this thread from the manifest in `dir`, and return
/// it. No manifest is not an error: the gadget has nothing to seed. A
/// refused manifest seeds nothing.
pub(super) fn load(dir: &Path) -> Result<Option<Manifest>, String> {
    let Some(manifest) = read(dir)? else {
        return Ok(None);
    };
    seed_settings(&manifest)?;
    seed_permissions(&manifest);
    apply_migrations(&manifest, dir)?;
    Ok(Some(manifest))
}

/// The grants the host would provision, as the parse left them: origins
/// in the form the host compares. A manifest without a `[permissions]`
/// table grants nothing but the database a `[storage.sql]` table declares.
fn seed_permissions(manifest: &Manifest) {
    let sql_storage = manifest
        .storage
        .as_ref()
        .is_some_and(|storage| storage.sql.is_some());
    let granted = match manifest.permissions.as_ref() {
        None => Permissions {
            sql_storage,
            ..Permissions::default()
        },
        Some(declared) => Permissions {
            opener: declared.opener.as_ref().map(|opener| OpenerGrant {
                schemes: opener.schemes.clone(),
                open_path: opener.open_path,
                reveal_path: opener.reveal_path,
            }),
            http: declared.http.as_ref().map(|http| http.origins.clone()),
            filesystem: declared.filesystem.as_ref().map(|fs| fs.read.clone()),
            pick: declared.filesystem.as_ref().is_some_and(|fs| fs.pick),
            command: !declared.command.is_empty(),
            app_commands: declared.app_commands.clone(),
            system_actions: declared.system_actions.clone(),
            dark_mode: declared.dark_mode,
            launchables: declared.launchables.clone(),
            clipboard: declared.clipboard,
            clipboard_watch: declared.clipboard_watch,
            sql_storage,
            website_metadata: declared.website_metadata,
            path_resolver: declared.path_resolver,
            inline_view: declared.inline_view,
        },
    };
    state::with(|s| s.permissions = Some(granted));
}

/// The `[settings]` table holds each setting's default. The host serves a
/// setting as JSON text, and so do the fakes.
fn seed_settings(manifest: &Manifest) -> Result<(), String> {
    let mut json = Vec::new();
    for (key, value) in &manifest.settings {
        let text = serde_json::to_string(value)
            .map_err(|error| format!("setting `{key}` is not JSON: {error}"))?;
        json.push((key.clone(), text));
    }
    // A declared shortcut stores its combo under `shortcut.<id>`, and holds
    // the manifest's default until the user records another.
    for (id, shortcut) in &manifest.shortcuts {
        let text = serde_json::to_string(&shortcut.default)
            .map_err(|error| format!("shortcut `{id}` is not JSON: {error}"))?;
        json.push((format!("shortcut.{id}"), text));
    }
    state::with(|s| s.settings.extend(json));
    Ok(())
}

/// The files of `[storage.sql] migrations` that have not run yet run in
/// order on the in-memory database, in one transaction, as the host runs
/// them. A file may hold several statements. Every file is read before the
/// first runs.
fn apply_migrations(manifest: &Manifest, dir: &Path) -> Result<(), String> {
    let Some(sql) = manifest
        .storage
        .as_ref()
        .and_then(|storage| storage.sql.as_ref())
    else {
        return Ok(());
    };
    let mut migrations = Vec::with_capacity(sql.migrations.len());
    for relative in &sql.migrations {
        let path = dir.join(relative);
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("read migration {}: {error}", path.display()))?;
        migrations.push((relative.as_str(), text));
    }
    let named: Vec<(&str, &str)> = migrations
        .iter()
        .map(|(name, sql)| (*name, sql.as_str()))
        .collect();
    // The manifest's bound replaces the default the connection opened with,
    // as the host sets the bound on every open. The allowlists refuse the
    // pragma that sets it to the gadget.
    let connection = shared_connection();
    let mut connection = connection.borrow_mut();
    torchsnap_gadget_sql::size::as_host(&mut connection, |connection| {
        torchsnap_gadget_sql::size::bound(connection, sql.database_bytes())
    })
    .map_err(|error| format!("bound the database: {error:#}"))?;
    // The fake has no deadline, so nothing stops its migrations.
    torchsnap_gadget_sql::migrate::run(&mut connection, &named, &|| false)
        .map(drop)
        .map_err(|error| format!("apply migrations: {error:#}"))
}
