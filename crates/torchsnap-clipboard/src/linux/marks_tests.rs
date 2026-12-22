// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_own_write_marker_is_found_among_the_offered_types() {
    assert!(offers_own_write_marker(&[
        "text/plain",
        "app.torchsnap.clipboard-self-write"
    ]));
    assert!(!offers_own_write_marker(&["text/plain", "text/html"]));
}

#[test]
fn the_password_hint_is_found_among_the_offered_types() {
    assert!(offers_password_hint(&[
        "text/plain",
        "x-kde-passwordManagerHint"
    ]));
    assert!(!offers_password_hint(&["text/plain"]));
}

/// KeePassXC writes the six bytes `secret` (vm-results.md, Marks row).
#[test]
fn the_hint_value_secret_conceals() {
    assert!(hint_is_secret(b"secret"));
    assert!(hint_conceals(&Ok(b"secret".to_vec())));
}

#[test]
fn other_hint_values_do_not_conceal() {
    assert!(!hint_conceals(&Ok(b"public".to_vec())));
}

/// An empty answer is how a data-control source, or an X11 owner that
/// writes nothing, fails to serve a type: the hint could not be read.
#[test]
fn an_empty_hint_conceals() {
    assert!(hint_conceals(&Ok(Vec::new())));
}

#[test]
fn a_hint_that_cannot_be_read_conceals() {
    assert!(hint_conceals(&Err(ReadFailure::Refused)));
    assert!(hint_conceals(&Err(ReadFailure::TimedOut)));
    assert!(hint_conceals(&Err(ReadFailure::Pipe(
        std::io::Error::from(std::io::ErrorKind::BrokenPipe)
    ))));
    assert!(hint_conceals(&Err(ReadFailure::XConnection(
        x11rb::errors::ConnectionError::UnknownError
    ))));
}
