// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io;

use anyhow::Context as _;

use super::*;

#[derive(Debug, thiserror::Error)]
#[error("could not read the file")]
struct ReadFailed(#[source] io::Error);

fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "no such file")
}

#[test]
fn find_source_returns_the_error_itself_when_it_has_the_type() {
    let error = ReadFailed(missing());
    assert!(find_source::<ReadFailed>(&error).is_some());
}

#[test]
fn find_source_walks_down_to_an_inner_cause() {
    let error = ReadFailed(missing());
    let found = find_source::<io::Error>(&error).expect("the io error is the source");
    assert_eq!(found.kind(), io::ErrorKind::NotFound);
}

#[test]
fn find_source_finds_a_cause_below_an_anyhow_context() {
    let anyhow_error = Err::<(), _>(missing())
        .context("read the manifest")
        .expect_err("the read fails");
    let cause: Cause = anyhow_error.into();
    let found = find_source::<io::Error>(cause.as_ref());
    assert_eq!(
        found
            .expect("a context layer keeps the io error as a node")
            .kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn find_source_is_none_for_a_type_that_is_not_in_the_chain() {
    let error = ReadFailed(missing());
    assert!(find_source::<std::fmt::Error>(&error).is_none());
}

#[test]
fn clones_of_one_failure_are_equal_and_two_failures_are_not() {
    let first = SharedError::new(missing());
    let second = SharedError::new(missing());
    assert_eq!(first, first.clone());
    assert_ne!(first, second);
}

#[test]
fn a_message_only_failure_displays_its_message() {
    let error = SharedError::msg("HotKey already registered");
    assert_eq!(error.to_string(), "HotKey already registered");
    assert_eq!(error, error.clone());
}

#[test]
fn display_and_debug_print_the_whole_chain_on_one_line() {
    let error = SharedError::from(
        Err::<(), _>(missing())
            .context("read the manifest")
            .expect_err("the read fails"),
    );
    assert_eq!(error.to_string(), "read the manifest: no such file");
    assert_eq!(format!("{error:#}"), "read the manifest: no such file");
    assert_eq!(
        format!("{error:?}"),
        "SharedError(read the manifest: no such file)"
    );
}

#[test]
fn new_keeps_a_typed_error_reachable_through_deref() {
    let error = SharedError::new(ReadFailed(missing()));
    assert!(error.downcast_ref::<ReadFailed>().is_some());
}
