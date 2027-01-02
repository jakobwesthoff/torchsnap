// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Components that more than one window draws. They import no window.
//!
//! The launcher draws the rows and the mascot on its card, and the welcome
//! window builds its picture of the launcher from them. The launcher and a
//! gadget's settings page share [`gadget_view`], the settings and welcome
//! windows [`shortcut_section`].
//!
//! The rows and the mascot are plain structs built with `new(..)` and
//! consuming setters and rendered through `RenderOnce`, or, for the search
//! row, a function. They hold no state across frames; selection, handlers
//! and data come from the view that builds them, and colours from the theme
//! global (`torchsnap_ui::theme::palette`).
//!
//! The shape follows Zed's `ui` crate (`ListItem`, `DiffStat`); that crate
//! is GPL, so nothing here is taken from it.
//!
//! A component with a fixed height exports it as `HEIGHT`, and the
//! launcher sizes its window from these constants.

pub mod gadget_view;
mod launcher_mascot;
mod result_row;
mod search_row;
pub mod shortcut_section;

pub use launcher_mascot::LauncherMascot;
pub use result_row::{ResultRow, RowIcon};
pub use search_row::search_row;
