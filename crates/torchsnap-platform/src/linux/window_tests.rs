// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use raw_window_handle::{RawWindowHandle, WaylandWindowHandle};

use crate::PlatformSinks;

use super::super::{DisplayServer, LinuxSession};

fn wayland_handle() -> RawWindowHandle {
    static SURFACE: u8 = 0;
    RawWindowHandle::Wayland(WaylandWindowHandle::new(
        std::ptr::NonNull::from(&SURFACE).cast(),
    ))
}

#[test]
fn the_linux_platform_accepts_both_calls_on_a_titled_window() {
    for display in [
        DisplayServer::Wayland,
        DisplayServer::X11,
        DisplayServer::None,
    ] {
        let (_, main_thread) = crate::linux::build(
            &LinuxSession::from_environment(display),
            &PlatformSinks::discard(),
        );
        let window = &main_thread.auxiliary_window;

        assert!(window.set_collection_behavior(wayland_handle()).is_ok());
        assert!(window.set_close_enabled(wayland_handle(), false).is_ok());
        assert!(window.set_close_enabled(wayland_handle(), true).is_ok());
    }
}
