// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::test_support::{
    OP, assert_needs_a_recent_user_action, edit_caps, failures, stamp_aged, state_with_console,
};
use super::*;
use crate::bindings::torchsnap::host::clipboard::{ClipboardError as Wit, Host};
use std::time::Duration;
use torchsnap_base::console::Collector;
use torchsnap_base::console::testing::quiet_console;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::ClipboardCap;
use torchsnap_gadget_services::host_api::host::HostError;

const BOUNDS_GADGET_WASM: &[u8] =
    include_bytes!("../../../tests/fixtures/bounds-gadget/bounds_gadget.wasm");

const NO_MARKS: wit::WriteMarks = wit::WriteMarks {
    own_write: false,
    concealed: false,
};

fn a_text() -> Vec<wit::ClipContent> {
    vec![wit::ClipContent::Text("text".into())]
}

fn state_whose_clipboard_fails(collector: &Collector) -> GadgetState {
    let mut state = state_with_console(collector);
    state.call_stamp = Some(stamp_aged(Duration::ZERO));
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
        .write(a_text(), NO_MARKS)
        .expect_err("the backend fails");

    let Wit::Other(message) = error else {
        panic!("a backend failure is `other`, not {error:?}");
    };
    assert_eq!(message, "write to clipboard: pasteboard busy");
    let records = failures(&collector, "gadget.cap.clipboard");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "write failed: clipboard backend failure: write to the clipboard: pasteboard busy"
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn a_write_that_succeeds_leaves_no_failure_record() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);
    state.call_stamp = Some(stamp_aged(Duration::ZERO));
    edit_caps(&mut state, |caps| {
        caps.clipboard = Some(std::sync::Arc::new(ClipboardCap::new(Box::new(|_, _| {
            Ok(())
        }))));
    });

    state.write(a_text(), NO_MARKS).expect("the write works");

    assert!(failures(&collector, "gadget.cap.clipboard").is_empty());
}

#[test]
fn a_write_without_a_recent_user_action_is_denied_and_writes_nothing() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);
    let writes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let written = std::sync::Arc::clone(&writes);
    edit_caps(&mut state, |caps| {
        caps.clipboard = Some(std::sync::Arc::new(ClipboardCap::new(Box::new(
            move |_, _| {
                written.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            },
        ))));
    });

    assert_needs_a_recent_user_action(state, |state| match state.write(a_text(), NO_MARKS) {
        Ok(()) => false,
        Err(Wit::Denied(why)) if why == "needs a user action" => true,
        Err(error) => panic!("{error:?}"),
    });

    assert_eq!(writes.load(std::sync::atomic::Ordering::SeqCst), 2);
    let records = failures(&collector, "gadget.cap.clipboard");
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[0].message,
        "write failed: permission denied: needs a user action"
    );
}

#[test]
fn a_failed_write_with_the_console_off_writes_nothing() {
    let collector = Collector::new(false);
    let mut state = state_whose_clipboard_fails(&collector);

    state
        .write(a_text(), NO_MARKS)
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

/// The `clip-write` probe of the fixture writes every format, with its
/// payload as the path of the file.
#[test]
fn a_guest_writes_every_format_with_both_marks_and_reads_the_refusal() {
    let (written, writes) = std::sync::mpsc::channel();
    let written = std::sync::Mutex::new(written);
    let mut state = GadgetState::default_for_test();
    edit_caps(&mut state, |caps| {
        caps.clipboard = Some(std::sync::Arc::new(ClipboardCap::new(Box::new(
            move |contents, marks| {
                written
                    .lock()
                    .expect("not poisoned")
                    .send((contents, marks.clone()))
                    .expect("the test reads the writes");
                Ok(())
            },
        ))));
    });
    let runtime = crate::runtime::WasmRuntime::with_limits(
        crate::runtime::Compiler::InProcess,
        crate::runtime::limits::GuestLimits::default(),
    )
    .expect("runtime construction succeeds");
    let component = runtime.compile_shared(BOUNDS_GADGET_WASM);
    let instance = runtime
        .instantiate(
            &gid("bounds-gadget"),
            &component,
            &quiet_console(),
            state.caps().clone(),
        )
        .expect("instantiate the bounds fixture");

    let refusal = instance
        .probe("clip-write", "a.txt")
        .expect("the update call succeeds")
        .expect_err("a relative path is refused");
    assert_eq!(refusal, "the path \"a.txt\" is not absolute");

    instance
        .probe("clip-write", "/a.txt")
        .expect("the update call succeeds")
        .expect("the host takes the write");
    let expected = vec![
        ClipContent::Text("bold".into()),
        ClipContent::Html("<b>bold</b>".into()),
        ClipContent::Rtf(r"{\rtf1 \b bold}".into()),
        ClipContent::Files(vec!["/a.txt".into()]),
        ClipContent::Image(b"\x89PNG\r\n\x1a\n".to_vec()),
    ];
    let marks = WriteMarks {
        own_write: true,
        concealed: true,
    };
    assert_eq!(writes.try_recv(), Ok((expected, marks)));
    assert!(writes.try_recv().is_err(), "the refused write went nowhere");
}

#[test]
fn each_mark_arrives_as_its_own() {
    let own_write = wit::WriteMarks {
        own_write: true,
        ..NO_MARKS
    };
    assert_eq!(
        WriteMarks::from(own_write),
        WriteMarks {
            own_write: true,
            concealed: false,
        }
    );
    assert_eq!(WriteMarks::from(NO_MARKS), WriteMarks::default());
}
