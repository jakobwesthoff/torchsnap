// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Interface Gate — WIT import validation
//
// Validates that a compiled WASM component only imports WIT
// interfaces it has permissions for. Called between component
// compilation and instantiation so a gadget with undeclared
// imports is rejected with a clear error before any guest
// code runs.
//
// After the WIT-name-alignment refactor, every gated WIT
// interface name matches its manifest permission key exactly.
// The only knowledge this module carries is *which*
// interfaces are ungated (always available without a
// permission declaration) — everything else must be
// provisioned.
// =========================================================

use torchsnap_gadget_manifest::GadgetId;
use wasmtime::Engine;
use wasmtime::component::Component;

use torchsnap_caps::ProvisionedCaps;

use super::manifest::api;

// =========================================================
// Constants
// =========================================================

/// The package of the host's services, which the manifest gates.
const HOST_PACKAGE: &str = "torchsnap:host";

/// The package of the gadget's exports and the types they share.
const GADGET_PACKAGE: &str = "torchsnap:gadget";

/// Interfaces of the host package every gadget may import without a
/// manifest permission: `props` is type-only, `logging`, `platform` and
/// `assets` reach nothing outside the gadget, `requests` only sleeps and
/// cancels, and `settings` and `frecency` are scoped to the gadget's own
/// id. The interfaces that start work on a capability (`http`, `command`,
/// `website-metadata`) are gated. New host services are gated by default.
const UNGATED_HOST: &[&str] = &[
    "logging", "platform", "assets", "requests", "settings", "frecency", "props",
];

/// Interfaces of the gadget package a gadget imports: the type-only ones,
/// `catalog`, through which every gadget may publish its entries, and
/// `ui-host`, through which it reaches its own open views.
const UNGATED_GADGET: &[&str] = &["tree", "ui-types", "catalog", "ui-host"];

/// The interfaces that need the capability of the same name. Every one
/// has an arm in `is_provisioned`.
const GATED: &[&str] = &[
    "clipboard",
    "command",
    "filesystem",
    "http",
    "opener",
    "path-resolver",
    "sql-storage",
    "website-metadata",
];

// =========================================================
// Public API
// =========================================================

/// How one import of a component is judged.
#[derive(Debug, PartialEq, Eq)]
enum Import {
    /// A WASI import: the host's WASI layer answers it.
    Wasi,
    /// An interface of this host's gadget package that needs no permission.
    Ungated,
    /// An interface that needs the capability of the same name.
    Gated(String),
    /// A versioned `torchsnap:*` name of another API than this host's. It is
    /// reported as such, so the user hears "update" or "rebuild" and not
    /// that an interface is unknown.
    Mismatch(api::ApiMismatch),
    /// Anything else: another package, another namespace, a name that is
    /// no interface, or an interface this host does not have.
    Unknown(String),
}

/// Judge one import by its package and interface. Only `wasi:` imports
/// are skipped: a name the gate does not know is refused, so a package
/// added to the host later cannot slip a gadget past the permissions.
fn classify(import: &str) -> Import {
    if import.starts_with("wasi:") {
        return Import::Wasi;
    }
    let split = split_import(import);
    // `from_linker_error` finds a package name anywhere in a message, so
    // only a name whose package is exactly one of ours may reach it.
    if matches!(split, Some((HOST_PACKAGE | GADGET_PACKAGE, _)))
        && let Some(mismatch) = api::from_linker_error(import)
    {
        return Import::Mismatch(mismatch);
    }
    match split {
        Some((HOST_PACKAGE, interface)) if UNGATED_HOST.contains(&interface) => Import::Ungated,
        Some((HOST_PACKAGE, interface)) if GATED.contains(&interface) => {
            Import::Gated(interface.to_owned())
        }
        Some((GADGET_PACKAGE, interface)) if UNGATED_GADGET.contains(&interface) => Import::Ungated,
        _ => Import::Unknown(import.to_owned()),
    }
}

/// Validate that `component`'s WIT imports are covered by
/// `caps`. Returns `Ok(())` when every gated import has a
/// corresponding provisioned capability, or a descriptive
/// error listing the missing interfaces. An import of another
/// gadget API is an [`api::ApiMismatch`] in the error, which the
/// bridge turns into the message for the user.
pub fn validate(
    component: &Component,
    engine: &Engine,
    caps: &ProvisionedCaps,
    gadget_id: &GadgetId,
) -> anyhow::Result<()> {
    let component_type = component.component_type();
    validate_imports(
        component_type.imports(engine).map(|(name, _)| name),
        caps,
        gadget_id,
    )
}

fn validate_imports<'a>(
    imports: impl Iterator<Item = &'a str>,
    caps: &ProvisionedCaps,
    gadget_id: &GadgetId,
) -> anyhow::Result<()> {
    let mut missing: Vec<String> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();

    for import in imports {
        match classify(import) {
            Import::Wasi | Import::Ungated => {}
            Import::Mismatch(mismatch) => return Err(anyhow::Error::new(mismatch)),
            Import::Gated(interface) => {
                if !is_provisioned(&interface, caps) {
                    missing.push(interface);
                }
            }
            Import::Unknown(name) => unknown.push(name),
        }
    }

    if unknown.is_empty() && missing.is_empty() {
        return Ok(());
    }
    unknown.sort();
    unknown.dedup();
    missing.sort();
    missing.dedup();
    if !unknown.is_empty() {
        anyhow::bail!(
            "gadget `{gadget_id}` imports interfaces this Torchsnap does not provide: [{}]",
            unknown.join(", "),
        )
    }
    anyhow::bail!(
        "gadget `{gadget_id}` imports interfaces without matching permissions: [{}]",
        missing.join(", "),
    )
}

// =========================================================
// Internal helpers
// =========================================================

/// Split a fully-qualified WIT import name into its package and its bare
/// interface name. Returns `None` for a name that has no `package/interface`
/// shape.
///
/// Handles both versioned (`torchsnap:host/sql-storage@0.12.0`) and
/// unversioned (`torchsnap:host/sql-storage`) forms.
fn split_import(import: &str) -> Option<(&str, &str)> {
    let (package, rest) = import.split_once('/')?;
    // Strip optional `@<version>` suffix.
    Some((package, rest.split('@').next().unwrap_or(rest)))
}

/// Check whether a gated interface has a matching provisioned
/// capability. The match arms correspond 1:1 to the gated WIT
/// interfaces in `deps/host/host.wit` — after name
/// alignment, each arm's string is both the WIT interface
/// name and the manifest permission key.
///
/// Unknown interfaces return `false` (fail-safe: reject
/// anything we don't recognize).
fn is_provisioned(interface: &str, caps: &ProvisionedCaps) -> bool {
    match interface {
        "clipboard" => caps.clipboard.is_some(),
        "command" => caps.command.is_some(),
        "filesystem" => caps.filesystem.is_some(),
        "http" => caps.http.is_some(),
        "opener" => caps.opener.is_some(),
        "path-resolver" => caps.path_resolver.is_some(),
        "sql-storage" => caps.sql_storage.is_some(),
        "website-metadata" => caps.website_metadata.is_some(),
        _ => false,
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "interface_gate_tests.rs"]
mod tests;
