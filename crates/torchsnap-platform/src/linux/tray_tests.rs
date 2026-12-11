// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformSinks, TrayMenuItem};

use super::super::{DisplayServer, LinuxSession};

#[test]
fn the_linux_platform_accepts_every_tray_call() {
    for display in [
        DisplayServer::Wayland,
        DisplayServer::X11,
        DisplayServer::None,
    ] {
        let (_, main_thread) = crate::linux::build(
            &LinuxSession::from_environment(display),
            &PlatformSinks::discard(),
        );
        let tray = &main_thread.tray;
        let menu = vec![TrayMenuItem::Separator];

        assert!(tray.show(b"png", menu).is_ok());
        assert!(tray.set_label("quit", "Quit").is_ok());
        assert!(tray.set_visible("quit", false).is_ok());
        assert_eq!(tray.id(), None);
    }
}
