// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The welcome window: four pages that set up the shortcut, launch at
//! login and automatic update checks, and end with the user pressing the
//! shortcut.
//!
//! Where the app registers no global shortcut (`Features`), the shortcut
//! page explains the desktop's shortcut in place of the recorder and the
//! last page asks for that one. Without a login item the third page
//! holds only the update switch.
//!
//! Every page is prefilled, so going forward through all of them is a
//! valid way through. The forward button sits centred below the content
//! and names the next page, a back arrow sits top left from the second
//! page on, and every page fades in. The window cannot be closed before
//! it finished (see [`lifecycle`]).
//!
//! [`view`] holds the view.

mod components;
mod keys;
pub mod lifecycle;
pub mod model;
mod view;
mod window;
mod words;

#[cfg(test)]
mod screenshots;

pub use self::keys::keys;
pub use self::view::Welcome;
pub use self::window::init;

/// The key context of the window root.
pub const CONTEXT: &str = "Welcome";

/// The window's size and the smallest it can be resized to.
pub const WINDOW_SIZE: (f32, f32) = (640.0, 520.0);
pub const MINIMUM_SIZE: (f32, f32) = (560.0, 480.0);
