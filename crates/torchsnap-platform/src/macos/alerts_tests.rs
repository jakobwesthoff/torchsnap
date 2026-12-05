// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn an_error_is_drawn_critical_and_a_warning_as_a_warning() {
    assert_eq!(style(AlertLevel::Error), NSAlertStyle::Critical);
    assert_eq!(style(AlertLevel::Warning), NSAlertStyle::Warning);
}
