// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the desktop session offers this process, read once at start.
//! [`super::build`] chooses every Linux service from it.

/// What the desktop session offers this process. The only Linux code that
/// reads the desktop session's environment. A field is a fact or a usable
/// handle, never "feature X is on", and exists only where a service's
/// `from_session` reads it. The default is a session that offers nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinuxSession {
    /// The display server GPUI connected to.
    pub display: DisplayServer,
}

/// The display server a process draws its windows on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayServer {
    Wayland,
    X11,
    /// No display server: GPUI runs headless.
    #[default]
    None,
}

impl LinuxSession {
    /// The session of this process. `display` is GPUI's own choice, so the
    /// session never repeats GPUI's rule for picking a display server.
    pub fn from_environment(display: DisplayServer) -> Self {
        Self { display }
    }
}
