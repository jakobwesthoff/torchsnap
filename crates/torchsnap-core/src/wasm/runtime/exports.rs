// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The exports of a gadget component
//
// Only `lifecycle` is required. Every other export interface is
// loaded when the component has it, so a gadget implements what it
// uses and nothing else. `bindgen!`'s world instantiation demands
// every export, so each interface is looked up and type-checked on
// its own through its generated `GuestIndices`.
// =========================================================

use anyhow::Context as _;
use wasmtime::Store;
use wasmtime::component::{Component, Instance, InstancePre};

use crate::wasm::bindings::exports::torchsnap::gadget::{
    gadget_events, lifecycle, messaging, search, setting_events, shortcuts, tasks,
};

use crate::settings::page::Item;
use crate::wasm::manifest::{Manifest, api};

use super::into_anyhow;
use super::state::GadgetState;

/// The version in the names of the gadget package's exports. It is the
/// package version in `gadget-sdk/wit/torchsnap-gadget.wit`.
const GADGET_PACKAGE: &str = "torchsnap:gadget";
const WIT_VERSION: &str = "0.6.0";

/// The typed guests of one component.
pub(crate) struct GadgetExports {
    pub(crate) lifecycle: lifecycle::Guest,
    pub(crate) gadget_events: Option<gadget_events::Guest>,
    pub(crate) search: Option<search::Guest>,
    pub(crate) messaging: Option<messaging::Guest>,
}

/// The full name of an export interface of the gadget package.
fn export_name(interface: &str) -> String {
    format!("{GADGET_PACKAGE}/{interface}@{WIT_VERSION}")
}

/// An export the component does not have. The error names the
/// interface so the console says what the gadget lacks.
pub(crate) fn missing_export(interface: &str) -> anyhow::Error {
    anyhow::anyhow!("the gadget does not export {}", export_name(interface))
}

/// Whether `component` exports the interface `interface` of the gadget
/// package.
pub(crate) fn has_export(component: &Component, interface: &str) -> bool {
    component
        .get_export_index(None, export_name(interface))
        .is_some()
}

/// The API mismatch a component's export names show, if one of them is
/// an interface of the gadget package on another track than this host's.
/// Such an export is no `lifecycle` of this host's, and without this the
/// author would read only that the interface is missing.
fn foreign_api_export<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<api::ApiMismatch> {
    names
        .into_iter()
        .filter(|name| {
            name.split_once('/')
                .is_some_and(|(package, _)| package == GADGET_PACKAGE)
        })
        .find_map(api::from_linker_error)
}

impl GadgetExports {
    /// Load the exports of `instance`, which `pre` instantiated.
    ///
    /// A missing `lifecycle` fails with the interface named. An optional
    /// interface the component has but whose types differ from this
    /// host's fails with the interface named, so the author learns which
    /// one to rebuild.
    pub(crate) fn load(
        component: &Component,
        pre: &InstancePre<GadgetState>,
        store: &mut Store<GadgetState>,
        instance: &Instance,
    ) -> anyhow::Result<Self> {
        if !has_export(component, "lifecycle") {
            let exports = component.component_type();
            let names = exports.exports(store.engine()).map(|(name, _)| name);
            if let Some(mismatch) = foreign_api_export(names) {
                return Err(anyhow::Error::new(mismatch));
            }
            return Err(missing_export("lifecycle"));
        }
        let lifecycle = lifecycle::GuestIndices::new(pre)
            .and_then(|indices| indices.load(&mut *store, instance))
            .map_err(into_anyhow)
            .with_context(|| format!("type-checking export {}", export_name("lifecycle")))?;

        macro_rules! optional {
            ($module:ident, $name:literal) => {
                if has_export(component, $name) {
                    Some(
                        $module::GuestIndices::new(pre)
                            .and_then(|indices| indices.load(&mut *store, instance))
                            .map_err(into_anyhow)
                            .with_context(|| {
                                format!("type-checking export {}", export_name($name))
                            })?,
                    )
                } else {
                    None
                }
            };
        }

        // The host sends a press through `gadget-events`. The interface is
        // still type-checked, so a component built against another version
        // of it is refused with its name.
        optional!(shortcuts, "shortcuts");
        optional!(setting_events, "setting-events");
        optional!(tasks, "tasks");

        Ok(Self {
            lifecycle,
            gadget_events: optional!(gadget_events, "gadget-events"),
            search: optional!(search, "search"),
            messaging: optional!(messaging, "messaging"),
        })
    }
}

