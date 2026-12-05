// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Launcher snapshot
//
// What the `snapshot` method reports: the launcher's query, results,
// selection and views as the host sees them. The Tauri host asks its
// frontend for them; a native launcher reads its own view state.
// =========================================================

use serde::{Deserialize, Serialize};

/// What the launcher shows, as the frontend reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct SnapshotEntry {
    pub source: String,
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotView {
    pub gadget_id: String,
    pub view: String,
}
