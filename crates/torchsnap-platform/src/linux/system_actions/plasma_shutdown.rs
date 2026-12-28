// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Restarting, shutting down and logging out through KDE Plasma, which
//! lets apps with unsaved work speak up.

use super::{Arguments, Bus, BusCall, Call, SessionEnd, plasma};
use crate::linux::session::LinuxSession;

pub struct PlasmaShutdown;

fn call(method: &'static str) -> Option<Call> {
    Some(Call::Bus(BusCall {
        bus: Bus::Session,
        destination: "org.kde.Shutdown",
        path: "/Shutdown",
        interface: "org.kde.Shutdown",
        method,
        arguments: Arguments::None,
    }))
}

impl PlasmaShutdown {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        plasma::runs(session).then_some(Self)
    }

    pub fn session_end(&self) -> SessionEnd {
        SessionEnd {
            restart: call("logoutAndReboot"),
            shut_down: call("logoutAndShutdown"),
            log_out: call("logout"),
        }
    }
}
