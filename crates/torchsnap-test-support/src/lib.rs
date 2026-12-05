// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers the tests of the Torchsnap crates share.
//!
//! Crates take this one as a dev-dependency only. The rule in
//! `torchsnap-architecture`'s `tests/architecture/dependencies.rs` fails
//! the build when a normal dependency names it.

pub mod compile_cache;
pub mod log_capture;
#[cfg(unix)]
mod read_only_dir;

use std::sync::{Mutex, MutexGuard, PoisonError};

#[cfg(unix)]
pub use read_only_dir::ReadOnlyDir;

/// Tests that resolve a console stack or expect a capture take this lock: a
/// resolution in another test would make the capture decline.
pub fn stack_serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}
