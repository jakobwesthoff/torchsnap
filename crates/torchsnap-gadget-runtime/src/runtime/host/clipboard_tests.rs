// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bindings::torchsnap::host::clipboard::{ClipboardError as Wit, Host};

use super::super::test_support::{OP, edit_caps, failures, state_with_console};
use super::*;
use torchsnap_base::console::Collector;
use torchsnap_gadget_services::caps::ClipboardCap;
use torchsnap_gadget_services::host_api::host::HostError;

fn state_whose_clipboard_fails(collector: &Collector) -> GadgetState {
    let mut state = state_with_console(collector);
    edit_caps(&mut state, |caps| {
        caps.clipboard = Some(std::sync::Arc::new(ClipboardCap::new(Box::new(|_, _| {
            Err(HostError::Clipboard(Box::new(std::io::Error::other(
                "pasteboard busy",
            ))))
        }))));
    });
    state
}

#[test]
fn a_failed_write_reaches_the_gadget_as_before_and_the_host_keeps_the_chain() {
    let collector = Collector::new(true);
    let mut state = state_whose_clipboard_fails(&collector);

    let error = state
        .write_text("text".into())
        .expect_err("the backend fails");

    let Wit::Other(message) = error else {
        panic!("a backend failure is `other`, not {error:?}");
    };
    assert_eq!(message, "write to clipboard: pasteboard busy");
    let records = failures(&collector, "gadget.cap.clipboard");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "write_text failed: clipboard backend failure: write to the clipboard: pasteboard busy"
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn a_write_that_succeeds_leaves_no_failure_record() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);
    edit_caps(&mut state, |caps| {
        caps.clipboard = Some(std::sync::Arc::new(ClipboardCap::new(Box::new(|_, _| {
            Ok(())
        }))));
    });

    state.write_text("text".into()).expect("the write works");

    assert!(failures(&collector, "gadget.cap.clipboard").is_empty());
}

#[test]
fn a_failed_write_with_the_console_off_writes_nothing() {
    let collector = Collector::new(false);
    let mut state = state_whose_clipboard_fails(&collector);

    state
        .write_text("text".into())
        .expect_err("the backend fails");

    assert_eq!(collector.len(), 0);
}

#[test]
fn a_clipboard_backend_failure_reaches_the_guest_as_other_with_its_guest_message() {
    let error = ClipboardCapError::BackendFailure(HostError::Clipboard(Box::new(
        std::io::Error::other("pasteboard busy"),
    )));
    let message = error.guest_message();

    assert!(matches!(Wit::from(error), Wit::Other(text) if text == message));
    assert_eq!(message, "write to clipboard: pasteboard busy");
}
