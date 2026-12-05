// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide `ShortcutsModel`: why global shortcuts do not work.
//! Every shortcut section of every window reads this one model.

use std::sync::Arc;

use gpui::{App, AppContext as _, Entity, Global};

use crate::models::shortcuts::ShortcutsModel;
use crate::ports::shortcuts::ShortcutsPort;

struct Shortcuts(Entity<ShortcutsModel>);

impl Global for Shortcuts {}

/// Builds the model over `port` (start step 13).
pub fn init(port: Arc<dyn ShortcutsPort>, cx: &mut App) {
    let model = cx.new(|cx| ShortcutsModel::new(port, cx));
    cx.set_global(Shortcuts(model));
}

/// The shortcuts model. Panics before start step 13, when no window that
/// shows a shortcut can exist yet.
pub fn model(cx: &App) -> Entity<ShortcutsModel> {
    cx.global::<Shortcuts>().0.clone()
}
