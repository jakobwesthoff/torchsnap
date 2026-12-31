// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn session(display: DisplayServer, x11_display: bool) -> LinuxSession {
    LinuxSession {
        display,
        x11_display,
        ..LinuxSession::default()
    }
}

/// Any error stands for a compositor without data-control.
fn refused() -> Result<(), ClipboardError> {
    Err(ClipboardError::NothingToWrite)
}

fn not_asked() -> Result<(), ClipboardError> {
    panic!("only a Wayland session asks the compositor")
}

#[test]
fn a_compositor_with_data_control_gets_it_whether_or_not_xwayland_runs() {
    for x11_display in [true, false] {
        assert_eq!(
            route(&session(DisplayServer::Wayland, x11_display), || Ok(())),
            Some(Route::DataControl)
        );
    }
}

#[test]
fn a_compositor_without_data_control_goes_through_xwayland() {
    assert_eq!(
        route(&session(DisplayServer::Wayland, true), refused),
        Some(Route::X11(XServer::Xwayland))
    );
}

#[test]
fn a_compositor_with_neither_has_no_clipboard() {
    assert_eq!(
        route(&session(DisplayServer::Wayland, false), refused),
        None
    );
}

#[test]
fn an_x11_session_takes_x11_and_asks_no_compositor() {
    assert_eq!(
        route(&session(DisplayServer::X11, true), not_asked),
        Some(Route::X11(XServer::Native))
    );
}

/// Tests and headless runs on a desktop have `DISPLAY` set and must not
/// reach the user's clipboard.
#[test]
fn a_headless_run_has_no_clipboard_even_with_an_x11_display() {
    assert_eq!(route(&session(DisplayServer::None, true), not_asked), None);
}
