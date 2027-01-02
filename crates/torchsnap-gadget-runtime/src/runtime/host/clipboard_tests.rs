// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::test_support::{
    OP, assert_needs_a_recent_user_action, edit_caps, failures, stamp_aged, state_with_console,
};
use super::*;
use crate::bindings::torchsnap::host::clipboard::{ClipboardError as Wit, Host};
use crate::runtime::wiring::InstanceWiring;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use torchsnap_base::blob::{Blob, BlobError, MemoryBlob, ReadBounds};
use torchsnap_base::console::Collector;
use torchsnap_base::console::testing::quiet_console;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::ClipboardCap;
use torchsnap_gadget_services::host_api::host::HostError;
use torchsnap_gadget_ui::limits::{MAX_CHANGE_BYTES, MAX_FILE_LIST_BYTES};

const BOUNDS_GADGET_WASM: &[u8] =
    include_bytes!("../../../tests/fixtures/bounds-gadget/bounds_gadget.wasm");

const NO_MARKS: wit::WriteMarks = wit::WriteMarks {
    own_write: false,
    concealed: false,
};

/// One format of a write, with a blob the gadget holds.
fn item(state: &mut GadgetState, format: wit::ClipFormat, blob: Arc<dyn Blob>) -> wit::WriteItem {
    wit::WriteItem {
        format,
        content: state.hold_blob(blob).expect("within the bound"),
    }
}

fn bytes(bytes: &[u8]) -> Arc<dyn Blob> {
    Arc::new(MemoryBlob::new(bytes.to_vec()))
}

fn a_text(state: &mut GadgetState) -> Vec<wit::WriteItem> {
    vec![item(state, wit::ClipFormat::Text, bytes(b"text"))]
}

fn write(state: &mut GadgetState, contents: Vec<wit::WriteItem>) -> Result<(), Wit> {
    state.write(contents, NO_MARKS).expect("the call goes on")
}

/// A blob that must not be read, or whose read gives no bytes.
struct NoBytes {
    size: u64,
    error: Option<fn() -> BlobError>,
}

