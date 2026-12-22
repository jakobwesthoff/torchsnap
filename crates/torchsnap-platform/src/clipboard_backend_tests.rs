// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::error::Error as _;
use std::sync::atomic::{AtomicBool, Ordering};

use torchsnap_clipboard::ClipboardError;

use super::*;

/// A backend that refuses everything and notes a hand-off.
#[derive(Default)]
struct Refusing {
    handed_off: AtomicBool,
}

impl torchsnap_clipboard::Clipboard for Refusing {
    fn watch(&self, _: OnChange) -> Result<WatchHandle, ClipboardError> {
        Err(ClipboardError::ThreadStart(std::io::Error::other("full")))
    }

    fn write(&self, _: Vec<ClipContent>, _: &WriteMarks) -> Result<(), ClipboardError> {
        Err(ClipboardError::NothingToWrite)
    }

    fn hand_off(&self, _: Duration) {
        self.handed_off.store(true, Ordering::SeqCst);
    }
}

#[test]
fn a_refusal_names_the_operation_and_keeps_its_cause() {
    let backend = Backend(Refusing::default());

    let watch = backend.watch(Box::new(|_| ())).expect_err("refused");
    let write = backend
        .write(Vec::new(), &WriteMarks::default())
        .expect_err("refused");

    assert_eq!(watch.to_string(), "Clipboard::watch failed");
    assert_eq!(write.to_string(), "Clipboard::write failed");
    assert_eq!(
        write.source().map(ToString::to_string).as_deref(),
        Some("there is nothing to write")
    );
}

/// The trait's own `hand_off` does nothing, so a wrapper that lacks the
/// method would lose the hand-off without an error.
#[test]
fn a_hand_off_reaches_the_backend() {
    let backend = Backend(Refusing::default());
    backend.hand_off(Duration::from_secs(1));
    assert!(backend.0.handed_off.load(Ordering::SeqCst));
}
