// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Locking, sleeping, restarting and shutting down through logind,
//! systemd's login manager, which every desktop shares.

use super::{Arguments, Bus, BusCall, Call, SessionEnd};
use crate::linux::session::{LinuxSession, LogindOffers};

pub struct Logind {
    offers: LogindOffers,
}

/// A method of logind's manager.
fn call(method: &'static str, arguments: Arguments) -> Call {
    Call::Bus(BusCall {
        bus: Bus::System,
        destination: "org.freedesktop.login1",
        path: "/org/freedesktop/login1",
        interface: "org.freedesktop.login1.Manager",
        method,
        arguments,
    })
}

/// A method that takes logind's `interactive` flag, which lets it ask for a
/// password instead of refusing.
fn interactive(method: &'static str) -> Call {
    call(method, Arguments::Flag(true))
}

impl Logind {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        Some(Self {
            offers: session.logind?,
        })
    }

    /// `auto` names the user's graphical session, also for a process that
    /// runs outside of it, as an app started by the desktop can.
    pub fn lock_call(&self) -> Call {
        call("LockSession", Arguments::Text("auto"))
    }

    pub fn sleep_call(&self) -> Option<Call> {
        self.offers.suspend.then(|| interactive("Suspend"))
    }

    /// Restart and shut down at once, without a word to the open apps, so
    /// only for a desktop without a session manager. logind logs out no
    /// desktop gracefully, so there is no log out.
    pub fn session_end(&self) -> SessionEnd {
        SessionEnd {
            restart: self.offers.reboot.then(|| interactive("Reboot")),
            shut_down: self.offers.power_off.then(|| interactive("PowerOff")),
            log_out: None,
        }
    }
}
