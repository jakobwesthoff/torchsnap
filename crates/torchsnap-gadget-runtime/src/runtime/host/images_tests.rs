// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc;
use std::time::Duration;

use image::{DynamicImage, ImageFormat as Codec};
use torchsnap_base::blob::{Blob, BlobError, ReadBounds};
use torchsnap_base::console::Collector;

use super::super::test_support::{failures, state_with_console};
use super::*;
use crate::bindings::torchsnap::host::blobs::HostBlob;
use crate::bindings::torchsnap::host::image_types::ImageFormat;
use crate::bindings::torchsnap::host::images::{JpegOptions, Rgb};
use crate::runtime::clock::FakeClock;
use crate::runtime::requests::{RequestAccess, RequestOwner, RequestTable};

/// A state that may start and take requests, and the ids of those that
/// finished.
fn state(collector: &Collector) -> (GadgetState, mpsc::Receiver<RequestId>) {
    let (finished, completions) = mpsc::channel();
    let finished = std::sync::Mutex::new(finished);
    let mut state = state_with_console(collector);
    state.request_access = RequestAccess {
        start: true,
        take: true,
        cancel: true,
    };
    state.current_owner = Some(RequestOwner::Gadget);
    state.requests = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        FakeClock::new(),
        move |completion| {
            torchsnap_base::best_effort::discard(
                finished.lock().expect("never poisoned").send(completion.id),
                "the test may be over",
            );
        },
    ));
    (state, completions)
}

fn finished(completions: &mpsc::Receiver<RequestId>) -> RequestId {
    completions
        .recv_timeout(Duration::from_secs(10))
        .expect("the request finishes")
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(width, height)
        .write_to(&mut bytes, Codec::Png)
        .expect("a picture in memory encodes");
    bytes.into_inner()
}

/// A PNG whose pixels are all transparent.
fn transparent_png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::new_rgba8(width, height)
        .write_to(&mut bytes, Codec::Png)
        .expect("a picture in memory encodes");
    bytes.into_inner()
}

fn borrowed(blob: &Resource<BlobEntry>) -> Resource<BlobEntry> {
    Resource::new_borrow(blob.rep())
}

fn blob(state: &mut GadgetState, bytes: Vec<u8>) -> Resource<BlobEntry> {
    HostBlob::new(state, bytes).expect("fits the memory")
}

#[test]
fn info_tells_what_the_file_says() {
    let collector = Collector::new(true);
    let (mut state, _completions) = state(&collector);
    let picture = blob(&mut state, transparent_png(3, 2));

    let info = state.info(picture).expect("no trap").expect("a picture");

    assert!(matches!(info.format, ImageFormat::Png));
    assert_eq!((info.size.width, info.size.height), (3, 2));
    assert!(info.has_alpha && !info.animated);
    assert_eq!(info.bits_per_channel, 8);
}

#[test]
fn info_of_bytes_that_are_no_picture_is_unsupported_and_not_recorded() {
    let collector = Collector::new(true);
    let (mut state, _completions) = state(&collector);
    let text = blob(&mut state, b"just some text".to_vec());

    let info = state.info(text).expect("no trap");

    assert!(
        matches!(info, Err(ImageError::UnsupportedFormat)),
        "{info:?}"
    );
    assert!(failures(&collector, TARGET).is_empty());
}

#[test]
fn a_broken_picture_is_an_error_with_a_record() {
    let collector = Collector::new(true);
    let (mut state, _completions) = state(&collector);
    let broken = blob(&mut state, png(3, 2)[..20].to_vec());

    let info = state.info(broken).expect("no trap");

    assert!(matches!(info, Err(ImageError::Other(_))), "{info:?}");
    assert_eq!(failures(&collector, TARGET).len(), 1);
}

/// A blob whose read the call's limit stops.
struct Stopped;

