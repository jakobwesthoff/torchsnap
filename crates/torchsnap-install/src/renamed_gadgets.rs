// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Moving what a profile keeps under the old id of a renamed gadget to
//! its new id, the counterpart of the uninstall cleanup: the same state,
//! moved instead of deleted. Why gadgets were renamed and why nothing
//! joins the table is on `torchsnap_base::renamed_gadgets`.

use anyhow::Context;

use super::paths::InstallPaths;
use torchsnap_base::renamed_gadgets::RENAMED_GADGETS;
use torchsnap_base::settings::store::SettingsStore;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;

/// Moves what the host keeps for each old id of `RENAMED_GADGETS` to the
/// new id: the usage history, the state tree and the settings. The
/// compiled code of the old id is deleted, as the next load builds it
/// again. Returns the old ids whose state moved, in the table's order.
///
/// Runs at start after `process_uninstall_markers`, so an uninstall of an
/// old id that the last session began deletes that gadget's state instead
/// of moving it. Every step skips what is already done, and the old
/// settings keys leave `settings.json` last: while one is there, the next
/// start takes the gadget again and finishes a start that stopped half
/// way. Where both ids hold state, the new id's wins: its state tree stays
/// and the old one is left where it is, its settings keep their values
/// and the old keys go, and the usage events of both are merged.
pub fn move_renamed_gadgets(
    paths: &InstallPaths,
    settings: &dyn SettingsStore,
) -> anyhow::Result<Vec<GadgetId>> {
    let renames: Vec<(GadgetId, GadgetId)> = RENAMED_GADGETS
        .iter()
        .map(|(old, new)| {
            (
                GadgetId::new(old).expect("a test checks every id of the table"),
                GadgetId::new(new).expect("a test checks every id of the table"),
            )
        })
        .collect();

    // The usage history moves first, for every gadget at once. A native
    // gadget can have a history without a state tree or a saved setting,
    // so the history does not wait for either. A start that stops after
    // this step finds the history moved and does the rest.
    let history_moved = FrecencyStore::rename_gadgets(&paths.app_data_dir, &renames)
        .context("move the usage history to the new gadget ids")?;

    let mut moved = Vec::new();
    let mut keys_moved = false;
    for (old, new) in renames {
        let old_keys = gadget_keys(settings, &old);
        let compiled = paths.compile_cache(&old);
        let compiled_removed = compiled.exists();
        if compiled_removed {
            std::fs::remove_dir_all(&compiled)
                .with_context(|| format!("remove the compiled code of `{old}`"))?;
        }
        let old_home = paths.home(&old);
        let new_home = paths.home(&new);
        let home_moved = old_home.exists() && !new_home.exists();
        if home_moved {
            std::fs::rename(&old_home, &new_home)
                .with_context(|| format!("move the gadget-home directory of `{old}` to `{new}`"))?;
        }
        for key in &old_keys {
            move_key(settings, key, &renamed_key(key, &old, &new));
        }

        // An old tree left beside the new one is found again at every
        // start; the id counts only when something moved.
        let history = history_moved.contains(&old);
        if home_moved || compiled_removed || !old_keys.is_empty() || history {
            moved.push(old);
        }
        keys_moved |= !old_keys.is_empty();
    }

    if keys_moved {
        settings
            .save()
            .context("save the settings under the new gadget ids")?;
    }
    Ok(moved)
}

/// The keys the host writes for `gadget_id`, `enabled.<id>` and
/// `gadgets.<id>.*`. The prefix ends in its dot, so a key of
/// `calculator-pro` is not one of `calculator`'s.
fn gadget_keys(settings: &dyn SettingsStore, gadget_id: &GadgetId) -> Vec<String> {
    let enabled_key = format!("enabled.{gadget_id}");
    let prefix = format!("gadgets.{gadget_id}.");
    settings
        .keys()
        .into_iter()
        .filter(|key| *key == enabled_key || key.starts_with(&prefix))
        .collect()
}

/// `key` of the gadget `old` under the gadget `new`.
fn renamed_key(key: &str, old: &GadgetId, new: &GadgetId) -> String {
    match key.strip_prefix("enabled.") {
        Some(_) => format!("enabled.{new}"),
        None => {
            let rest = key
                .strip_prefix(&format!("gadgets.{old}."))
                .expect("`gadget_keys` returns only keys of these two shapes");
            format!("gadgets.{new}.{rest}")
        }
    }
}

/// Moves the value of `from` to `to` and deletes `from`. A value `to`
/// already holds stays.
fn move_key(settings: &dyn SettingsStore, from: &str, to: &str) {
    if settings.get(to).is_none()
        && let Some(value) = settings.get(from)
    {
        settings.set(to, value);
    }
    settings.delete(from);
}

#[cfg(test)]
#[path = "renamed_gadgets_tests.rs"]
mod tests;
