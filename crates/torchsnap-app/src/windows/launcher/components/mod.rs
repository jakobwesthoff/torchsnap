// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The components only the launcher draws, one per file. Those the welcome
//! window draws as well are in [`crate::components`].
//!
//! The footer and the notice are plain structs built with `new(..)` and
//! consuming setters and rendered through `RenderOnce`. They hold no state
//! across frames; handlers and data come from the view that builds them,
//! and colours from the theme global (`torchsnap_ui::theme::palette`). The
//! mascot info overlay is an entity that keeps its phase and its timer
//! across frames. The root, the result list, the view panel and the notice
//! rows are built by the [`Launcher`](super::Launcher) itself.
//!
//! A component with a fixed height exports it as `HEIGHT`, and the
//! launcher sizes its window from these constants.

pub(super) mod inline_view;
mod launcher_footer;
mod launcher_notice;
pub mod mascot_info_overlay;
pub(super) mod notice_bar;
pub(super) mod results_panel;
pub(super) mod root;
pub(super) mod view_panel;

pub use launcher_footer::LauncherFooter;
pub use launcher_notice::LauncherNotice;
