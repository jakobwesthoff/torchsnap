// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The count of the user's interactions with the launcher.
//!
//! A gadget may dismiss the launcher or show a message after a request it
//! started finished, but only while the user did nothing else since. The
//! count makes that checkable: every interaction takes the next number, a
//! call a gadget runs for the user carries the number of its interaction,
//! and an effect that comes back with an older number than the count now
//! stands at is stale.
//!
//! The count is shared between the launcher window, which numbers what the
//! user does there, and the host services, which number a gadget shortcut
//! press and judge the effects that come back from any thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use gpui::Global;
use torchsnap_core::gadgets::UserStamp;

#[derive(Clone, Default)]
pub struct InteractionCounter(Arc<AtomicU64>);

impl Global for InteractionCounter {}

impl InteractionCounter {
    /// Takes the next number for an interaction that happens now.
    pub fn bump(&self) -> UserStamp {
        UserStamp {
            value: self.0.fetch_add(1, Ordering::SeqCst) + 1,
            user_event_at: Instant::now(),
        }
    }

    /// The number of the latest interaction, 0 before the first one.
    pub fn current(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// A stamp of an interaction at this moment, for a test that needs one
/// and has no counter.
#[cfg(any(test, feature = "test-support"))]
pub fn stamp_for_test() -> UserStamp {
    InteractionCounter::default().bump()
}

#[cfg(test)]
#[path = "interaction_tests.rs"]
mod tests;