impl Blob for Stopped {
    fn size_bytes(&self) -> u64 {
        100
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(&self, _: u64, _: usize, _: &ReadBounds) -> Result<Vec<u8>, BlobError> {
        Err(BlobError::Stopped)
    }
}

#[test]
fn a_stopped_read_ends_the_call_of_info() {
    let collector = Collector::new(true);
    let (mut state, _completions) = state(&collector);
    let stopped = state.hold_blob(Arc::new(Stopped)).expect("holds");

    let trap = state.info(stopped).expect_err("the call ends");

    assert_eq!(
        trap.downcast_ref::<wasmtime::Trap>(),
        Some(&wasmtime::Trap::Interrupt)
    );
}

/// The picture is the host's from the start on, so the gadget may drop its
/// handle right away.
#[test]
fn a_transformation_gives_the_new_picture_after_the_handle_is_dropped() {
    let collector = Collector::new(true);
    let (mut state, completions) = state(&collector);
    let picture = blob(&mut state, png(8, 6));
    let started = state
        .start_transform(
            borrowed(&picture),
            OutputFormat::Png,
            Some(WitSize {
                width: 4,
                height: 4,
            }),
        )
        .expect("no trap")
        .expect("starts");
    HostBlob::drop(&mut state, picture).expect("drops");

    assert_eq!(finished(&completions), started);
    let transformed = state
        .take_transform(started)
        .expect("no trap")
        .expect("finished")
        .expect("transforms");

    assert_eq!((transformed.size.width, transformed.size.height), (4, 3));
    let info = state.info(transformed.content).expect("no trap");
    assert_eq!(info.expect("a picture").size.width, 4);
    assert!(state.take_transform(started).expect("no trap").is_none());
}

#[test]
fn a_jpeg_shows_its_background_where_the_source_is_transparent() {
    let collector = Collector::new(true);
    let (mut state, completions) = state(&collector);
    let picture = blob(&mut state, transparent_png(8, 8));
    let red = Rgb {
        red: 255,
        green: 0,
        blue: 0,
    };
    let output = OutputFormat::Jpeg(JpegOptions {
        quality: 100,
        background: red,
    });
    let started = state
        .start_transform(picture, output, None)
        .expect("no trap")
        .expect("starts");
    finished(&completions);

    let transformed = state
        .take_transform(started)
        .expect("no trap")
        .expect("finished")
        .expect("transforms");
    let bytes = state
        .read_at(transformed.content, 0, 64 * 1024)
        .expect("no trap")
        .expect("reads");

    let jpeg = image::load_from_memory_with_format(&bytes, Codec::Jpeg).expect("a JPEG");
    let [r, g, b] = jpeg.to_rgb8().get_pixel(4, 4).0;
    // JPEG keeps a colour only nearly.
    assert!(r > 250 && g < 5 && b < 5, "{r} {g} {b}");
}

#[test]
fn a_failed_transformation_has_a_record_in_its_request() {
    let collector = Collector::new(true);
    let (mut state, completions) = state(&collector);
    let broken = blob(&mut state, png(3, 2)[..40].to_vec());
    let started = state
        .start_transform(broken, OutputFormat::Png, None)
        .expect("no trap")
        .expect("starts");
    finished(&completions);

    let result = state.take_transform(started).expect("no trap");

    assert!(
        matches!(result, Some(Err(ImageError::Other(_)))),
        "{result:?}"
    );
    assert_eq!(failures(&collector, TARGET).len(), 1);
}

#[test]
fn arguments_out_of_range_start_nothing() {
    let collector = Collector::new(true);
    let (mut state, _completions) = state(&collector);
    let picture = blob(&mut state, png(3, 2));
    let white = Rgb {
        red: 255,
        green: 255,
        blue: 255,
    };
    let empty = WitSize {
        width: 0,
        height: 1,
    };

    for (output, fit_within) in [
        (OutputFormat::WebpLossy(0), None),
        (
            OutputFormat::Jpeg(JpegOptions {
                quality: 101,
                background: white,
            }),
            None,
        ),
        (OutputFormat::Png, Some(empty)),
    ] {
        let refused = state
            .start_transform(borrowed(&picture), output, fit_within)
            .expect("no trap");
        assert!(
            matches!(refused, Err(StartError::InvalidArgument(_))),
            "{refused:?}"
        );
    }
    assert_eq!(state.requests.open_requests(), 0);
}

#[test]
fn a_call_that_may_not_start_a_request_is_refused() {
    let collector = Collector::new(true);
    let (mut state, _completions) = state(&collector);
    state.request_access.start = false;
    let picture = blob(&mut state, png(3, 2));

    let refused = state
        .start_transform(picture, OutputFormat::Png, None)
        .expect("no trap");

    assert!(matches!(refused, Err(StartError::NotInCall)), "{refused:?}");
}
