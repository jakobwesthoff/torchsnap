// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn content_is_read_for_a_plain_change() {
    assert!(reads_content(&ContentOrigin::default()));
}

#[test]
fn content_is_not_read_for_an_own_write_or_a_concealed_change() {
    let own_write = ContentOrigin {
        own_write: true,
        ..ContentOrigin::default()
    };
    let concealed = ContentOrigin {
        concealed: true,
        ..ContentOrigin::default()
    };
    assert!(!reads_content(&own_write));
    assert!(!reads_content(&concealed));
}
