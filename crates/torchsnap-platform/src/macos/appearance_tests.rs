// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// The answer depends on the machine's settings, so the test pins only
// that the call reaches AppKit and returns off the main thread too.
#[test]
fn the_setting_is_readable_from_a_test_thread() {
    let _ = MacAppearance::new().reduce_motion();
}
