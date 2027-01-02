// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The console records of a gadget's migrations: that they ran, and how
//! they get on when they run long.

use super::*;

/// When the console hears that a gadget's database is still opening, which
/// is its migrations running.
#[derive(Clone)]
pub(super) struct MigrationNotices {
    /// The first record.
    pub(super) first: std::time::Duration,
    /// Every record after it.
    pub(super) every: std::time::Duration,
    pub(super) timers: Arc<dyn crate::runtime::lane::Timers>,
}

impl Default for MigrationNotices {
    fn default() -> Self {
        Self {
            first: std::time::Duration::from_secs(2),
            every: std::time::Duration::from_secs(30),
            timers: Arc::new(torchsnap_base::recurring::RuntimeTimers),
        }
    }
}

/// The records of one open of a gadget's database. The timer jobs and the
/// start thread take turns under `state`: a job that fires after the open
/// ended finds `done` and writes nothing, so no "still running" record can
/// follow the closing one, and a job that is writing holds the closing
/// record back until it is written.
pub(super) struct MigrationWatch {
    pub(super) started: std::time::Instant,
    pub(super) every: std::time::Duration,
    pub(super) timers: Arc<dyn crate::runtime::lane::Timers>,
    /// Puts each record into the gadget's migration thread.
    pub(super) console: Log,
    pub(super) gadget_name: String,
    pub(super) state: Mutex<MigrationNoticeState>,
}

#[derive(Default)]
pub(super) struct MigrationNoticeState {
    done: bool,
    /// Ends the armed timer early, so its task does not sleep out the rest.
    armed: Option<crate::runtime::lane::TimerCancel>,
    written: bool,
}

/// Ends a [`MigrationWatch`] when it drops: no more records, and the armed
/// timer is cancelled.
pub(super) struct MigrationWatchEnd(pub(super) Arc<MigrationWatch>);

impl Drop for MigrationWatchEnd {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.done = true;
        if let Some(armed) = state.armed.take() {
            armed.cancel();
        }
    }
}

impl MigrationWatch {
    fn lock(&self) -> std::sync::MutexGuard<'_, MigrationNoticeState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Arms the first record `delay` from now.
    pub(super) fn arm(self: &Arc<Self>, delay: std::time::Duration) {
        let mut state = self.lock();
        self.arm_locked(&mut state, delay);
    }

    /// Arms the next record. Called with the state held, so the end of the
    /// open either sees this timer and cancels it, or this job sees `done`.
    fn arm_locked(self: &Arc<Self>, state: &mut MigrationNoticeState, delay: std::time::Duration) {
        let watch = Arc::clone(self);
        state.armed = Some(
            self.timers
                .after(delay, Box::new(move || watch.still_running())),
        );
    }

    fn still_running(self: &Arc<Self>) {
        let mut state = self.lock();
        if state.done {
            return;
        }
        state.written = true;
        torchsnap_base::record!(
            self.console,
            Info,
            "gadget.cap.sql";
            "Opening the database of {}: its migrations have run for {} s",
            self.gadget_name,
            self.started.elapsed().as_secs()
        );
        self.arm_locked(&mut state, self.every);
    }

    /// The open returned `opened`; `cut` says the start was cut meanwhile.
    pub(super) fn finish(
        &self,
        opened: &anyhow::Result<torchsnap_storage::GuestDatabase>,
        cut: bool,
    ) {
        let mut state = self.lock();
        state.done = true;
        if let Some(armed) = state.armed.take() {
            armed.cancel();
        }
        let name = &self.gadget_name;
        if let Some(migrated) = opened
            .as_ref()
            .ok()
            .and_then(|database| database.migrated())
        {
            let (from, to) = (migrated.from, migrated.to);
            if from == 0 {
                torchsnap_base::record!(
                    self.console,
                    Info,
                    "gadget.cap.sql",
                    from = from,
                    to = to;
                    "Created the gadget's database at version {to}"
                );
            } else {
                torchsnap_base::record!(
                    self.console,
                    Info,
                    "gadget.cap.sql",
                    from = from,
                    to = to;
                    "Migrated the gadget's database from version {from} to {to}"
                );
            }
        }
        if !state.written {
            return;
        }
        let took = self.started.elapsed().as_secs_f64();
        match opened {
            Ok(_) => torchsnap_base::record!(
                self.console,
                Info,
                "gadget.cap.sql";
                "The database of {name} opened after {took:.1} s"
            ),
            Err(_) if cut => torchsnap_base::record!(
                self.console,
                Info,
                "gadget.cap.sql";
                "Stopped the migrations of {name} after {took:.1} s: Torchsnap quit"
            ),
            Err(error) => torchsnap_base::record!(
                self.console,
                Warn,
                "gadget.cap.sql";
                "Opening the database of {name} failed after {took:.1} s: {error:#}"
            ),
        }
    }
}
