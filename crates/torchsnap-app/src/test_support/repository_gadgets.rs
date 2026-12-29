// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadgets of the repository as the app describes them to Settings:
//! what the manifests under `gadgets/` and the native gadgets' metadata
//! say, passed through the function the app lists its gadgets with. The
//! docs gallery draws Settings from them, so a picture follows the gadgets
//! when they change.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;
use torchsnap_base::settings::SettingsInit;
use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_install::PendingGadget;
use torchsnap_install::pending::PendingKind;

use crate::adapters::gadgets::describe;
use crate::ports::gadgets::GadgetDescription;
use crate::test_support::ids::gid;

/// The gadgets that ship inside the app's bundle, as `gadgets/bundled.toml`
/// lists them.
pub const BUNDLED: [&str; 11] = [
    "app-torchsnap-calculator",
    "app-torchsnap-emoji-picker",
    "app-torchsnap-bangs",
    "app-torchsnap-open-url",
    "app-torchsnap-awake",
    "app-torchsnap-dictionary",
    "app-torchsnap-calendar",
    "app-torchsnap-builtin-commands",
    "app-torchsnap-system-commands",
    "app-torchsnap-system-preferences",
    "app-torchsnap-launcher",
];

/// The bundled gadget the user can't turn off, as `always_on` of
/// `gadgets/bundled.toml` names it.
pub const ALWAYS_ON: &str = "app-torchsnap-builtin-commands";

/// The manifest of the gadget `id` under `gadgets/`.
pub fn manifest_of(id: &str) -> Manifest {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../gadgets")
        .join(id)
        .join("manifest.toml");
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("the manifest of {id} reads: {error}"));
    Manifest::parse(&source).unwrap_or_else(|error| panic!("the manifest of {id} parses: {error}"))
}

/// The gadgets Settings list: the native ones and the bundled ones, then
/// the gadgets of `user`, each as the app describes it, sorted as the app
/// sorts them.
pub fn described_gadgets(user: &[&str]) -> Vec<GadgetDescription> {
    let mut sources = HashMap::new();
    let mut pages = HashMap::new();
    for native in torchsnap_builtin_gadgets::listed_metadata() {
        sources.insert(gid(native.id), GadgetSourceKind::Builtin);
    }
    pages.insert(
        gid(torchsnap_builtin_gadgets::clipboard::metadata().id),
        torchsnap_builtin_gadgets::clipboard::declared_settings_page(),
    );
    let mut manifests = HashMap::new();
    for (ids, source) in [
        (&BUNDLED[..], GadgetSourceKind::System),
        (user, GadgetSourceKind::User),
    ] {
        for id in ids {
            let manifest = manifest_of(id);
            sources.insert(gid(id), source);
            if let Some(page) = &manifest.settings_page {
                pages.insert(gid(id), page.clone());
            }
            manifests.insert(gid(id), manifest);
        }
    }
    describe(sources, &manifests, pages, |id| *id == ALWAYS_ON)
}

/// The settings the host stores for the gadgets at their first start: the
/// `[settings]` table of each manifest, and the defaults the native
/// clipboard gadget publishes. A page that read none would show
/// every control at the lowest value.
pub fn first_start_settings(user: &[&str]) -> Vec<(&'static str, Value)> {
    // The store takes its keys as `&'static str`; a test process may leak
    // the few it builds.
    let leak = |key: String| -> &'static str { Box::leak(key.into_boxed_str()) };
    let mut defaults = Vec::new();
    for id in BUNDLED.iter().chain(user) {
        for (key, value) in manifest_of(id).settings {
            let value = serde_json::to_value(&value).expect("a TOML value is JSON");
            defaults.push((leak(format!("gadgets.{id}.{key}")), value));
        }
    }
    let clipboard = torchsnap_builtin_gadgets::clipboard::metadata().id;
    let published = torchsnap_builtin_gadgets::clipboard::default_settings(SettingsInit::empty());
    for (key, value) in published.entries() {
        defaults.push((leak(format!("gadgets.{clipboard}.{key}")), value.clone()));
    }
    defaults
}

/// The change of a gadget that installs when the app restarts, with the
/// name, description and version its manifest gives it.
pub fn installs_on_restart(id: &str) -> PendingGadget {
    let manifest = manifest_of(id);
    PendingGadget {
        kind: PendingKind::Installed,
        name: manifest.gadget.name,
        description: manifest.gadget.description,
        version: Some(manifest.gadget.version),
        previous_version: None,
    }
}

#[cfg(test)]
#[path = "repository_gadgets_tests.rs"]
mod tests;
