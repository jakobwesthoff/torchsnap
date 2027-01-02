// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_url_loses_its_query_fragment_and_user() {
    for (given, kept) in [
        ("https://a.test/p?key=1", "https://a.test/p"),
        ("https://a.test/p#token", "https://a.test/p"),
        ("https://a.test?key=1", "https://a.test"),
        ("https://me:secret@a.test:8/p@x", "https://a.test:8/p@x"),
        ("a.test/p?key=1", "a.test/p"),
        (
            "error sending request for url (https://a.test/?key=1)",
            "error sending request for url (https://a.test/",
        ),
        (
            "two https://a.test/?a=1  urls/?b=2",
            "two https://a.test/  urls/",
        ),
    ] {
        assert_eq!(urls_without_secrets(given), kept, "{given}");
    }
}

#[test]
fn other_text_stays_as_it_is() {
    for text in ["", "calc", "what? #1", "me@a.test", "a\n\tb "] {
        assert_eq!(urls_without_secrets(text), text);
    }
}
