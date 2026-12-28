// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The calls the app makes on GPUI's application object that a test has to
//! see: activating the app and setting the menu bar and the Dock menu.
//!
//! The `platform` step of the start installs the GPUI surface. A test
//! installs a recorder in its place, because GPUI's test platform drops the
//! Dock menu and does not tell when the app was asked to activate.

use std::rc::Rc;

use gpui::{App, Global, Menu, MenuItem};

pub trait AppSurface {
    /// Activates the app, ignoring other apps.
    fn activate(&self, cx: &App);

    /// Replaces the menu bar.
    fn set_menus(&self, cx: &mut App, menus: Vec<Menu>);

    /// Replaces the menu of the Dock icon.
    fn set_dock_menu(&self, cx: &App, items: Vec<MenuItem>);
}

/// GPUI's own application object.
struct Gpui;

impl AppSurface for Gpui {
    fn activate(&self, cx: &App) {
        cx.activate(true);
    }

    fn set_menus(&self, cx: &mut App, menus: Vec<Menu>) {
        cx.set_menus(menus);
    }

    fn set_dock_menu(&self, cx: &App, items: Vec<MenuItem>) {
        cx.set_dock_menu(items);
    }
}

/// The installed surface.
pub struct Surface(pub Rc<dyn AppSurface>);

impl Global for Surface {}

impl Surface {
    /// The surface of the running app.
    pub fn gpui() -> Self {
        Self(Rc::new(Gpui))
    }

    /// The surface the app was started with. Panics before the
    /// `platform` step installed it, when no window can exist yet.
    pub fn of(cx: &App) -> Rc<dyn AppSurface> {
        Rc::clone(&cx.global::<Self>().0)
    }
}

#[cfg(test)]
#[path = "surface_tests.rs"]
mod tests;
