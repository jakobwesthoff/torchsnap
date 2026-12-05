// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The single-instance guard, the first step of `main`, before the
//! application exists.
//!
//! TODO: acquire the endpoint through the platform's `SingleInstance`;
//! as secondary, forward argv and cwd and exit 0 (F8a).

/// Returns the exit code when another instance runs and this launch was
/// handed to it.
pub fn guard() -> Option<i32> {
    None
}
