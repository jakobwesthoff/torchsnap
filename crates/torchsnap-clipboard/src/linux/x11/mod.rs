// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The X11 clipboard: XFixes for the owner changes, conversions of the
//! `CLIPBOARD` selection for the content.
//!
//! Each thread owns its connection and nothing shares one, so no thread
//! reads another's events. The X server sends a connection its events and
//! replies in the order it produces them, so a new owner's change arrives
//! before that owner's answer to a conversion; the capture relies on it.

mod atoms;
mod capture;
mod protocol;
mod reader;
mod wait;
mod watch;

use crate::watch_handle::WatchHandle;
use crate::{ClipboardError, OnChange};

/// The `CLIPBOARD` selection of the X server the environment names, also
/// Xwayland's on a Wayland desktop.
#[derive(Debug, Default)]
pub struct X11Clipboard {
    _private: (),
}

impl X11Clipboard {
    /// No connection yet: the watch connects on `watch`.
    pub fn new() -> Self {
        X11Clipboard::default()
    }

    /// Connects, checks for XFixes, and calls `on_change` for every
    /// owner change after this call; the clipboard as it is now is not
    /// reported. When the connection breaks (an Xwayland crash) the
    /// watch connects again and logs the gap.
    pub fn watch(&self, on_change: OnChange) -> Result<WatchHandle, ClipboardError> {
        watch::start(on_change)
    }
}
