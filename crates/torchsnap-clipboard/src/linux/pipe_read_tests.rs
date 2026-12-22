// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::io::{PipeReader, Write};
use std::time::Duration;

/// Short waits, so a test that times out ends quickly.
const SHORT_LIMITS: ReadLimits = ReadLimits {
    idle: Duration::from_millis(50),
    total: Duration::from_secs(5),
    max_bytes: 8,
};

/// The one result of reading a single pipe.
fn read_one(pipe: PipeReader, limits: &ReadLimits) -> Result<Vec<u8>, ReadFailure> {
    read_all(vec![pipe], limits)
        .pop()
        .expect("one pipe gives one result")
}

/// Firefox's Copy Image on data-control: the source fills the image pipe
/// before it writes the Html, and blocks once the image pipe's buffer is
/// full. Reading the pipes one after another waits on the Html until it
/// times out.
#[test]
fn pipes_are_read_at_the_same_time_whatever_order_their_writer_serves() {
    const LIMITS: ReadLimits = ReadLimits {
        idle: Duration::from_secs(2),
        total: Duration::from_secs(10),
        max_bytes: 2 * 1024 * 1024,
    };
    let (html_reader, mut html_writer) = std::io::pipe().expect("the test makes a pipe");
    let (image_reader, mut image_writer) = std::io::pipe().expect("the test makes a pipe");
    let image = vec![7_u8; 1024 * 1024];
    let expected_image = image.clone();
    let writer = std::thread::spawn(move || {
        // A failed write means the reader gave up; the assertions below
        // report that.
        if image_writer.write_all(&image).is_err() {
            return;
        }
        drop(image_writer);
        if html_writer.write_all(b"<b>x</b>").is_err() {
            return;
        }
        drop(html_writer);
    });

    let started = Instant::now();
    let reads = read_all(vec![html_reader, image_reader], &LIMITS);
    let elapsed = started.elapsed();
    writer.join().expect("the writer returns");

    assert!(
        matches!(&reads[..], [Ok(html), Ok(image)] if html == b"<b>x</b>" && *image == expected_image),
        "both pipes are read to their end"
    );
    assert!(elapsed < LIMITS.idle, "the reads took {elapsed:?}");
}

#[test]
fn a_pipe_is_read_to_its_end() {
    let (reader, mut writer) = std::io::pipe().expect("the test makes a pipe");
    writer
        .write_all(b"hello")
        .expect("the pipe takes five bytes");
    drop(writer);
    assert_eq!(
        read_one(reader, &SHORT_LIMITS).expect("the read ends"),
        b"hello"
    );
}

#[test]
fn a_writer_that_closes_without_writing_gives_nothing() {
    let (reader, writer) = std::io::pipe().expect("the test makes a pipe");
    drop(writer);
    assert!(
        read_one(reader, &SHORT_LIMITS)
            .expect("the read ends")
            .is_empty()
    );
}

#[test]
fn a_writer_that_never_writes_times_out() {
    let (reader, writer) = std::io::pipe().expect("the test makes a pipe");
    assert!(matches!(
        read_one(reader, &SHORT_LIMITS),
        Err(ReadFailure::TimedOut)
    ));
    drop(writer);
}

#[test]
fn a_writer_that_stops_without_closing_times_out() {
    let (reader, mut writer) = std::io::pipe().expect("the test makes a pipe");
    writer
        .write_all(b"abc")
        .expect("the pipe takes three bytes");
    assert!(matches!(
        read_one(reader, &SHORT_LIMITS),
        Err(ReadFailure::TimedOut)
    ));
    drop(writer);
}

#[test]
fn more_bytes_than_the_limit_are_too_large() {
    let (reader, mut writer) = std::io::pipe().expect("the test makes a pipe");
    writer
        .write_all(b"123456789")
        .expect("the pipe takes nine bytes");
    drop(writer);
    assert!(matches!(
        read_one(reader, &SHORT_LIMITS),
        Err(ReadFailure::TooLarge { limit: 8 })
    ));
}

/// Each pipe has its own budget: one that stalls times out, the others
/// still arrive.
#[test]
fn a_stalled_pipe_times_out_without_taking_the_others_along() {
    let (stalled, stalled_writer) = std::io::pipe().expect("the test makes a pipe");
    let (finished, mut finished_writer) = std::io::pipe().expect("the test makes a pipe");
    let (too_large, mut too_large_writer) = std::io::pipe().expect("the test makes a pipe");
    finished_writer
        .write_all(b"hello")
        .expect("the pipe takes five bytes");
    drop(finished_writer);
    too_large_writer
        .write_all(b"123456789")
        .expect("the pipe takes nine bytes");
    drop(too_large_writer);

    let reads = read_all(vec![stalled, finished, too_large], &SHORT_LIMITS);

    assert!(matches!(
        &reads[..],
        [
            Err(ReadFailure::TimedOut),
            Ok(hello),
            Err(ReadFailure::TooLarge { limit: 8 }),
        ] if hello == b"hello"
    ));
    drop(stalled_writer);
}

#[test]
fn no_pipes_give_no_results() {
    assert!(read_all(Vec::<PipeReader>::new(), &SHORT_LIMITS).is_empty());
}
