// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::size;

use super::*;

fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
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
