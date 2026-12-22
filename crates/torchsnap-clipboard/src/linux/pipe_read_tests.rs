// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::io::Write;
use std::time::Duration;

/// Short waits, so a test that times out ends quickly.
const SHORT_LIMITS: ReadLimits = ReadLimits {
    idle: Duration::from_millis(50),
    total: Duration::from_secs(5),
    max_bytes: 8,
};

#[test]
fn a_pipe_is_read_to_its_end() {
    let (reader, mut writer) = std::io::pipe().expect("the test makes a pipe");
    writer
        .write_all(b"hello")
        .expect("the pipe takes five bytes");
    drop(writer);
    assert_eq!(
        read(reader, &SHORT_LIMITS).expect("the read ends"),
        b"hello"
    );
}

#[test]
fn a_writer_that_closes_without_writing_gives_nothing() {
    let (reader, writer) = std::io::pipe().expect("the test makes a pipe");
    drop(writer);
    assert!(
        read(reader, &SHORT_LIMITS)
            .expect("the read ends")
            .is_empty()
    );
}

#[test]
fn a_writer_that_never_writes_times_out() {
    let (reader, writer) = std::io::pipe().expect("the test makes a pipe");
    assert!(matches!(
        read(reader, &SHORT_LIMITS),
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
        read(reader, &SHORT_LIMITS),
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
        read(reader, &SHORT_LIMITS),
        Err(ReadFailure::TooLarge { limit: 8 })
    ));
}
