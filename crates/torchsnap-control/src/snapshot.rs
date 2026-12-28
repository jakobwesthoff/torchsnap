// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Launcher snapshot
//
// What the `snapshot` method reports: the launcher's query, results,
// selection and views as the host sees them. `torchsnap-app` reads
// them from the launcher window.
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_manifest::{GadgetId, ItemId};

/// What the launcher shows, as the host reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LauncherSnapshot {
    pub query: String,
    pub searching: bool,
    pub results: Vec<SnapshotEntry>,
    pub selected_index: Option<usize>,
    pub inline_view: Option<SnapshotView>,
    pub inline_view_selected: bool,
    pub gadget_view: Option<SnapshotView>,
    pub content_visible: bool,
    pub input_focused: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotEntry {
    pub source: GadgetId,
    pub id: ItemId,
    pub title: String,
    pub subtitle: Option<String>,
    /// The icon as `<kind>:<value>`: `asset:<gadget>/<path>` for a file of a
    /// gadget's package, `asset:<path>` for a file of the host's icon cache,
    /// `favicon:<file>`, `template:<path>`, `heroicon:<name>` or
    /// `emoji:<text>`, and a data URL as it is. A host that has none to
    /// report leaves it out.
    #[serde(default)]
    pub icon: Option<String>,
    /// The filled action slots (`primary`, `secondary`, `copy`, `reveal`,
    /// `delete`, `open_settings`) in the order the entry lists them.
    #[serde(default)]
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotView {
    pub gadget_id: GadgetId,
    /// The view's name, or for an inline view its key.
    pub view: String,
    /// What the launcher names the view by: an inline view's title. A host
    /// that reports none leaves it out.
    #[serde(default)]
    pub title: Option<String>,
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
