// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Restarting, shutting down and logging out through GNOME's session
//! manager, which shows GNOME's dialog and lets apps with unsaved work
//! speak up. Cinnamon and MATE own the same name.

use super::{Arguments, Bus, BusCall, Call, SessionEnd};
use crate::linux::session::LinuxSession;

const NAME: &str = "org.gnome.SessionManager";

pub struct GnomeSessionManager;

fn call(method: &'static str, arguments: Arguments) -> Option<Call> {
    Some(Call::Bus(BusCall {
        bus: Bus::Session,
        destination: NAME,
        path: "/org/gnome/SessionManager",
        interface: NAME,
        method,
        arguments,
    }))
}

impl GnomeSessionManager {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        session.bus_names.contains(NAME).then_some(Self)
    }

    pub fn session_end(&self) -> SessionEnd {
        SessionEnd {
            restart: call("Reboot", Arguments::None),
            shut_down: call("Shutdown", Arguments::None),
            // Mode 0 shows the desktop's dialog.
            log_out: call("Logout", Arguments::Number(0)),
        }
    }
}
