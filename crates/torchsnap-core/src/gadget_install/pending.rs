// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Install, replace and uninstall operations since startup.
//!
//! The registry snapshot describes what loaded at startup and never
//! changes; the disk changes with every operation. This record bridges
//! the two until the next restart, so decisions see "installed a
//! moment ago" or "replaced a moment ago" instead of the stale startup
//! state.
//!
//! Transitions, each pinned by a test below:
//!
//! | Before | Event | After |
//! |---|---|---|
//! | none | fresh install | `Installed` |
//! | `Installed` | replace | `Installed` with the new manifest |
//! | none (registered) | replace | `Replaced` from the registered version |
//! | none (archive did not load) | replace | `Replaced` without a `previous_version` |
//! | `Replaced` | replace | `Replaced`, same `previous_version` |
//! | `Replaced` | undo | none |
//! | `Installed` | uninstall, not registered | none |
//! | any | uninstall, registered | `Uninstalled` |
//! | `Uninstalled` | fresh install | `Reinstalled` |
//! | `Reinstalled` | replace | `Reinstalled` with the new manifest |
//! | `Reinstalled` | undo | `Uninstalled` |
//! | `Uninstalled` | undo | none |
//!
//! An archive on disk that did not load at startup counts as the startup
//! archive: replacing or uninstalling it is recorded like that of a
//! registered gadget. "Uninstalled but never on disk" does not exist: an
//! id that only lived as a pending install simply has no record after
//! uninstall.

use std::collections::HashMap;

use crate::wasm::manifest::Manifest;

#[derive(Debug, Clone)]
pub enum PendingChange {
    /// An archive was published for an id that had no running gadget
    /// to replace. The manifest is the one on disk now.
    Installed { manifest: Manifest },
    /// The archive of the gadget that was on disk at startup was replaced.
    /// A gadget that loaded keeps running in `previous_version` until
    /// restart; the version of an archive that did not load is unknown
    /// (`None`). The manifest is the one on disk now.
    Replaced {
        previous_version: Option<String>,
        manifest: Manifest,
    },
    /// The gadget registered at startup was uninstalled. It keeps
    /// running until restart.
    Uninstalled,
    /// The gadget registered at startup was uninstalled and then
    /// installed again. Its data is still deleted on restart; undoing
    /// this returns to `Uninstalled`.
    Reinstalled { manifest: Manifest },
}

impl PendingChange {
    /// The manifest of the archive currently on disk, if any.
    pub fn manifest(&self) -> Option<&Manifest> {
        match self {
            PendingChange::Installed { manifest }
            | PendingChange::Replaced { manifest, .. }
            | PendingChange::Reinstalled { manifest } => Some(manifest),
            PendingChange::Uninstalled => None,
        }
    }
}

/// What the settings panel needs to know about a gadget's pending
/// change: enough to show "Removed on restart" instead of offering
/// the uninstall again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PendingKind {
    Installed,
    Replaced,
    Uninstalled,
    Reinstalled,
}

#[derive(Debug, Default)]
pub struct PendingChanges {
    changes: HashMap<String, PendingChange>,
}

impl PendingChanges {
    pub fn get(&self, gadget_id: &str) -> Option<&PendingChange> {
        self.changes.get(gadget_id)
    }

    pub fn record_install(&mut self, gadget_id: &str, manifest: Manifest) {
        let change = match self.changes.get(gadget_id) {
            Some(PendingChange::Uninstalled) => PendingChange::Reinstalled { manifest },
            _ => PendingChange::Installed { manifest },
        };
        self.changes.insert(gadget_id.to_string(), change);
    }

