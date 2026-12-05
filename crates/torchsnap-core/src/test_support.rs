// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers the tests of this crate share.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::wasm::runtime::clock::Clock;

/// A clock a test moves by hand.
pub(crate) struct FakeClock {
    now: Mutex<Instant>,
}

impl FakeClock {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            now: Mutex::new(Instant::now()),
        })
    }

    pub(crate) fn advance(&self, by: Duration) {
        *self.now.lock().expect("clock lock is never poisoned") += by;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        *self.now.lock().expect("clock lock is never poisoned")
    }
}
