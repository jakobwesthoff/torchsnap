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
//
// This is the one check for an import without its
// capability. The host's imports behind it take their
// capability through the accessors of `ProvisionedCaps`,
// which panic when it is not there.
// =========================================================

use torchsnap_gadget_manifest::GadgetId;
use wasmtime::Engine;
use wasmtime::component::Component;

use torchsnap_gadget_services::caps::ProvisionedCaps;

// =========================================================
// Constants
// =========================================================

/// The package of the host's services, which the manifest gates.
const HOST_PACKAGE: &str = "torchsnap:host";

/// The package of the gadget's exports and the types they share.
const GADGET_PACKAGE: &str = "torchsnap:gadget";

/// Interfaces of the host package every gadget may import without a
/// manifest permission: `logging`, `platform` and `assets` reach nothing
/// outside the gadget, `requests` only sleeps and cancels, `settings` and
/// `frecency` are scoped to the gadget's own id, `blobs` and `images` work
/// only on content the gadget made or another interface handed it, and
/// `clipboard-types` and `image-types` have no functions. The interfaces
/// that start work on a capability (`http`, `command`, `website-metadata`)
/// are gated. New host services are gated by default.
const UNGATED_HOST: &[&str] = &[
    "logging",
    "platform",
    "assets",
    "requests",
    "settings",
    "frecency",
    "blobs",
    "clipboard-types",
    "image-types",
    "images",
];

/// Interfaces of the gadget package a gadget imports: the type-only ones,
/// `catalog`, through which every gadget may publish its entries, and
/// `ui-host`, through which it reaches its own open views.
const UNGATED_GADGET: &[&str] = &["tree", "ui-types", "catalog", "ui-host"];

/// Tells whether the capability a gated interface needs was provisioned.
type Provisioned = fn(&ProvisionedCaps) -> bool;

/// The interfaces that need a permission, each with the test for the
/// capability that permission provisions. The interface name is the WIT
/// name and the manifest's permission key.
const GATED: &[(&str, Provisioned)] = &[
    ("app-commands", |caps| caps.app_commands.is_some()),
    ("clipboard", |caps| caps.clipboard.is_some()),
    ("clipboard-watch", |caps| caps.clipboard_watch.is_some()),
    ("command", |caps| caps.command.is_some()),
    ("filesystem", |caps| caps.filesystem.is_some()),
    ("http", |caps| caps.http.is_some()),
    ("opener", |caps| caps.opener.is_some()),
    ("path-resolver", |caps| caps.path_resolver.is_some()),
    ("sql-storage", |caps| caps.sql_storage.is_some()),
    ("website-metadata", |caps| caps.website_metadata.is_some()),
    ("system-actions", |caps| caps.system_actions.is_some()),
    ("dark-mode", |caps| caps.dark_mode.is_some()),
    ("launchables", |caps| caps.launchables.is_some()),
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
    match split {
        Some((HOST_PACKAGE, interface)) if UNGATED_HOST.contains(&interface) => Import::Ungated,
        Some((HOST_PACKAGE, interface)) if GATED.iter().any(|(gated, _)| *gated == interface) => {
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
/// version of a Torchsnap package is not judged here: the manifest's
/// `api` says which API the gadget was built for, the host judges that
/// alone, and a component that contradicts it fails to link with
/// wasmtime's message, which names the import.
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
/// Handles both versioned (`torchsnap:host/sql-storage@0.19.0`) and
/// unversioned (`torchsnap:host/sql-storage`) forms.
fn split_import(import: &str) -> Option<(&str, &str)> {
    let (package, rest) = import.split_once('/')?;
    // Strip optional `@<version>` suffix.
    Some((package, rest.split('@').next().unwrap_or(rest)))
}

/// Whether the capability of the gated interface `interface` is in `caps`.
/// A name that is not gated has none, so the answer is no.
fn is_provisioned(interface: &str, caps: &ProvisionedCaps) -> bool {
    GATED
        .iter()
        .any(|(gated, provisioned)| *gated == interface && provisioned(caps))
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "interface_gate_tests.rs"]
mod tests;
