// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{OverlayCreation, PlatformSinks, ResourceName};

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

fn overlay_creation(display: DisplayServer) -> OverlayCreation {
    let (_, main_thread) = super::build(
        &LinuxSession::from_environment(display),
        &PlatformSinks::discard(),
    );
    main_thread.overlay.creation()
}

#[test]
fn a_session_with_a_display_server_opens_the_launcher_as_a_dialog() {
    assert_eq!(
        overlay_creation(DisplayServer::Wayland),
        OverlayCreation::Dialog
    );
    assert_eq!(
        overlay_creation(DisplayServer::X11),
        OverlayCreation::Dialog
    );
}

/// The unsupported overlay has no work area, so the launcher is closed
/// again before it shows.
#[test]
fn a_headless_session_keeps_the_unsupported_overlay() {
    let (_, main_thread) = super::build(&LinuxSession::default(), &PlatformSinks::discard());
    assert_eq!(main_thread.overlay.creation(), OverlayCreation::Popup);
    assert_eq!(
        main_thread
            .overlay
            .work_area(Some(crate::Rect::new(0.0, 0.0, 800.0, 600.0))),
        None
    );
}

#[test]
fn a_session_without_gio_launches_no_app() {
    let (platform, _) = super::build(&LinuxSession::default(), &PlatformSinks::discard());

    let error = platform
        .app_launcher
        .launch(
            std::path::Path::new("/usr/share/applications/org.gnome.Calculator.desktop"),
            &crate::OpenLimit::none(),
        )
        .expect_err("no launcher");

    assert!(
        matches!(error, crate::PlatformError::Unsupported { .. }),
        "{error}"
    );
}

#[test]
fn a_headless_session_has_no_clipboard() {
    let (platform, _) = super::build(&LinuxSession::default(), &PlatformSinks::discard());

    let error = platform
        .clipboard
        .write(
            vec![crate::ClipContent::Text("copied".to_owned())],
            &crate::WriteMarks::default(),
        )
        .expect_err("no clipboard");

    assert!(
        matches!(error, crate::PlatformError::Unsupported { .. }),
        "{error}"
    );
}
