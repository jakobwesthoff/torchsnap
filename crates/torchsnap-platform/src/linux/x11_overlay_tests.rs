// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn left_monitor() -> Rect {
    Rect::new(0.0, 0.0, 1920.0, 1080.0)
}

fn right_monitor() -> Rect {
    Rect::new(1920.0, 0.0, 2560.0, 1440.0)
}

#[test]
fn only_an_x11_session_gets_the_x11_overlay() {
    let session = |display| LinuxSession::from_environment(display);
    assert!(X11Overlay::from_session(&session(DisplayServer::X11)).is_some());
    assert!(X11Overlay::from_session(&session(DisplayServer::Wayland)).is_none());
    assert!(X11Overlay::from_session(&LinuxSession::default()).is_none());
}

// XFCE's shortcut takes the focus from the launcher before the toggle
// arrives, so a toggle right after a focus loss keeps it hidden.
#[test]
fn a_toggle_shortly_after_a_focus_loss_counts_as_the_shortcuts_press() {
    let overlay = X11Overlay::from_session(&LinuxSession::from_environment(DisplayServer::X11))
        .expect("X11 gets the X11 overlay");

    assert_eq!(
        overlay.focus_loss_toggle_grace(),
        Duration::from_millis(300)
    );
}

#[test]
fn the_work_area_is_the_monitor_under_the_pointer() {
    let monitors = [left_monitor(), right_monitor()];
    assert_eq!(
        work_area_under_pointer(&monitors, (2000.0, 300.0), None),
        Some(right_monitor())
    );
    assert_eq!(
        work_area_under_pointer(&monitors, (10.0, 10.0), None),
        Some(left_monitor())
    );
}

#[test]
fn a_pointer_on_no_monitor_takes_the_first_one() {
    let monitors = [left_monitor(), right_monitor()];
    assert_eq!(
        work_area_under_pointer(&monitors, (-5.0, 5000.0), None),
        Some(left_monitor())
    );
}

#[test]
fn without_monitors_there_is_no_work_area() {
    assert_eq!(work_area_under_pointer(&[], (0.0, 0.0), None), None);
}

/// The panel of an XFCE session sits at the top and the dock at the
/// bottom, so the desktop work area is the monitor without their strips.
#[test]
fn the_desktop_work_area_cuts_the_monitor_down() {
    let desktop = Rect::new(0.0, 28.0, 1920.0, 1000.0);
    assert_eq!(
        work_area_under_pointer(&[left_monitor()], (10.0, 10.0), Some(desktop)),
        Some(desktop)
    );
}

/// `_NET_WORKAREA` spans every monitor, so on a monitor it only partly
/// covers, the part that overlaps is the work area.
#[test]
fn the_desktop_work_area_is_cut_to_the_monitor_under_the_pointer() {
    let desktop = Rect::new(0.0, 28.0, 4480.0, 1412.0);
    assert_eq!(
        work_area_under_pointer(
            &[left_monitor(), right_monitor()],
            (100.0, 100.0),
            Some(desktop)
        ),
        Some(Rect::new(0.0, 28.0, 1920.0, 1052.0))
    );
}

/// A work area that misses the monitor altogether is no information
/// about it.
#[test]
fn a_desktop_work_area_that_misses_the_monitor_is_ignored() {
    let desktop = Rect::new(5000.0, 0.0, 100.0, 100.0);
    assert_eq!(
        work_area_under_pointer(&[left_monitor()], (10.0, 10.0), Some(desktop)),
        Some(left_monitor())
    );
}

#[test]
fn the_overlay_works_in_logical_pixels_with_y_growing_upwards() {
    let work_area = Rect::new(0.0, 56.0, 3840.0, 2104.0);
    let mirrored = to_overlay_coordinates(work_area, 2.0);
    assert_eq!(mirrored, Rect::new(0.0, -1080.0, 1920.0, 1052.0));
    assert_eq!(
        mirrored.top(),
        -28.0,
        "the top edge of the work area is 28 logical pixels below the screen's top"
    );
}

#[test]
fn a_frame_maps_back_to_the_position_of_its_top_left_corner() {
    let work_area = to_overlay_coordinates(Rect::new(0.0, 28.0, 1920.0, 1052.0), 1.0);
    // A 680x512 window whose top is 263 pixels below the work area's top.
    let frame = Rect::new(620.0, work_area.top() - 263.0 - 512.0, 680.0, 512.0);
    assert_eq!(window_origin(frame, 1.0), (620, 291));
}

#[test]
fn the_position_of_a_frame_is_in_device_pixels() {
    let frame = Rect::new(100.0, -300.0, 200.0, 100.0);
    assert_eq!(window_origin(frame, 2.0), (200, 400));
}

#[test]
fn the_scale_is_the_ratio_of_the_screen_in_pixels_to_the_display_in_logical_pixels() {
    assert_eq!(
        scale_of(3840, Some(Rect::new(0.0, 0.0, 1920.0, 1080.0))),
        2.0
    );
    assert_eq!(
        scale_of(1920, Some(Rect::new(0.0, 0.0, 1920.0, 1080.0))),
        1.0
    );
}

#[test]
fn without_a_display_the_scale_is_one() {
    assert_eq!(scale_of(1920, None), 1.0);
    assert_eq!(scale_of(1920, Some(Rect::new(0.0, 0.0, 0.0, 0.0))), 1.0);
}
