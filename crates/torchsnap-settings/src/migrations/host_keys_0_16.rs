// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Host keys of 0.16
//
// Torchsnap 0.16 stored its own settings under camelCase keys. They are
// snake_case now, with the dotted prefix kept.
// =========================================================

use super::{Entries, rename_key};

const RENAMES: &[(&str, &str)] = &[
    ("globalShortcut", "global_shortcut"),
    ("controlChannel.enabled", "control_channel.enabled"),
    ("mascotMode", "mascot_mode"),
    ("randomMascots", "random_mascots"),
    ("showNsfwMascots", "show_nsfw_mascots"),
    ("showInDock", "show_in_dock"),
    (
        "websiteMetadata.cacheTtlDays",
        "website_metadata.cache_ttl_days",
    ),
    ("updates.automaticChecks", "updates.automatic_checks"),
    ("updates.lastCheck", "updates.last_check"),
    ("updates.skippedVersion", "updates.skipped_version"),
    (
        "launcher.confirmDestructive",
        "launcher.confirm_destructive",
    ),
    ("logFile.level", "log_file.level"),
    ("welcome.seenRevision", "welcome.seen_revision"),
    ("devConsole.enabled", "dev_console.enabled"),
];

pub(super) fn run(entries: &mut Entries) -> bool {
    RENAMES.iter().fold(false, |changed, (old, new)| {
        rename_key(entries, old, new) || changed
    })
}

#[cfg(test)]
#[path = "host_keys_0_16_tests.rs"]
mod tests;
