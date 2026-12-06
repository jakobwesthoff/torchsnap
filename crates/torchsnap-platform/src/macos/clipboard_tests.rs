// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// Only reads: a test must not overwrite what the user copied last.
#[test]
fn the_pasteboard_does_not_offer_a_type_nobody_registered() {
    let offered = MacClipboard
        .has_type("app.torchsnap.no-such-pasteboard-type")
        .expect("the general pasteboard answers");

    assert!(!offered);
}
