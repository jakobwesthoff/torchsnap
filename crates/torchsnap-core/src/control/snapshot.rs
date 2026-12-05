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

/// What the launcher shows, as the host reports it.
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
    /// The icon as `<kind>:<value>`: `asset:<path>`, `heroicon:<name>` or
    /// `emoji:<text>`. A host that has none to report leaves it out.
    #[serde(default)]
    pub icon: Option<String>,
    /// The filled action slots (`primary`, `secondary`, `copy`, `reveal`,
    /// `delete`, `open_settings`) in the order the entry lists them.
    #[serde(default)]
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotView {
    pub gadget_id: String,
    /// The view's name, or for an inline view its key.
    pub view: String,
    /// What the launcher names the view by: an inline view's title. A host
    /// that reports none leaves it out.
    #[serde(default)]
    pub title: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_reports_its_title_in_camel_case() {
        let view = SnapshotView {
            gadget_id: "calculator".into(),
            view: "result".into(),
            title: Some("4".into()),
        };
        assert_eq!(
            serde_json::to_value(&view).expect("a view serializes"),
            serde_json::json!({"gadgetId": "calculator", "view": "result", "title": "4"})
        );
    }

    #[test]
    fn a_view_from_a_host_that_sends_no_title_reads_as_none() {
        let view: SnapshotView =
            serde_json::from_value(serde_json::json!({"gadgetId": "g", "view": "v"}))
                .expect("a view without a title deserializes");
        assert_eq!(view.title, None);
    }
}
