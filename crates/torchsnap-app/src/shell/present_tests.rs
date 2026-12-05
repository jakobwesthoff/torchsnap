// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::size;

use super::*;

fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

/// A 1512x982 laptop screen with a 33 pt menu bar, and an external
/// 2560x1440 screen to its right whose bottom edges line up.
fn two_screens() -> torchsnap_platform::fake::Fake {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.state().screens = vec![
        Screen {
            frame: Rect::new(0.0, 0.0, 1512.0, 982.0),
            work_area: Rect::new(0.0, 0.0, 1512.0, 949.0),
            scale: 2.0,
            display_id: 1,
        },
        Screen {
            frame: Rect::new(1512.0, 0.0, 2560.0, 1440.0),
            work_area: Rect::new(1512.0, 70.0, 2560.0, 1345.0),
            scale: 1.0,
            display_id: 2,
        },
    ];
    fake
}

fn panel_screen_with_cursor(cursor: (f64, f64)) -> Option<u32> {
    let fake = two_screens();
    fake.state().cursor = cursor;
    panel_screen(&fake.main_thread()).map(|screen| screen.display_id)
}

#[test]
fn a_panel_goes_to_the_screen_under_the_cursor() {
    assert_eq!(panel_screen_with_cursor((2000.0, 500.0)), Some(2));
    assert_eq!(panel_screen_with_cursor((100.0, 900.0)), Some(1));
}

#[test]
fn the_border_between_screens_belongs_to_the_right_one() {
    assert_eq!(panel_screen_with_cursor((1512.0, 10.0)), Some(2));
}

#[test]
fn a_panel_falls_back_to_the_primary_screen() {
    assert_eq!(panel_screen_with_cursor((-50.0, -50.0)), Some(1));
    let fake = torchsnap_platform::fake::Fake::new();
    fake.state().screens.clear();
    assert_eq!(panel_screen(&fake.main_thread()), None);
}

#[test]
fn centred_origin_puts_the_window_in_the_middle_of_the_visible_area() {
    let origin = centred_origin(bounds(0., 25., 1440., 875.), size(px(720.), px(520.)));
    assert_eq!((origin.x, origin.y), (px(360.), px(25. + 177.5)));
}

#[test]
fn centred_origin_follows_a_display_that_does_not_start_at_zero() {
    let origin = centred_origin(bounds(1440., 0., 1920., 1080.), size(px(600.), px(400.)));
    assert_eq!((origin.x, origin.y), (px(1440. + 660.), px(340.)));
}

#[test]
fn centred_origin_never_leaves_the_visible_area() {
    let origin = centred_origin(bounds(10., 20., 500., 300.), size(px(900.), px(700.)));
    assert_eq!((origin.x, origin.y), (px(10.), px(20.)));
}
