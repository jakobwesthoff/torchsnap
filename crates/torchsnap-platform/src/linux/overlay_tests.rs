// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use raw_window_handle::{RawWindowHandle, WaylandWindowHandle};

use super::*;

fn wayland_handle() -> RawWindowHandle {
    static SURFACE: u8 = 0;
    RawWindowHandle::Wayland(WaylandWindowHandle::new(
        std::ptr::NonNull::from(&SURFACE).cast(),
    ))
}

fn session(display: DisplayServer) -> LinuxSession {
    LinuxSession::from_environment(display)
}

#[test]
fn a_wayland_session_gets_the_dialog() {
    assert!(DialogOverlay::from_session(&session(DisplayServer::Wayland)).is_some());
}

#[test]
fn an_x11_session_gets_no_dialog_as_it_places_the_window_itself() {
    assert!(DialogOverlay::from_session(&session(DisplayServer::X11)).is_none());
}

#[test]
fn a_headless_session_gets_no_dialog() {
    assert!(DialogOverlay::from_session(&LinuxSession::default()).is_none());
}

#[test]
fn the_dialog_opens_as_a_dialog() {
    assert_eq!(DialogOverlay.creation(), OverlayCreation::Dialog);
}

// GNOME's and KDE Plasma's shortcuts take no focus from the launcher, so a
// toggle right after a focus loss is a new request.
#[test]
fn the_dialog_gives_a_toggle_after_a_focus_loss_no_grace() {
    assert_eq!(DialogOverlay.focus_loss_toggle_grace(), Duration::ZERO);
}

#[test]
fn the_work_area_is_the_display_below_the_top_bar() {
    let display = Rect::new(1920.0, 0.0, 2560.0, 1440.0);
    assert_eq!(
        DialogOverlay.work_area(Some(display)),
        Some(Rect::new(
            1920.0,
            TOP_BAR_HEIGHT,
            2560.0,
            1440.0 - TOP_BAR_HEIGHT
        ))
    );
}

#[test]
fn without_a_display_there_is_no_work_area() {
    assert_eq!(DialogOverlay.work_area(None), None);
}

#[test]
fn placing_leaves_the_size_of_the_frame_to_the_app() {
    let frame = Rect::new(400.0, 200.0, 680.0, 512.0);
    assert_eq!(
        DialogOverlay
            .place(wayland_handle(), frame)
            .expect("placing never fails"),
        Placed::ResizeTo {
            width: 680.0,
            height: 512.0
        }
    );
}

#[test]
fn preparing_and_showing_ask_nothing_of_the_compositor() {
    DialogOverlay
        .prepare(wayland_handle())
        .expect("preparing never fails");
    DialogOverlay
        .show(wayland_handle())
        .expect("showing never fails");
}
