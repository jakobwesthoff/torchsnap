// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which of the clipboards of `torchsnap-clipboard` a session gets.
//!
//! The way of this service is a split (`docs/development.md`, "Linux
//! desktops"): each mechanism is its own implementation, chosen here.

use std::sync::Arc;

use torchsnap_clipboard::{ClipboardError, DataControlClipboard, X11Clipboard, XServer};

use super::session::{DisplayServer, LinuxSession};
use crate::Clipboard;
use crate::clipboard_backend::Backend;

#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// The compositor's data-control protocol.
    DataControl,
    /// The X server, on a Wayland desktop Xwayland.
    X11(XServer),
}

/// The clipboard of `session`, or `None` where nothing reaches one without
/// a focused window.
pub(super) fn from_session(session: &LinuxSession) -> Option<Arc<dyn Clipboard>> {
    let route = route(session, DataControlClipboard::check_available);
    log::info!(route:? = route; "Chose how to watch the clipboard: {route:?}");
    match route? {
        Route::DataControl => Some(Arc::new(Backend(DataControlClipboard::new()))),
        Route::X11(server) => Some(Arc::new(Backend(X11Clipboard::new(server)))),
    }
}

/// `check_data_control` connects to the compositor, so only a Wayland
/// session calls it.
fn route(
    session: &LinuxSession,
    check_data_control: impl FnOnce() -> Result<(), ClipboardError>,
) -> Option<Route> {
    match session.display {
        DisplayServer::Wayland => match check_data_control() {
            Ok(()) => Some(Route::DataControl),
            Err(error) => {
                log::debug!(reason:% = error; "Could not use data-control for the clipboard: {error}");
                session.x11_display.then_some(Route::X11(XServer::Xwayland))
            }
        },
        DisplayServer::X11 => Some(Route::X11(XServer::Native)),
        DisplayServer::None => None,
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
