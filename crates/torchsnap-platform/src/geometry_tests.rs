// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn screen(x: f64, y: f64, width: f64, height: f64, display_id: u32) -> Screen {
    let frame = Rect::new(x, y, width, height);
    Screen {
        frame,
        work_area: frame,
        scale: 2.0,
        display_id,
    }
}

#[test]
fn the_cursor_is_on_the_screen_that_holds_it() {
    let screens = [
        screen(0.0, 0.0, 1440.0, 900.0, 1),
        screen(1440.0, 0.0, 1920.0, 1080.0, 2),
    ];
    assert_eq!(
        screen_at(&screens, 100.0, 100.0).map(|s| s.display_id),
        Some(1)
    );
    assert_eq!(
        screen_at(&screens, 2000.0, 500.0).map(|s| s.display_id),
        Some(2)
    );
}

#[test]
fn a_point_on_the_border_belongs_to_the_right_hand_screen() {
    let screens = [
        screen(0.0, 0.0, 1440.0, 900.0, 1),
        screen(1440.0, 0.0, 1920.0, 1080.0, 2),
    ];
    assert_eq!(
        screen_at(&screens, 1440.0, 10.0).map(|s| s.display_id),
        Some(2)
    );
}

#[test]
fn a_screen_below_the_primary_has_negative_coordinates() {
    let screens = [
        screen(0.0, 0.0, 1440.0, 900.0, 1),
        screen(0.0, -1080.0, 1920.0, 1080.0, 2),
    ];
    assert_eq!(
        screen_at(&screens, 50.0, -10.0).map(|s| s.display_id),
        Some(2)
    );
}

#[test]
fn a_point_outside_every_screen_has_none() {
    let screens = [screen(0.0, 0.0, 1440.0, 900.0, 1)];
    assert_eq!(screen_at(&screens, -5.0, 5.0), None);
    assert_eq!(screen_at(&[], 5.0, 5.0), None);
}
