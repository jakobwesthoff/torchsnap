// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Rows for a stand-in backend as the host hands them over, and read back.

use std::sync::Arc;

use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_services::host_api::commands::types as core_types;
use torchsnap_ui_kit::{Action, Actions, Slot};

use crate::ports::launcher::{Hits, SourcedEntry};

/// `rows` as one source's answer. The commands are empty, as a stand-in
/// runs nothing by them.
pub fn answered(rows: Vec<SourcedEntry>) -> Arc<Hits> {
    Arc::new(Hits::answered(rows.into_iter().map(core_row).collect()))
}

/// Every row of `hits` as the launcher reads it.
pub fn rows(hits: &Hits) -> Vec<SourcedEntry> {
    (0..hits.len())
        .map(|at| SourcedEntry::of(hits, at))
        .collect()
}

fn core_row(row: SourcedEntry) -> core_types::SourcedEntry {
    let mut actions = Actions::new();
    for filled in row.actions {
        let mut action = Action::new(String::new());
        action.label = filled.label;
        action.destructive = filled.destructive;
        let slot = match filled.slot {
            Slot::Primary => &mut actions.primary,
            Slot::Secondary => &mut actions.secondary,
            Slot::Copy => &mut actions.copy,
            Slot::Reveal => &mut actions.reveal,
            Slot::Delete => &mut actions.delete,
            Slot::OpenSettings => &mut actions.open_settings,
        };
        *slot = Some(action);
    }
    core_types::SourcedEntry::new(
        row.source,
        core_types::ScoredEntry {
            id: row.id,
            title: row.title,
            subtitle: row.subtitle,
            icon: row.icon,
            score: row.score,
            title_positions: Utf16Positions(row.title_positions),
            subtitle_positions: Utf16Positions(row.subtitle_positions),
            actions,
        },
    )
}
