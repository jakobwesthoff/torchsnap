// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers the tests of this crate share.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::console::{Collector, Log};
use crate::wasm::runtime::clock::Clock;

/// Makes a directory read-only so files in it cannot be deleted, and
/// gives the permissions back when dropped so the temp dir can go.
#[cfg(unix)]
pub(crate) struct ReadOnlyDir(std::path::PathBuf);

#[cfg(unix)]
impl ReadOnlyDir {
    pub(crate) fn new(dir: std::path::PathBuf) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555))
            .expect("make the directory read-only");
        Self(dir)
    }
}

#[cfg(unix)]
impl Drop for ReadOnlyDir {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755))
            .expect("the directory is still there to make writable again");
    }
}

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

/// Tests that resolve a console stack or expect a capture take this lock: a
/// resolution in another test would make the capture decline.
pub(crate) fn stack_serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The console handle of a collector that is off, for tests that
/// do not read the records back.
pub(crate) fn quiet_console() -> Log {
    Collector::new(false).log()
}

/// The console handle of a collector that is on, and the collector to
/// read the records back from.
pub(crate) fn collecting_console() -> (Log, Collector) {
    let collector = Collector::new(true);
    (collector.log(), collector)
}
