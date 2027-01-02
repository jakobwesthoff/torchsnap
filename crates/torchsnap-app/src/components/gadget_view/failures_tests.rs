// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn an_ended_session_says_what_happened_unless_the_user_did_it() {
    assert_eq!(
        ended(EndReason::Crashed),
        Some("The gadget stopped working")
    );
    assert_eq!(ended(EndReason::Disabled), None);
    assert_eq!(
        ended(EndReason::Failed),
        Some("Could not continue the view")
    );
}
