// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Welcome state
//
// The welcome window introduces Torchsnap and asks the few questions
// that matter on the first day: the shortcut, launch at login and
// automatic update checks. It opens at startup while the stored
// revision is lower than `WELCOME_REVISION`, and from Settings on
// request.
//
// The window cannot be closed before its last step. That step finishes
// the welcome in two ways: pressing the launcher shortcut, or the
// "Open the launcher" button for when the shortcut does not fire.
// Finishing stores the update answer and the revision. Quitting
// before that stores nothing, so the welcome opens again at the next
// start.
//
// This module holds the state and the rules. Windows, the launcher
// and the update scheduler belong to the host: it asks `finish` what
// to do and carries it out.
// =========================================================

use std::sync::Mutex;
use std::time::Duration;

use anyhow::Context;
use serde_json::Value;

use torchsnap_base::settings::SettingsStore;

/// Bumped when the welcome changes enough to be shown again to
/// everyone who saw an earlier one.
pub const WELCOME_REVISION: u64 = 1;

/// Settings key of the revision the user last finished.
pub const SEEN_REVISION_KEY: &str = "welcome.seen_revision";

/// The welcome answers the updater's automatic-check switch for the
/// user, so it writes the key the update state machine reads.
pub use crate::state::AUTOMATIC_CHECKS_KEY;

/// Pause between finishing the welcome and the first automatic update
/// check, so an update window does not jump in right as the launcher
/// opens.
pub const FIRST_CHECK_DELAY: Duration = Duration::from_secs(60);

/// Whether the welcome has to be shown, from the stored revision. A
/// missing or malformed value counts as never seen.
pub fn welcome_due(stored: Option<&Value>) -> bool {
    stored
        .and_then(Value::as_u64)
        .is_none_or(|seen| seen < WELCOME_REVISION)
}

/// What finishing the welcome asks of the host, besides the settings
/// that `store` writes.
#[derive(Debug, PartialEq, Eq)]
pub struct Finish {
    pub automatic_checks: bool,
}

impl Finish {
    /// Write the update answer and the seen revision and save the
    /// store.
    pub fn store(&self, settings: &dyn SettingsStore) -> anyhow::Result<()> {
        settings.set(AUTOMATIC_CHECKS_KEY, Value::Bool(self.automatic_checks));
        settings.set(SEEN_REVISION_KEY, Value::from(WELCOME_REVISION));
        settings.save().context("save the welcome answers")
    }

    /// How long the host waits before the first automatic update
    /// check; none when the user turned checks off.
    pub fn first_check_delay(&self) -> Option<Duration> {
        self.automatic_checks.then_some(FIRST_CHECK_DELAY)
    }
}

/// The window's progress, as far as the host needs it.
#[derive(Debug, Default)]
struct Progress {
    /// Set while the window shows its last step, with the update
    /// answer from the step before. Only then can it be finished.
    ready: Option<bool>,
    /// Set by finishing, so the close that follows is let through.
    finishing: bool,
}

#[derive(Default)]
pub struct WelcomeState {
    progress: Mutex<Progress>,
}

impl WelcomeState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress
            .lock()
            .expect("welcome state lock is never poisoned")
    }

    /// Whether the welcome has to be shown at startup.
    pub fn is_due(&self, settings: &dyn SettingsStore) -> bool {
        welcome_due(settings.get(SEEN_REVISION_KEY).as_ref())
    }

    /// The last step is showing, with the answer to automatic updates.
    pub fn ready_to_finish(&self, automatic_checks: bool) {
        self.lock().ready = Some(automatic_checks);
    }

    /// The user went back from the last step.
    pub fn not_ready(&self) {
        self.lock().ready = None;
    }

    /// Finish, if the last step is showing. `None` otherwise.
    pub fn finish(&self) -> Option<Finish> {
        let mut progress = self.lock();
        let automatic_checks = progress.ready.take()?;
        progress.finishing = true;
        Some(Finish { automatic_checks })
    }

    /// The launcher shortcut was pressed. On the last step this
    /// finishes the welcome, and `Some` tells the host that the press
    /// is consumed: it must not toggle the launcher on top of it.
    /// Anywhere else the press is a normal one (`None`).
    pub fn launcher_shortcut_pressed(&self) -> Option<Finish> {
        self.finish()
    }

    /// Whether the welcome window may close now.
    pub fn may_close(&self) -> bool {
        self.lock().finishing
    }

    /// The window is gone; a reopened one starts over.
    pub fn closed(&self) {
        *self.lock() = Progress::default();
    }
}

#[cfg(test)]
#[path = "welcome_tests.rs"]
mod tests;
