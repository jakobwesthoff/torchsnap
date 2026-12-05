// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide handles every part of the app may read: the platform
//! services and what runs at quit.
//!
//! TODO: the process-wide models and `MainThread` join here (F6).

use gpui::{App, Global};
use torchsnap_platform::Platform;

/// Work to run once before the process quits.
pub type Shutdown = Box<dyn FnOnce()>;

pub struct AppState {
    pub platform: Platform,
    /// Runs once before the process quits (the host's gadget shutdown).
    pub on_quit: Option<Shutdown>,
}

impl Global for AppState {}

/// Ends the process after the host shut its gadgets down.
pub fn quit(cx: &mut App) {
    let on_quit = cx
        .try_global::<AppState>()
        .is_some()
        .then(|| cx.global_mut::<AppState>().on_quit.take())
        .flatten();
    if let Some(on_quit) = on_quit {
        on_quit();
    }
    cx.quit();
}