impl GadgetExports {
    /// Check that the component exports what its manifest declares.
    ///
    /// A `[[tasks]]` entry sends a `scheduled` event and a `[shortcuts]` entry
    /// a `shortcut` event to `gadget-events`, a settings page `stats` item
    /// asks it for rows and an `action` item sends it a `settings-action`
    /// event, and a prefix routes queries to `search`. Without the export
    /// each of them fails on every use, so the enable refuses and Settings
    /// shows which interface is missing.
    pub(crate) fn check_manifest(&self, manifest: &Manifest) -> anyhow::Result<()> {
        if !manifest.tasks.is_empty() && self.gadget_events.is_none() {
            return Err(missing_export("gadget-events")).context("the manifest declares [[tasks]]");
        }
        if !manifest.shortcuts.is_empty() && self.gadget_events.is_none() {
            return Err(missing_export("gadget-events"))
                .context("the manifest declares [shortcuts]");
        }
        let page_calls_the_gadget = manifest.settings_page.as_ref().is_some_and(|page| {
            page.sections
                .iter()
                .flat_map(|section| &section.items)
                .any(|item| matches!(item, Item::Stats { .. } | Item::Action { .. }))
        });
        if page_calls_the_gadget && self.gadget_events.is_none() {
            return Err(missing_export("gadget-events"))
                .context("the manifest declares settings page stats or action items");
        }
        if !manifest.gadget.prefixes.is_empty() && self.search.is_none() {
            return Err(missing_export("search")).context("the manifest declares prefixes");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The export interfaces of a gadget that are optional, by name.
    const OPTIONAL_EXPORTS: [&str; 6] = [
        "gadget-events",
        "setting-events",
        "shortcuts",
        "search",
        "messaging",
        "tasks",
    ];

    #[test]
    fn an_export_of_another_track_of_the_gadget_package_is_an_api_mismatch() {
        for name in [
            "torchsnap:gadget/lifecycle@0.3.0",
            "torchsnap:gadget/search@0.7.0",
            "torchsnap:gadget/tasks@0.1.0",
        ] {
            let mismatch = foreign_api_export(["wasi:cli/run@0.2.0", name]);
            assert!(mismatch.is_some(), "{name}");
        }
        let newer = foreign_api_export(["torchsnap:gadget/lifecycle@0.7.0"]).expect("newer");
        assert!(newer.to_string().contains("update Torchsnap"), "{newer}");
        let older = foreign_api_export(["torchsnap:gadget/lifecycle@0.3.0"]).expect("older");
        assert!(older.to_string().contains("rebuild"), "{older}");
    }

    #[test]
    fn exports_of_the_hosts_track_and_of_other_packages_are_no_mismatch() {
        for name in [
            "torchsnap:gadget/lifecycle@0.6.0",
            "torchsnap:gadget/lifecycle@0.6.1",
            "torchsnap:gadget/lifecycle@0.6.0-rc.1",
            "torchsnap:host/lifecycle@0.3.0",
            "xtorchsnap:gadget/lifecycle@0.3.0",
            "other:pkg/lifecycle@0.3.0",
            "wasi:cli/run@0.2.0",
        ] {
            assert!(foreign_api_export([name]).is_none(), "{name}");
        }
    }

    #[test]
    fn the_export_names_carry_the_package_and_its_version() {
        assert_eq!(
            export_name("search"),
            "torchsnap:gadget/search@0.6.0".to_owned()
        );
    }

    #[test]
    fn a_missing_export_error_names_the_interface() {
        assert_eq!(
            missing_export("shortcuts").to_string(),
            "the gadget does not export torchsnap:gadget/shortcuts@0.6.0"
        );
    }

    /// The version the host looks exports up by is the version of the
    /// WIT package it was generated from.
    #[test]
    fn the_looked_up_version_is_the_wit_package_version() {
        let wit = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../gadgets/gadget-sdk/wit/torchsnap-gadget.wit"
        ))
        .expect("the gadget package file exists");
        assert!(
            wit.contains(&format!("package {GADGET_PACKAGE}@{WIT_VERSION};")),
            "the package line of the WIT file does not match {GADGET_PACKAGE}@{WIT_VERSION}"
        );
    }

    #[test]
    fn the_optional_exports_are_the_interfaces_the_world_exports_besides_lifecycle() {
        let wit = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../gadgets/gadget-sdk/wit/torchsnap-gadget.wit"
        ))
        .expect("the gadget package file exists");
        let world = &wit[wit.find("world gadget").expect("the world exists")..];
        let mut exported: Vec<&str> = world
            .lines()
            .filter_map(|line| line.trim().strip_prefix("export "))
            .map(|name| name.trim_end_matches(';'))
            .filter(|name| *name != "lifecycle")
            .collect();
        exported.sort_unstable();
        let mut expected = OPTIONAL_EXPORTS.to_vec();
        expected.sort_unstable();
        assert_eq!(exported, expected);
    }
}
