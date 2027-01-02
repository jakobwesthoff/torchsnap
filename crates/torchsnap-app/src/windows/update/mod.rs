// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update window ("Software Update").
//!
//! One view per `Phase` of the `UpdateModel`: the window owns no update
//! state, it shows what the model mirrors and forwards each button to the
//! model. Closing the window never cancels work: a download or install
//! that runs keeps its phase, and the model learns of every close through
//! `window_closed` (the tray then names an offered update).
//!
//! Keys: Escape closes, Return presses the phase's primary button. Return
//! on a focused button is that button's own press, so the window's Return
//! only acts while no button has focus.
//!
//! [`view`] holds the view.

mod components;
mod keys;
mod view;
mod window;
pub mod words;

#[cfg(test)]
mod screenshots;

use gpui::Global;

pub use self::keys::keys;
pub use self::view::UpdateWindow;
pub use self::window::{init, init_with};
use crate::services::opener_jobs::OpenerJobs;

/// The key context of the window root.
pub const CONTEXT: &str = "UpdateWindow";

/// The window's size and the smallest it can be resized to.
/// The minimum width holds the widest row of buttons, that of an offer
/// that can install.
pub const WINDOW_SIZE: (f32, f32) = (640.0, 480.0);
pub const MINIMUM_SIZE: (f32, f32) = (600.0, 360.0);

/// What the window calls besides the model.
#[derive(Clone)]
struct Services {
    opener: OpenerJobs,
}

impl Global for Services {}
