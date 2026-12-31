// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host_api::clipboard::ImageFormat;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn text(text: &str) -> Vec<ClipContent> {
    vec![ClipContent::Text(text.to_owned())]
}

type Writes = Arc<Mutex<Vec<(Vec<ClipContent>, WriteMarks)>>>;

/// A cap whose writer records what it gets.
fn recording_cap() -> (ClipboardCap, Writes) {
    let writes = Writes::default();
    let record = Arc::clone(&writes);
    let cap = ClipboardCap::new(Box::new(move |contents, marks| {
        record
            .lock()
            .expect("not poisoned")
            .push((contents, marks.clone()));
        Ok(())
    }));
    (cap, writes)
}

/// The signature the image check reads; the pixels are never decoded.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn every_format_and_the_marks_reach_the_writer_as_one_write() {
    let (cap, writes) = recording_cap();
    let contents = vec![
        ClipContent::Text("a".to_owned()),
        ClipContent::Html("<b>a</b>".to_owned()),
        ClipContent::Rtf("{\\rtf1 a}".to_owned()),
        ClipContent::Files(vec![std::env::temp_dir().join("a")]),
        ClipContent::Image {
            format: ImageFormat::Png,
            bytes: PNG_SIGNATURE.to_vec(),
        },
    ];
    let marks = WriteMarks {
        concealed: true,
        ..WriteMarks::default()
    };

    cap.write(contents.clone(), &marks).expect("is written");

    assert_eq!(*writes.lock().expect("not poisoned"), [(contents, marks)]);
}

#[test]
fn malformed_content_is_refused_and_writes_nothing() {
    for (malformed, reason) in [
        (
            ClipContent::Image {
                format: ImageFormat::Png,
                bytes: Vec::new(),
            },
            "the picture is empty",
        ),
        (
            ClipContent::Files(vec![
                std::env::temp_dir().join("a"),
                PathBuf::from("notes/b"),
            ]),
            "the path \"notes/b\" is not absolute",
        ),
    ] {
        let (cap, writes) = recording_cap();
        let mut contents = text("beside it");
        contents.push(malformed);

        let error = cap
            .write(contents, &WriteMarks::default())
            .expect_err("is refused");

        assert!(matches!(error, ClipboardCapError::Refused(_)), "{error:?}");
        assert_eq!(error.guest_message(), reason);
        assert!(writes.lock().expect("not poisoned").is_empty());
    }
}

#[test]
fn a_failing_backend_reads_to_a_gadget_as_its_whole_chain_after_a_fixed_prefix() {
    #[derive(Debug, thiserror::Error)]
    #[error("pasteboard busy")]
    struct Busy(#[source] std::io::Error);
    let cap = ClipboardCap::new(Box::new(|_, _| {
        Err(HostError::Clipboard(Box::new(Busy(std::io::Error::other(
            "locked by another app",
        )))))
    }));

    let error = cap
        .write(text("anything"), &WriteMarks::default())
        .expect_err("the backend fails");

    assert_eq!(
        error.guest_message(),
        "write to clipboard: pasteboard busy: locked by another app"
    );
}

#[test]
fn error_display_includes_message() {
    let err = ClipboardCapError::BackendFailure(HostError::Clipboard("test error".into()));
    assert!(err.guest_message().contains("test error"));
}

#[test]
fn a_failing_backend_reaches_the_guest_as_write_to_clipboard_and_the_host_chain() {
    let cap = ClipboardCap::new(Box::new(|_, _| {
        Err(HostError::Clipboard(Box::new(std::io::Error::other(
            "pasteboard busy",
        ))))
    }));

    let error = cap
        .write(text("anything"), &WriteMarks::default())
        .expect_err("the backend fails");

    assert!(
        matches!(error, ClipboardCapError::BackendFailure(_)),
        "{error:?}"
    );
    assert_eq!(error.guest_message(), "write to clipboard: pasteboard busy");
}

#[test]
fn a_failing_backend_keeps_the_host_error_as_its_source() {
    let cap = ClipboardCap::new(Box::new(|_, _| {
        Err(HostError::Clipboard("backend broke".into()))
    }));

    let error = cap
        .write(text("anything"), &WriteMarks::default())
        .expect_err("the backend fails");

    assert!(
        torchsnap_base::error::find_source::<HostError>(&error).is_some(),
        "{error:?} has no HostError among its sources"
    );
}
