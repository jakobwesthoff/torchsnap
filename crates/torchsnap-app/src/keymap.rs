// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installs every key binding from the one table of `bindings()`
//! functions.
//!
//! TODO: the table, and the duplicate, parse and has-handler tests (F7).
//! The launcher binds its own keys in its `init` until then.

use gpui::App;

pub fn init(_cx: &mut App) {}
