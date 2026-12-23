// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::UserStamp;
use std::time::{Duration, Instant};

/// A request a gadget starts for a key press may run up to a command's
/// 30 minutes and still report in a launcher nobody touched since.
#[test]
fn a_stamp_lives_30_minutes() {
    let pressed = Instant::now();
    let stamp = UserStamp {
        value: 1,
        user_event_at: pressed,
    };

    assert!(stamp.is_alive(pressed + Duration::from_secs(30 * 60)));
    assert!(!stamp.is_alive(pressed + Duration::from_secs(30 * 60) + Duration::from_millis(1)));
}

#[test]
fn a_stamp_is_recent_for_30_seconds() {
    let pressed = Instant::now();
    let stamp = UserStamp {
        value: 1,
        user_event_at: pressed,
    };

    assert!(stamp.is_recent(pressed));
    assert!(stamp.is_recent(pressed + Duration::from_secs(30)));
    assert!(!stamp.is_recent(pressed + Duration::from_secs(30) + Duration::from_millis(1)));
}
