// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io;

use super::*;

#[derive(Debug, thiserror::Error)]
#[error("could not read the file")]
struct ReadFailed(#[source] io::Error);

fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "no such file")
}

#[test]
fn chain_prints_the_outer_message_and_every_source() {
    let error = ReadFailed(missing());
    assert_eq!(
        Chain(&error).to_string(),
        "could not read the file: no such file"
    );
}

#[test]
fn chain_of_an_error_without_source_is_its_message() {
    assert_eq!(Chain(&missing()).to_string(), "no such file");
}

#[test]
fn a_refusal_line_is_the_first_line_of_the_chain() {
    #[derive(Debug, thiserror::Error)]
    #[error("invalid manifest")]
    struct Invalid(#[source] io::Error);
    let error = Invalid(io::Error::other("parse error at line 3\n  |\n3 | id = 1\n"));
    assert_eq!(
        refusal_line(&error),
        "invalid manifest: parse error at line 3"
    );
    assert_eq!(refusal_line(&missing()), "no such file");
}
