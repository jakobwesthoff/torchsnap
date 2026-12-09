// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_base::error::find_source;

#[test]
fn a_failure_with_a_cause_shows_the_whole_chain_and_keeps_the_typed_error() {
    let cause = anyhow::Error::new(std::io::Error::other("disk full")).context("write the file");

    let error = PortError::caused_by("Could not save", SharedError::from(cause));

    assert_eq!(error.message, "Could not save");
    assert_eq!(error.detail().as_deref(), Some("write the file: disk full"));
    assert_eq!(
        error.to_string(),
        "Could not save: write the file: disk full"
    );
    let kept = error.cause.as_ref().expect("the cause is kept");
    assert!(find_source::<std::io::Error>(&***kept).is_some());
}

#[test]
fn a_failure_without_a_cause_has_no_detail() {
    let error = PortError::new("Could not save");

    assert!(error.cause.is_none());
    assert_eq!(error.detail(), None);
}

#[test]
fn two_failures_of_one_cause_are_equal_and_two_causes_are_not() {
    let cause = SharedError::msg("disk full");

    assert_eq!(
        PortError::caused_by("Could not save", cause.clone()),
        PortError::caused_by("Could not save", cause)
    );
    assert_ne!(
        PortError::caused_by("Could not save", SharedError::msg("disk full")),
        PortError::caused_by("Could not save", SharedError::msg("disk full"))
    );
}

#[test]
fn the_detail_follows_the_message_in_the_log_form() {
    assert_eq!(
        PortError::new("Could not save").to_string(),
        "Could not save"
    );
    assert_eq!(
        PortError::caused_by("Could not save", SharedError::msg("disk full")).to_string(),
        "Could not save: disk full"
    );
}
