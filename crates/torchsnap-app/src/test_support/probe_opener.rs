// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An [`Opener`] that tells a test which thread each call ran on, and can
//! panic.
//!
//! The call reports before it panics, so a test waits for it on the
//! receiver instead of sleeping. A test that must see the call leave the
//! test thread uses core's blocking pool and `allow_parking`.

use std::path::Path;
use std::sync::Arc;
use std::thread::ThreadId;

use futures::channel::mpsc;
use torchsnap_platform::{OpenLimit, Opener, PlatformResult};

pub struct ProbeOpener {
    seen: mpsc::UnboundedSender<ThreadId>,
    panics: bool,
}

impl ProbeOpener {
    /// A probe that returns `Ok` from every call, or panics when `panics`.
    pub fn new(panics: bool) -> (Arc<Self>, mpsc::UnboundedReceiver<ThreadId>) {
        let (seen, receiver) = mpsc::unbounded();
        (Arc::new(Self { seen, panics }), receiver)
    }

    fn call(&self) -> PlatformResult<()> {
        torchsnap_core::best_effort::discard(
            self.seen.unbounded_send(std::thread::current().id()),
            "the test may be done",
        );
        assert!(!self.panics, "the opener exploded");
        Ok(())
    }
}

impl Opener for ProbeOpener {
    fn open_url(&self, _: &str, _: &OpenLimit) -> PlatformResult<()> {
        self.call()
    }

    fn open_path(&self, _: &Path, _: &OpenLimit) -> PlatformResult<()> {
        self.call()
    }

    fn reveal_path(&self, _: &Path, _: &OpenLimit) -> PlatformResult<()> {
        self.call()
    }
}
