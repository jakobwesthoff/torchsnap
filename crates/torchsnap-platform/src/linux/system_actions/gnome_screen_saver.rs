// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting GNOME's screen saver, which blanks the screen.

use super::{Arguments, Bus, BusCall, Call};
use crate::linux::session::LinuxSession;

const NAME: &str = "org.gnome.ScreenSaver";

pub struct GnomeScreenSaver;

impl GnomeScreenSaver {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        session.bus_names.contains(NAME).then_some(Self)
    }

    pub fn start_call(&self) -> Call {
        Call::Bus(BusCall {
            bus: Bus::Session,
            destination: NAME,
            path: "/org/gnome/ScreenSaver",
            interface: NAME,
            method: "SetActive",
            arguments: Arguments::Flag(true),
        })
    }
}
