// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// ClipboardCap
//
// Write-only clipboard capability. The writer closure wraps
// the platform clipboard API. Read access is intentionally
// not exposed — see the `clipboard` interface doc in the
// WIT file.
// =========================================================

use crate::host::HostError;

#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    #[error("clipboard backend failure")]
    BackendFailure(#[source] HostError),
}

impl ClipboardError {
    /// The text of the WIT variant's payload. The host's chain is part
    /// of it, so a gadget sees what the clipboard backend reported.
    pub fn guest_message(&self) -> String {
        match self {
            Self::BackendFailure(error) => format!("write to clipboard: {}", error.reported()),
        }
    }
}

/// Platform clipboard write function: takes the text to write,
/// returns the host's error on failure.
type ClipboardWriter = Box<dyn Fn(&str) -> Result<(), HostError> + Send + Sync>;

pub struct ClipboardCap {
    writer: ClipboardWriter,
}

impl ClipboardCap {
    pub fn new(writer: ClipboardWriter) -> Self {
        Self { writer }
    }

    pub fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
        (self.writer)(text).map_err(ClipboardError::BackendFailure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn write_text_calls_through_to_writer() {
        let call_count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&call_count);
        let cap = ClipboardCap::new(Box::new(move |text| {
            counter.fetch_add(1, Ordering::Relaxed);
            assert_eq!(text, "hello");
            Ok(())
        }));
        cap.write_text("hello").expect("should succeed");
        assert_eq!(call_count.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn write_text_propagates_writer_error() {
        let cap = ClipboardCap::new(Box::new(|_| {
            Err(HostError::Clipboard("backend broke".into()))
        }));
        let err = cap.write_text("anything").unwrap_err();
        assert!(matches!(err, ClipboardError::BackendFailure(_)));
        assert!(err.guest_message().contains("backend broke"));
    }

    #[test]
    fn a_failing_backend_reads_to_a_gadget_as_its_whole_chain_after_a_fixed_prefix() {
        #[derive(Debug, thiserror::Error)]
        #[error("pasteboard busy")]
        struct Busy(#[source] std::io::Error);
        let cap = ClipboardCap::new(Box::new(|_| {
            Err(HostError::Clipboard(Box::new(Busy(std::io::Error::other(
                "locked by another app",
            )))))
        }));

        let error = cap.write_text("anything").expect_err("the backend fails");

        assert_eq!(
            error.guest_message(),
            "write to clipboard: pasteboard busy: locked by another app"
        );
    }

    #[test]
    fn error_display_includes_message() {
        let err = ClipboardError::BackendFailure(HostError::Clipboard("test error".into()));
        assert!(err.guest_message().contains("test error"));
    }

    #[test]
    fn a_failing_backend_reaches_the_guest_as_write_to_clipboard_and_the_host_chain() {
        use crate::wasm::bindings::torchsnap::host::clipboard::ClipboardError as Wit;

        let cap = ClipboardCap::new(Box::new(|_| {
            Err(HostError::Clipboard(Box::new(std::io::Error::other(
                "pasteboard busy",
            ))))
        }));

        let error = cap.write_text("anything").expect_err("the backend fails");

        match Wit::from(error) {
            Wit::Other(message) => {
                assert_eq!(message, "write to clipboard: pasteboard busy");
            }
            other => panic!("a backend failure is `other`, not {other:?}"),
        }
    }

    #[test]
    fn a_failing_backend_keeps_the_host_error_as_its_source() {
        let cap = ClipboardCap::new(Box::new(|_| {
            Err(HostError::Clipboard("backend broke".into()))
        }));

        let error = cap.write_text("anything").expect_err("the backend fails");

        assert!(
            crate::error::find_source::<HostError>(&error).is_some(),
            "{error:?} has no HostError among its sources"
        );
    }
}
