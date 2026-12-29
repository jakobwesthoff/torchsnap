// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting the screen saver of a desktop that descends from GNOME. GNOME,
//! MATE and Cinnamon each run a service of their own with the same method.

use super::{Arguments, Bus, BusCall, Call};
use crate::linux::session::LinuxSession;

/// The name each service holds on the bus, which is also its interface, and
/// its path.
const SERVICES: [(&str, &str); 3] = [
    ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
    ("org.mate.ScreenSaver", "/org/mate/ScreenSaver"),
    ("org.cinnamon.ScreenSaver", "/org/cinnamon/ScreenSaver"),
];

pub struct DesktopScreenSaver {
    name: &'static str,
    path: &'static str,
}

impl DesktopScreenSaver {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        SERVICES
            .into_iter()
            .find(|(name, _)| session.bus_names.contains(*name))
            .map(|(name, path)| Self { name, path })
    }

    pub fn start_call(&self) -> Call {
        Call::Bus(BusCall {
            bus: Bus::Session,
            destination: self.name,
            path: self.path,
            interface: self.name,
            method: "SetActive",
            arguments: Arguments::Flag(true),
        })
    }
}
