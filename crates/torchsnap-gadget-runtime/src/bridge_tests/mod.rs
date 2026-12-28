// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bridge-level tests.
//!
//! These exercise the `ensure_instance`/`take_instance`
//! lifecycle and the constructor's fail-fast behavior
//! directly. The full `Gadget::enable` path is not
//! covered because `GadgetContext.settings` needs a
//! real settings store; the primitives it composes are
//! driven directly instead.

#[cfg(test)]
mod capabilities_tests;
#[cfg(test)]
mod crash_tests;
#[cfg(test)]
mod exports_tests;
#[cfg(test)]
mod lane_target_tests;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod limits_tests;
#[cfg(test)]
mod migrations_tests;
#[cfg(test)]
mod prefix_tests;
#[cfg(test)]
mod records_tests;
#[cfg(test)]
mod requests_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod shortcuts_tests;
#[cfg(test)]
mod sql_tests;
#[cfg(test)]
mod start_cut_tests;
#[cfg(test)]
mod support;
#[cfg(test)]
mod timers_tests;
#[cfg(test)]
mod views_tests;

pub(super) use support::{
    FIXTURE_ROOT, Views, finishes_within_ten_seconds, item_keys, next_view_message,
    shared_compile_cache, test_caps_inner,
};
