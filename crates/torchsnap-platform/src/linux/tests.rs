// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformSinks, ResourceName};

use super::{DisplayServer, LinuxSession};

/// A test binary sits in `target/<profile>/deps/`, outside any install, so
/// the mascot set comes from the checkout as in every debug build.
#[cfg(debug_assertions)]
#[test]
fn a_debug_build_resolves_the_mascots_from_its_checkout() {
    let (platform, _) = super::build(&LinuxSession::default(), &PlatformSinks::discard());
    let mascots = platform
        .resources
        .resolve(ResourceName::Mascots)
        .expect("the checkout has the mascot export");
    assert!(mascots.ends_with("assets/mascot"), "{}", mascots.display());
}

#[test]
fn the_session_holds_the_display_server_it_was_given() {
    for display in [
        DisplayServer::Wayland,
        DisplayServer::X11,
        DisplayServer::None,
    ] {
        assert_eq!(LinuxSession::from_environment(display).display, display);
    }
}

#[test]
fn the_default_session_has_no_display_server() {
    assert_eq!(LinuxSession::default().display, DisplayServer::None);
}