    /// Record that the archive for `gadget_id` was swapped for one with
    /// `manifest`. `previous_version` is the version being replaced, or
    /// `None` for an archive that did not load; it is kept only when
    /// nothing was replaced yet in this session, so it always names what
    /// actually runs until restart.
    pub fn record_replace(
        &mut self,
        gadget_id: &str,
        previous_version: Option<&str>,
        manifest: Manifest,
    ) {
        let change = match self.changes.remove(gadget_id) {
            Some(PendingChange::Installed { .. }) => PendingChange::Installed { manifest },
            Some(PendingChange::Reinstalled { .. }) => PendingChange::Reinstalled { manifest },
            Some(PendingChange::Replaced {
                previous_version, ..
            }) => PendingChange::Replaced {
                previous_version,
                manifest,
            },
            None | Some(PendingChange::Uninstalled) => PendingChange::Replaced {
                previous_version: previous_version.map(str::to_owned),
                manifest,
            },
        };
        self.changes.insert(gadget_id.to_string(), change);
    }

    /// Record an uninstall. `registered` says whether the gadget was
    /// loaded at startup: such a gadget still runs and is remembered
    /// as `Uninstalled`, while an id that only ever existed as a
    /// pending install goes back to having no record at all.
    pub fn record_uninstall(&mut self, gadget_id: &str, registered: bool) {
        if registered {
            self.changes
                .insert(gadget_id.to_string(), PendingChange::Uninstalled);
        } else {
            self.changes.remove(gadget_id);
        }
    }

    /// The gadgets whose archive was written or replaced in this
    /// session, with the manifest of what is on disk now.
    pub fn manifests(&self) -> impl Iterator<Item = (&str, &Manifest)> {
        self.changes
            .iter()
            .filter_map(|(id, change)| Some((id.as_str(), change.manifest()?)))
    }

    /// The ids uninstalled in this session.
    pub fn uninstalled(&self) -> impl Iterator<Item = &str> {
        self.changes
            .iter()
            .filter(|(_, change)| matches!(change, PendingChange::Uninstalled))
            .map(|(id, _)| id.as_str())
    }

    /// The kind of every recorded change, keyed by gadget id.
    pub fn overview(&self) -> HashMap<String, PendingKind> {
        self.changes
            .iter()
            .map(|(id, change)| {
                let kind = match change {
                    PendingChange::Installed { .. } => PendingKind::Installed,
                    PendingChange::Replaced { .. } => PendingKind::Replaced,
                    PendingChange::Uninstalled => PendingKind::Uninstalled,
                    PendingChange::Reinstalled { .. } => PendingKind::Reinstalled,
                };
                (id.clone(), kind)
            })
            .collect()
    }

