// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Restarting, shutting down and logging out through XFCE's session
//! manager. XFCE asks nothing before it restarts or shuts down, and unsaved
//! work is lost, so the launcher's own question is the only one.

use super::{Arguments, Bus, BusCall, Call, SessionEnd};
use crate::linux::session::LinuxSession;

const NAME: &str = "org.xfce.SessionManager";

pub struct XfceSessionManager;

fn call(method: &'static str, arguments: Arguments) -> Option<Call> {
    Some(Call::Bus(BusCall {
        bus: Bus::Session,
        destination: NAME,
        path: "/org/xfce/SessionManager",
        interface: "org.xfce.Session.Manager",
        method,
        arguments,
    }))
}

impl XfceSessionManager {
    /// Whether XFCE runs, which `super::xflock` asks as well.
    pub(super) fn runs(session: &LinuxSession) -> bool {
        session.bus_names.contains(NAME)
    }

    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        Self::runs(session).then_some(Self)
    }

    pub fn session_end(&self) -> SessionEnd {
        SessionEnd {
            // The flag allows XFCE to save the session.
            restart: call("Restart", Arguments::Flag(true)),
            shut_down: call("Shutdown", Arguments::Flag(true)),
            // No dialog of XFCE, and it may save the session.
            log_out: call("Logout", Arguments::Flags(false, true)),
        }
    }
}
