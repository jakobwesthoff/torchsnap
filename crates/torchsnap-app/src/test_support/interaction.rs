// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stamps of user interactions for tests that have no counter.

use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

use crate::services::interaction::InteractionCounter;

/// A stamp of an interaction at this moment.
pub fn stamp() -> UserStamp {
    InteractionCounter::default().bump()
}
