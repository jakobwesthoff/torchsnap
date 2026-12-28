// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting KDE Plasma's screen saver through the freedesktop interface.
//! Plasma's screen saver locks the screen. The name alone tells nothing, as
//! GNOME holds it too and refuses the call.

use super::{Arguments, Bus, BusCall, Call, plasma};
use crate::linux::session::LinuxSession;

const NAME: &str = "org.freedesktop.ScreenSaver";

pub struct PlasmaScreenSaver;

impl PlasmaScreenSaver {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        (plasma::runs(session) && session.bus_names.contains(NAME)).then_some(Self)
    }

    pub fn start_call(&self) -> Call {
        Call::Bus(BusCall {
            bus: Bus::Session,
            destination: NAME,
            path: "/org/freedesktop/ScreenSaver",
            interface: NAME,
            method: "SetActive",
            arguments: Arguments::Flag(true),
        })
    }
}
