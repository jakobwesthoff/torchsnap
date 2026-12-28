// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Global shortcut planning
//
// Before touching the OS registration, the host decides which
// shortcuts it can register at all. Every shortcut is checked on its
// own, so one missing, invalid or duplicate combo costs only that
// shortcut. The problems found here, plus the ones the OS reports
// while registering, are kept per settings key so Settings can show
// them next to the shortcut they belong to.
// =========================================================

use std::collections::BTreeMap;
use tokio::sync::watch;

pub use global_hotkey::hotkey::HotKey as Shortcut;

use torchsnap_base::error::SharedError;

/// Settings key of the launcher toggle shortcut.
pub const LAUNCHER_SETTINGS_KEY: &str = "global_shortcut";

/// A shortcut the host wants registered.
pub struct ShortcutRequest<T> {
    /// Where the combo is stored, which is also how Settings finds
    /// the problem for its row.
    pub settings_key: String,
    /// Name shown to the user when another shortcut collides with
    /// this one.
    pub label: String,
    /// The stored combo, or `None` when nothing is stored.
    pub combo: Option<String>,
    /// What pressing the shortcut does, passed through untouched.
    pub target: T,
}

/// Why a shortcut is not registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// No combo is stored for the shortcut.
    Missing,
    /// The stored combo is not a valid accelerator.
    Invalid { combo: String },
    /// A shortcut earlier in the order already has the same combo.
    TakenBy { label: String },
    /// The OS or the shortcut plugin refused to register the combo.
    Rejected { error: SharedError },
}

/// The outcome of planning: shortcuts to register in order, and
/// problems keyed by settings key.
pub struct ShortcutPlan<T> {
    pub accepted: Vec<(Shortcut, ShortcutRequest<T>)>,
    pub problems: BTreeMap<String, ShortcutProblem>,
}

/// Decide which requests can be registered. Requests are taken in the
/// given order, so an earlier request keeps a combo that a later one
/// repeats; the caller puts the launcher first, then gadgets in their
/// registration order.
pub fn plan_shortcuts<T>(requests: Vec<ShortcutRequest<T>>) -> ShortcutPlan<T> {
    let mut accepted: Vec<(Shortcut, ShortcutRequest<T>)> = Vec::new();
    let mut problems = BTreeMap::new();

    for request in requests {
        let Some(combo) = request.combo.as_deref() else {
            problems.insert(request.settings_key, ShortcutProblem::Missing);
            continue;
        };
        let Ok(shortcut) = combo.parse::<Shortcut>() else {
            let combo = combo.to_string();
            problems.insert(request.settings_key, ShortcutProblem::Invalid { combo });
            continue;
        };
        // Collisions are found on the parsed shortcut, so different
        // spellings of one combo collide too.
        if let Some((_, holder)) = accepted.iter().find(|(taken, _)| *taken == shortcut) {
            let label = holder.label.clone();
            problems.insert(request.settings_key, ShortcutProblem::TakenBy { label });
            continue;
        }
        accepted.push((shortcut, request));
    }

    ShortcutPlan { accepted, problems }
}

/// The problems of the latest registration, read by Settings.
#[derive(Default)]
pub struct ShortcutProblems(watch::Sender<BTreeMap<String, ShortcutProblem>>);

impl ShortcutProblems {
    /// Keep `problems` in place of the earlier ones. The subscribers are
    /// woken only when they differ.
    pub fn replace(&self, problems: BTreeMap<String, ShortcutProblem>) {
        self.0.send_if_modified(|current| {
            let changed = *current != problems;
            *current = problems;
            changed
        });
    }

    pub fn snapshot(&self) -> BTreeMap<String, ShortcutProblem> {
        self.0.borrow().clone()
    }

    /// The problems, now and after every change.
    pub fn subscribe(&self) -> watch::Receiver<BTreeMap<String, ShortcutProblem>> {
        self.0.subscribe()
    }
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod tests;
