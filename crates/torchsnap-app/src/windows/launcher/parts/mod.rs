// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pieces the launcher is drawn from, one per file. The welcome window
//! builds its preview of the launcher from some of them (ADR 138).
//!
//! The rows, the bars and the mascot are plain structs built with `new(..)`
//! and consuming setters and rendered through `RenderOnce`, or, for the
//! search row, a function. They hold no state across frames; selection,
//! handlers and data come from the view that builds them, and colours from
//! the theme global (`torchsnap_ui::theme::palette`). The mascot info overlay
//! is an entity that keeps its phase and its timer across frames.
//!
//! Names and measurements follow the React components they replace (file
//! named in each module). The shape follows Zed's `ui` crate (`ListItem`,
//! `DiffStat`); that crate is GPL, so nothing here is taken from it.
//!
//! A component with a fixed height exports it as `HEIGHT`, and the
//! launcher sizes its window from these constants.

mod launcher_footer;
mod launcher_mascot;
mod launcher_notice;
pub mod mascot;
pub mod mascot_info_overlay;
mod result_row;
mod search_row;

pub use launcher_footer::LauncherFooter;
pub use launcher_mascot::LauncherMascot;
pub use launcher_notice::LauncherNotice;
pub use result_row::{ResultRow, RowIcon};
pub use search_row::search_row;
