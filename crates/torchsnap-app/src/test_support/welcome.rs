// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeWelcome`: core's welcome state behind `WelcomePort`, with a log of
//! the calls the window made.

use std::sync::{Arc, Mutex, MutexGuard};

use torchsnap_updates::welcome::{Finish, WelcomeState};

use crate::ports::welcome::WelcomePort;

/// One call of the window, in the order it arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    ReadyToFinish(bool),
    NotReady,
    Closed,
}

#[derive(Default)]
pub struct FakeWelcome {
    state: WelcomeState,
    calls: Mutex<Vec<Call>>,
}

impl FakeWelcome {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn calls_lock(&self) -> MutexGuard<'_, Vec<Call>> {
        // A test that panicked while holding the lock has failed already.
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The window's calls so far.
    pub fn calls(&self) -> Vec<Call> {
        self.calls_lock().clone()
    }
}

impl WelcomePort for FakeWelcome {
    fn ready_to_finish(&self, automatic_checks: bool) {
        self.calls_lock()
            .push(Call::ReadyToFinish(automatic_checks));
        self.state.ready_to_finish(automatic_checks);
    }

    fn not_ready(&self) {
        self.calls_lock().push(Call::NotReady);
        self.state.not_ready();
    }

    fn finish(&self) -> Option<Finish> {
        self.state.finish()
    }

    fn launcher_shortcut_pressed(&self) -> Option<Finish> {
        self.state.launcher_shortcut_pressed()
    }

    fn may_close(&self) -> bool {
        self.state.may_close()
    }

    fn closed(&self) {
        self.calls_lock().push(Call::Closed);
        self.state.closed();
    }
}
