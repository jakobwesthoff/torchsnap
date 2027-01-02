// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the `platform` step of the start installs for the app, installed for
//! a test: the pool the models run their calls on and the surface of GPUI's
//! application object.

use gpui::App;

use crate::services::app_pool::AppPool;
use crate::shell::surface::Surface;

/// A test whose blocking calls run on GPUI's test executor, whose order
/// the test controls.
pub fn on_test_executor(cx: &mut App) {
    cx.set_global(AppPool::test_executor());
    cx.set_global(Surface::gpui());
}

/// A test whose blocking calls run on core's pool, so they leave the test
/// thread.
pub fn on_core(cx: &mut App) {
    cx.set_global(AppPool::core());
    cx.set_global(Surface::gpui());
}
