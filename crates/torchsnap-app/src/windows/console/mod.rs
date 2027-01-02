// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The developer console window (ADR 0037).
//!
//! A column: two toolbar rows of fixed height, then the list, which takes
//! the rest. A row shows its whole line, and a record with details expands
//! under it on demand. The window exists only while collection is on and
//! closes when it stops.
//!
//! [`view`] holds the view.

mod components;
mod keys;
pub mod model;
mod view;
mod window;

pub use self::components::rows::ClockZone;
pub use self::keys::bindings;
pub use self::view::ConsoleWindow;
pub use self::window::init;

/// The key context of the window's root.
pub const CONTEXT: &str = "Console";

/// The window's size and the smallest it can be resized to.
pub const WINDOW_SIZE: (f32, f32) = (900.0, 600.0);
pub const MINIMUM_SIZE: (f32, f32) = (700.0, 400.0);

/// The key context of the record list, which is one tab stop. The arrow
/// keys move a selection inside it and letters act on the selected row.
pub const LIST_CONTEXT: &str = "ConsoleList";

#[cfg(test)]
mod screenshots;
