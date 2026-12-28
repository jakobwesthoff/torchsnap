// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The marker of a running KDE Plasma, which its ways share.

use crate::linux::session::LinuxSession;

/// Whether Plasma runs: its session manager, `ksmserver`, holds its name on
/// the session bus. `org.kde.Shutdown` is no marker, as the bus starts it
/// only when it is first called, and it can be installed next to another
/// desktop.
pub(super) fn runs(session: &LinuxSession) -> bool {
    session.bus_names.contains("org.kde.ksmserver")
}
