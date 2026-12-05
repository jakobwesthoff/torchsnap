// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A [`Surface`] that records what the app asked of GPUI's application
//! object: its activations, the order of its menu changes, and the Dock
//! menus that GPUI's test platform would drop.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{App, Menu, MenuItem};

use crate::shell::surface::{AppSurface, Surface};

/// The record, shared by the surface the app calls and the test that reads
/// it. Clones see the same record.
#[derive(Clone, Default)]
pub struct Recorder {
    events: Rc<RefCell<Vec<String>>>,
    dock_menus: Rc<RefCell<Vec<Vec<MenuItem>>>>,
    activations: Rc<Cell<usize>>,
}

impl Recorder {
    /// Installs a new recorder as the app's surface.
    pub fn install(cx: &mut App) -> Self {
        Self::install_sharing(Rc::default(), cx)
    }

    /// Installs a new recorder that writes its events (`activate`,
    /// `set_menus`) into `events`, which a test shares with a recording of
    /// its own to tell the order of the calls.
    pub fn install_sharing(events: Rc<RefCell<Vec<String>>>, cx: &mut App) -> Self {
        let recorder = Self {
            events,
            ..Self::default()
        };
        cx.set_global(Surface(Rc::new(recorder.clone())));
        recorder
    }

    /// How often the app was asked to activate.
    pub fn activations(&self) -> usize {
        self.activations.get()
    }

    /// The events recorded so far, oldest first.
    pub fn events(&self) -> Vec<String> {
        self.events.borrow().clone()
    }

    /// The Dock menus the app set, oldest first.
    pub fn dock_menus(&self) -> Rc<RefCell<Vec<Vec<MenuItem>>>> {
        Rc::clone(&self.dock_menus)
    }
}

impl AppSurface for Recorder {
    fn activate(&self, _cx: &App) {
        self.activations.set(self.activations.get() + 1);
        self.events.borrow_mut().push("activate".to_owned());
    }

    fn set_menus(&self, cx: &mut App, menus: Vec<Menu>) {
        self.events.borrow_mut().push("set_menus".to_owned());
        cx.set_menus(menus);
    }

    fn set_dock_menu(&self, _cx: &App, items: Vec<MenuItem>) {
        self.dock_menus.borrow_mut().push(items);
    }
}