impl Blob for NoBytes {
    fn size_bytes(&self) -> u64 {
        self.size
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(&self, _: u64, _: usize, _: &ReadBounds) -> Result<Vec<u8>, BlobError> {
        Err(self.error.expect("the host reads no byte of this blob")())
    }
}

fn unread(size: u64) -> Arc<dyn Blob> {
    Arc::new(NoBytes { size, error: None })
}

/// A state whose gadget may write to a clipboard that counts the writes.
fn state_that_writes() -> (GadgetState, Arc<AtomicUsize>) {
    let mut state = GadgetState::default_for_test();
    state.call_stamp = Some(stamp_aged(Duration::ZERO));
    let writes = Arc::new(AtomicUsize::new(0));
    let written = Arc::clone(&writes);
    edit_caps(&mut state, |caps| {
        caps.clipboard = Some(Arc::new(ClipboardCap::new(Box::new(move |_, _| {
            written.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }))));
    });
    (state, writes)
}

fn refusal(result: Result<(), Wit>) -> String {
    match result {
        Err(Wit::Other(why)) => why,
        other => panic!("the content is refused as `other`, not {other:?}"),
    }
}

#[test]
fn a_write_the_list_rules_refuse_reads_no_blob() {
    let (mut state, writes) = state_that_writes();

    let twice = vec![
        item(&mut state, wit::ClipFormat::Text, unread(1)),
        item(&mut state, wit::ClipFormat::Text, unread(1)),
    ];
    assert_eq!(
        refusal(write(&mut state, twice)),
        "the format text is listed twice"
    );
    let large = vec![item(
        &mut state,
        wit::ClipFormat::Image(wit_images::ImageFormat::Png),
        unread(MAX_CHANGE_BYTES + 1),
    )];
    assert_eq!(
        refusal(write(&mut state, large)),
        "the content is larger than 512 MiB together"
    );
    let long_list = vec![item(
        &mut state,
        wit::ClipFormat::Files,
        unread(MAX_FILE_LIST_BYTES + 1),
    )];
    assert_eq!(
        refusal(write(&mut state, long_list)),
        "the list of files is larger than 8 MiB"
    );
    assert_eq!(
        refusal(write(&mut state, Vec::new())),
        "the copy has no content"
    );

    assert_eq!(writes.load(Ordering::SeqCst), 0);
}

/// The SDK's test fake refuses the same write with the same text.
#[test]
fn of_two_items_that_do_not_fit_the_first_one_is_named() {
    let (mut state, writes) = state_that_writes();
    let contents = vec![
        item(
            &mut state,
            wit::ClipFormat::Image(wit_images::ImageFormat::Png),
            bytes(b""),
        ),
        item(&mut state, wit::ClipFormat::Text, bytes(b"\xff")),
    ];

    assert_eq!(refusal(write(&mut state, contents)), "the picture is empty");
    assert_eq!(writes.load(Ordering::SeqCst), 0);
}

/// A blob of one byte that keeps the bounds of its read.
#[derive(Default)]
struct Bounded {
    bounds: Mutex<Option<(Instant, Option<Arc<AtomicBool>>)>>,
}

impl Blob for Bounded {
    fn size_bytes(&self) -> u64 {
        1
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(&self, _: u64, _: usize, bounds: &ReadBounds) -> Result<Vec<u8>, BlobError> {
        *self.bounds.lock().expect("not poisoned") = Some((bounds.deadline, bounds.abort.clone()));
        Ok(b"x".to_vec())
    }
}

#[test]
fn the_reads_of_a_write_are_bounded_by_the_deadline_and_the_abort_of_the_call() {
    let (mut state, _writes) = state_that_writes();
    let started = Instant::now();
    state.budget.start(started, Duration::from_secs(60));
    let turn_off = state.budget.abort_handle();
    let content = Arc::new(Bounded::default());
    let contents = vec![item(
        &mut state,
        wit::ClipFormat::Text,
        Arc::clone(&content) as Arc<dyn Blob>,
    )];

    write(&mut state, contents).expect("the write works");

    let (deadline, abort) = content
        .bounds
        .lock()
        .expect("not poisoned")
        .take()
        .expect("the blob was read");
    assert_eq!(deadline, started + Duration::from_secs(60));
    turn_off.set();
    assert!(
        abort.expect("a flag").load(Ordering::Relaxed),
        "the turn-off reaches the read"
    );
}

#[test]
fn a_write_without_a_user_action_reads_no_blob() {
    let (mut state, writes) = state_that_writes();
    state.call_stamp = None;
    let contents = vec![item(&mut state, wit::ClipFormat::Text, unread(1))];

    let result = write(&mut state, contents);

    assert!(matches!(result, Err(Wit::Denied(_))), "{result:?}");
    assert_eq!(writes.load(Ordering::SeqCst), 0);
}

#[test]
fn a_text_that_is_not_utf_8_is_refused() {
    let (mut state, writes) = state_that_writes();
    let contents = vec![item(&mut state, wit::ClipFormat::Rtf, bytes(b"\xff"))];

    assert_eq!(refusal(write(&mut state, contents)), "the rtf is not UTF-8");
    assert_eq!(writes.load(Ordering::SeqCst), 0);
}

#[test]
fn a_blob_that_is_gone_is_an_other_error() {
    let (mut state, writes) = state_that_writes();
    let gone = Arc::new(NoBytes {
        size: 1,
        error: Some(|| BlobError::Gone),
    });
    let contents = vec![item(&mut state, wit::ClipFormat::Text, gone)];

    assert_eq!(
        refusal(write(&mut state, contents)),
        "the content can no longer be read"
    );
    assert_eq!(writes.load(Ordering::SeqCst), 0);
}

#[test]
fn a_read_that_is_stopped_ends_the_call() {
    let (mut state, writes) = state_that_writes();
    let stopped = Arc::new(NoBytes {
        size: 1,
        error: Some(|| BlobError::Stopped),
    });
    let contents = vec![item(&mut state, wit::ClipFormat::Text, stopped)];

    let error = state
        .write(contents, NO_MARKS)
        .expect_err("the call ends with a trap");

    assert_eq!(
        error.downcast_ref::<wasmtime::Trap>(),
        Some(&wasmtime::Trap::Interrupt)
    );
    assert_eq!(writes.load(Ordering::SeqCst), 0);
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

    let contents = a_text(&mut state);
    let error = write(&mut state, contents).expect_err("the backend fails");

    let Wit::Other(message) = error else {
        panic!("a backend failure is `other`, not {error:?}");
    };
    assert_eq!(message, "write to clipboard: pasteboard busy");
    let records = failures(&collector, "gadget.cap.clipboard");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "Could not complete clipboard write: clipboard backend failure: write to the clipboard: pasteboard busy"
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

    let contents = a_text(&mut state);
    write(&mut state, contents).expect("the write works");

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

    assert_needs_a_recent_user_action(state, |state| {
        let contents = a_text(state);
        match write(state, contents) {
            Ok(()) => false,
            Err(Wit::Denied(why)) if why == "needs a user action" => true,
            Err(error) => panic!("{error:?}"),
        }
    });

    assert_eq!(writes.load(std::sync::atomic::Ordering::SeqCst), 2);
    let records = failures(&collector, "gadget.cap.clipboard");
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[0].message,
        "Could not complete clipboard write: permission denied: needs a user action"
    );
}

#[test]
fn a_failed_write_with_the_console_off_writes_nothing() {
    let collector = Collector::new(false);
    let mut state = state_whose_clipboard_fails(&collector);

    let contents = a_text(&mut state);
    write(&mut state, contents).expect_err("the backend fails");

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
            InstanceWiring::quiet(state.caps().clone()),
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
        ClipContent::Image {
            format: ImageFormat::Png,
            bytes: b"\x89PNG\r\n\x1a\n".to_vec(),
        },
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

#[test]
fn a_picture_reaches_the_writer_in_its_format() {
    let heic = "image/heic".to_owned();
    for (format, expected) in [
        (wit_images::ImageFormat::Jpeg, ImageFormat::Jpeg),
        (
            wit_images::ImageFormat::Other(heic.clone()),
            ImageFormat::Other(heic),
        ),
    ] {
        let (mut state, _writes) = state_that_writes();
        let written = Arc::new(Mutex::new(Vec::new()));
        let writer = Arc::clone(&written);
        edit_caps(&mut state, |caps| {
            caps.clipboard = Some(Arc::new(ClipboardCap::new(Box::new(move |contents, _| {
                *writer.lock().expect("not poisoned") = contents;
                Ok(())
            }))));
        });
        let picture = item(&mut state, wit::ClipFormat::Image(format), bytes(b"pic"));

        write(&mut state, vec![picture]).expect("the host takes the write");

        assert_eq!(
            *written.lock().expect("not poisoned"),
            [ClipContent::Image {
                format: expected,
                bytes: b"pic".to_vec(),
            }]
        );
    }
}
