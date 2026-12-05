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

use crate::wasm::bindings::exports::torchsnap::gadget::{gadget_events, lifecycle, query, ui};

use crate::settings::page::Item;
use crate::wasm::manifest::{Manifest, api};

use super::into_anyhow;
use super::state::GadgetState;

/// The version in the names of the gadget package's exports. It is the
/// package version in `gadget-sdk/wit/torchsnap-gadget.wit`.
const GADGET_PACKAGE: &str = "torchsnap:gadget";
const WIT_VERSION: &str = "0.11.0";

/// The typed guests of one component.
pub(crate) struct GadgetExports {
    pub(crate) lifecycle: lifecycle::Guest,
    pub(crate) gadget_events: Option<gadget_events::Guest>,
    pub(crate) query: Option<query::Guest>,
    pub(crate) ui: Option<ui::Guest>,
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

        Ok(Self {
            lifecycle,
            gadget_events: optional!(gadget_events, "gadget-events"),
            query: optional!(query, "query"),
            ui: optional!(ui, "ui"),
        })
    }
}

impl GadgetExports {
    /// Check that the component exports what its manifest declares.
    ///
    /// A `[schedules.<id>]` table sends a `scheduled` event and a `[shortcuts]` entry
    /// a `shortcut` event to `gadget-events`, a settings page `stats` item
    /// asks it for rows and an `action` item sends it a `settings-action`
    /// event. Without the export each of them fails on every use, so the
    /// enable refuses and Settings shows which interface is missing.
    pub(crate) fn check_manifest(&self, manifest: &Manifest) -> anyhow::Result<()> {
        if !manifest.schedules.is_empty() && self.gadget_events.is_none() {
            return Err(missing_export("gadget-events"))
                .context("the manifest declares [schedules]");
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
        Ok(())
    }
}

#[cfg(test)]
#[path = "exports_tests.rs"]
mod tests;
