// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings window: a sidebar of pages and the page of the selected
//! one.
//!
//! This module is the shell. It owns the window's size and chrome, the
//! sidebar, which page is shown, and what every gadget page shares (the
//! banners of what is wrong with the gadget). What a page shows is decided
//! in [`routes`]: one function with one arm per [`Destination`], so a page
//! changes in its arm alone.
//!
//! The selected page lives in the window. A reopened window keeps it when
//! the request names none, and a closed window forgets it: the next one
//! starts on [`Destination::START`].
//!
//! [`view`] holds the view.

use gpui::{App, Entity};

use crate::app::app_state;
use crate::models::gadgets::GadgetsModel;

mod components;
mod destination;
mod gadget_state;
mod keys;
mod routes;
mod view;
mod window;

pub mod install;
pub mod page_view;
pub mod pages;
pub mod sources;

#[cfg(test)]
mod screenshots;

pub use destination::Destination;
pub use keys::keys;
pub use view::Settings;
pub use window::init;

/// The key context of the window root.
pub const CONTEXT: &str = "Settings";

/// The window's size and the smallest it can be resized to.
pub const WINDOW_SIZE: (f32, f32) = (720.0, 520.0);
pub const MINIMUM_SIZE: (f32, f32) = (600.0, 400.0);

/// The models the window reads, from the app's state. Panics before the
/// models exist, when no window can be open.
fn gadgets_model(cx: &App) -> Entity<GadgetsModel> {
    app_state::models(cx).gadgets
}