    /// Drop the record, used when undo restored the startup state.
    pub fn forget(&mut self, gadget_id: &str) {
        self.changes.remove(gadget_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: &str) -> Manifest {
        Manifest::parse(&format!(
            r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "{version}"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            "#
        ))
        .expect("test manifest parses")
    }

    fn version_on_disk(pending: &PendingChanges) -> Option<String> {
        pending
            .get("weather")
            .and_then(PendingChange::manifest)
            .map(|m| m.gadget.version.clone())
    }

    #[test]
    fn fresh_install_is_recorded_with_its_manifest() {
        let mut pending = PendingChanges::default();

        pending.record_install("weather", manifest("1.0.0"));

        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Installed { .. })
        ));
        assert_eq!(version_on_disk(&pending).as_deref(), Some("1.0.0"));
    }

    #[test]
    fn replacing_a_pending_install_stays_an_install() {
        let mut pending = PendingChanges::default();
        pending.record_install("weather", manifest("1.0.0"));

        pending.record_replace("weather", Some("1.0.0"), manifest("1.1.0"));

        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Installed { .. })
        ));
        assert_eq!(version_on_disk(&pending).as_deref(), Some("1.1.0"));
    }

    #[test]
    fn replacing_a_registered_gadget_remembers_the_running_version() {
        let mut pending = PendingChanges::default();

        pending.record_replace("weather", Some("1.0.0"), manifest("1.1.0"));

        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Replaced { previous_version, .. }) if previous_version.as_deref() == Some("1.0.0")
        ));
        assert_eq!(version_on_disk(&pending).as_deref(), Some("1.1.0"));
    }

    #[test]
    fn a_second_replace_keeps_the_running_version() {
        let mut pending = PendingChanges::default();
        pending.record_replace("weather", Some("1.0.0"), manifest("1.1.0"));

        pending.record_replace("weather", Some("1.1.0"), manifest("1.2.0"));

        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Replaced { previous_version, .. }) if previous_version.as_deref() == Some("1.0.0")
        ));
        assert_eq!(version_on_disk(&pending).as_deref(), Some("1.2.0"));
    }

    #[test]
    fn replacing_an_archive_that_did_not_load_remembers_no_running_version() {
        let mut pending = PendingChanges::default();

        pending.record_replace("weather", None, manifest("1.1.0"));
        pending.record_replace("weather", None, manifest("1.2.0"));

        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Replaced {
                previous_version: None,
                ..
            })
        ));
        assert_eq!(version_on_disk(&pending).as_deref(), Some("1.2.0"));
    }

    #[test]
    fn forgetting_a_replace_removes_the_record() {
        let mut pending = PendingChanges::default();
        pending.record_replace("weather", Some("1.0.0"), manifest("1.1.0"));

        pending.forget("weather");

        assert!(pending.get("weather").is_none());
    }

    #[test]
    fn uninstalling_a_pending_install_removes_the_record() {
        let mut pending = PendingChanges::default();
        pending.record_install("weather", manifest("1.0.0"));

        pending.record_uninstall("weather", false);

        assert!(pending.get("weather").is_none());
    }

    #[test]
    fn uninstalling_a_registered_gadget_is_remembered() {
        for before in [None, Some("replaced")] {
            let mut pending = PendingChanges::default();
            if before.is_some() {
                pending.record_replace("weather", Some("1.0.0"), manifest("1.1.0"));
            }

            pending.record_uninstall("weather", true);

            assert!(matches!(
                pending.get("weather"),
                Some(PendingChange::Uninstalled)
            ));
            assert_eq!(version_on_disk(&pending), None);
        }
    }

    /// Undoing a reinstall has to return to "uninstalled", not to the
    /// version that loaded at startup, so the state stays distinct
    /// from a plain install.
    #[test]
    fn reinstalling_after_uninstall_is_recorded_as_a_reinstall() {
        let mut pending = PendingChanges::default();
        pending.record_uninstall("weather", true);

        pending.record_install("weather", manifest("1.0.0"));

        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Reinstalled { .. })
        ));
        assert_eq!(pending.overview()["weather"], PendingKind::Reinstalled);
    }

    #[test]
    fn replacing_a_reinstall_stays_a_reinstall() {
        let mut pending = PendingChanges::default();
        pending.record_uninstall("weather", true);
        pending.record_install("weather", manifest("1.0.0"));

        pending.record_replace("weather", Some("1.0.0"), manifest("1.1.0"));

        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Reinstalled { .. })
        ));
        assert_eq!(version_on_disk(&pending).as_deref(), Some("1.1.0"));
    }

    /// A registered gadget that was uninstalled, reinstalled and
    /// uninstalled again is still running from startup, so it has to
    /// end up as `Uninstalled`, not forgotten.
    #[test]
    fn uninstalling_a_reinstalled_registered_gadget_returns_to_uninstalled() {
        let mut pending = PendingChanges::default();
        pending.record_uninstall("weather", true);
        pending.record_install("weather", manifest("1.0.0"));

        pending.record_uninstall("weather", true);

        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Uninstalled)
        ));
    }

    #[test]
    fn the_overview_reports_each_recorded_kind() {
        let mut pending = PendingChanges::default();
        pending.record_install("weather", manifest("1.0.0"));
        pending.record_replace("calendar", Some("1.0.0"), manifest("1.1.0"));
        pending.record_uninstall("zerotier", true);

        let overview = pending.overview();

        assert_eq!(overview.len(), 3);
        assert_eq!(overview["weather"], PendingKind::Installed);
        assert_eq!(overview["calendar"], PendingKind::Replaced);
        assert_eq!(overview["zerotier"], PendingKind::Uninstalled);
        assert_eq!(
            serde_json::to_value(overview["zerotier"]).expect("serializes"),
            "uninstalled"
        );
    }
}
