// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Updates of an entity or a window that may be gone. A timer or a
//! callback outlives the view that started it, and GPUI answers an
//! update of a released entity with an error. Nobody is left to read it.

/// Drops the result of an `update` on a view that may have been
/// released.
pub fn ignore_released<T>(result: gpui::Result<T>) {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "an update of a released view fails, and the view is gone"
    )]
    let _ = result;
}
