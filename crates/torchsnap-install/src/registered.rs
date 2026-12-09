// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snapshot of the gadgets registered at startup.
//!
//! The `GadgetHost` slot list is frozen once startup finishes, so a
//! copy taken then stays accurate for the whole process lifetime.
//! Install decisions read this copy instead of the host, which keeps
//! them independent of the host's runtime.

use std::collections::HashMap;
use std::sync::Arc;

use torchsnap_gadget_manifest::{GadgetId, Manifest};
use torchsnap_gadget_services::gadget_source::source::{GadgetSource, GadgetSourceKind};
use torchsnap_gadget_services::host_api::gadget_name::ProtectedName;

/// How a gadget id was registered at startup.
#[derive(Debug, Clone)]
pub enum Registration {
    Builtin,
    System,
    Dev,
    /// A user-installed gadget. Replacing it compares against this
    /// manifest; `is_directory` marks the hand-placed directory form,
    /// which install never writes and never replaces.
    User {
        manifest: Box<Manifest>,
        is_directory: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct RegisteredGadgets {
    entries: HashMap<GadgetId, Registration>,
    /// The display name of every gadget with a source at startup, by id:
    /// the user's gadgets and the bundled and development ones.
    names: HashMap<GadgetId, String>,
    /// The ids of the gadgets that ship with the app, whether or not
    /// they loaded.
    bundled_ids: Vec<GadgetId>,
    /// The display names reserved for the gadgets that ship with the app,
    /// whether or not each loaded.
    bundled_names: Vec<ProtectedName>,
}

impl RegisteredGadgets {
    pub fn from_entries(entries: impl IntoIterator<Item = (GadgetId, Registration)>) -> Self {
        let entries: HashMap<GadgetId, Registration> = entries.into_iter().collect();
        let names = entries
            .iter()
            .filter_map(|(id, registration)| match registration {
                Registration::User { manifest, .. } => {
                    Some((id.clone(), manifest.gadget.name.clone()))
                }
                _ => None,
            })
            .collect();
        Self {
            entries,
            names,
            bundled_ids: Vec::new(),
            bundled_names: Vec::new(),
        }
    }

    /// The ids reserved for the gadgets that ship with the app.
    #[must_use]
    pub fn with_bundled_ids(self, bundled_ids: Vec<GadgetId>) -> Self {
        Self {
            bundled_ids,
            ..self
        }
    }

    /// The display names the loader reserved for the gadgets that ship
    /// with the app.
    #[must_use]
    pub fn with_bundled_names(self, bundled_names: Vec<ProtectedName>) -> Self {
        Self {
            bundled_names,
            ..self
        }
    }

    /// The display names reserved for the gadgets that ship with the app,
    /// also that of a bundled gadget that failed to load and so has no
    /// registration.
    pub fn bundled_names(&self) -> &[ProtectedName] {
        &self.bundled_names
    }

    /// The ids reserved for the gadgets that ship with the app, also
    /// those of a bundled gadget that failed to load and so has no
    /// registration.
    pub fn bundled_ids(&self) -> &[GadgetId] {
        &self.bundled_ids
    }

    /// The display name of every gadget registered at startup, by id.
    pub fn names(&self) -> impl Iterator<Item = (&GadgetId, &str)> {
        self.names.iter().map(|(id, name)| (id, name.as_str()))
    }

    /// Build the snapshot from the host's source kinds and the loaded
    /// WASM sources. A user gadget always comes from a WASM source; if
    /// one is missing from the source map it did not load, so it is
    /// left out rather than registered without a manifest.
    pub fn from_host(
        kinds: HashMap<GadgetId, GadgetSourceKind>,
        sources: &HashMap<GadgetId, Arc<dyn GadgetSource>>,
    ) -> Self {
        let names: HashMap<GadgetId, String> = kinds
            .keys()
            .filter_map(|id| Some((id.clone(), sources.get(id)?.manifest().gadget.name.clone())))
            .collect();
        let entries = kinds.into_iter().filter_map(|(id, kind)| {
            let registration = match kind {
                GadgetSourceKind::Builtin => Registration::Builtin,
                GadgetSourceKind::System => Registration::System,
                GadgetSourceKind::Dev => Registration::Dev,
                GadgetSourceKind::User => {
                    let source = sources.get(&id)?;
                    Registration::User {
                        manifest: Box::new(source.manifest().clone()),
                        is_directory: source.root_path().is_dir(),
                    }
                }
            };
            Some((id, registration))
        });
        Self {
            names,
            ..Self::from_entries(entries)
        }
    }

    pub fn get(&self, gadget_id: &GadgetId) -> Option<&Registration> {
        self.entries.get(gadget_id)
    }
}

#[cfg(test)]
#[path = "registered_tests.rs"]
mod tests;
