// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io;

use torchsnap_base::error::{Chain, find_source};

use super::*;

fn denied() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "operation not permitted")
}

#[test]
fn a_missing_directory_names_which_one_and_keeps_the_cause() {
    let error = HostError::Directory {
        which: "app data",
        source: Box::new(denied()),
    };

    assert_eq!(
        Chain(&error).to_string(),
        "the host cannot provide the app data directory: operation not permitted"
    );
    let cause = find_source::<io::Error>(&error).expect("the io error is the source");
    assert_eq!(cause.kind(), io::ErrorKind::PermissionDenied);
}

#[test]
fn an_os_action_names_itself_and_keeps_the_cause_findable() {
    let cases = [
        (HostError::OpenUrl(Box::new(denied())), "open the URL"),
        (HostError::OpenPath(Box::new(denied())), "open the path"),
        (HostError::RevealPath(Box::new(denied())), "reveal the path"),
        (
            HostError::Clipboard(Box::new(denied())),
            "write to the clipboard",
        ),
        (HostError::PickFile(Box::new(denied())), "ask for a file"),
    ];

    for (error, words) in cases {
        assert_eq!(
            Chain(&error).to_string(),
            format!("{words}: operation not permitted")
        );
        assert!(find_source::<io::Error>(&error).is_some(), "{words}");
    }
}

#[test]
fn the_cause_comes_out_without_the_variant() {
    let error = HostError::RevealPath(Box::new(denied()));

    let cause = error.into_cause();

    assert_eq!(cause.to_string(), "operation not permitted");
}

#[test]
fn what_the_host_reported_leaves_out_the_variants_words() {
    #[derive(Debug, thiserror::Error)]
    #[error("open failed")]
    struct OpenFailed(#[source] io::Error);

    let error = HostError::OpenPath(Box::new(OpenFailed(denied())));

    assert_eq!(error.reported(), "open failed: operation not permitted");
}
