// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Restarting, shutting down and logging out through GNOME's session
//! manager, which shows GNOME's dialog and lets apps with unsaved work
//! speak up. The session managers of Cinnamon and MATE hold the same name.
//! Cinnamon's has the same methods, MATE's restarts with one of its own.

use super::{Arguments, Bus, BusCall, Call, SessionEnd};
use crate::linux::session::LinuxSession;

const NAME: &str = "org.gnome.SessionManager";
/// The service that tells MATE from the others.
const MATE: &str = "org.mate.SettingsDaemon";

pub struct GnomeSessionManager {
    restart: &'static str,
    shut_down: &'static str,
}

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
        if !session.bus_names.contains(NAME) {
            return None;
        }
        // MATE's `Shutdown` opens a dialog that offers both, so its restart
        // needs `RequestReboot`, and shutting down follows the same way.
        let (restart, shut_down) = if session.bus_names.contains(MATE) {
            ("RequestReboot", "RequestShutdown")
        } else {
            ("Reboot", "Shutdown")
        };
        Some(Self { restart, shut_down })
    }

    pub fn session_end(&self) -> SessionEnd {
        SessionEnd {
            restart: call(self.restart, Arguments::None),
            shut_down: call(self.shut_down, Arguments::None),
            // Mode 0 shows the desktop's dialog.
            log_out: call("Logout", Arguments::Number(0)),
        }
    }
}
