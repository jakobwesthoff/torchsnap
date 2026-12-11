// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{TestAppContext, WindowBounds, WindowDecorations, point, px, size};

use super::*;

#[gpui::test]
fn an_auxiliary_window_has_its_title_size_and_minimum(cx: &mut TestAppContext) {
    let options = cx
        .update(|cx| auxiliary_options(WindowId::Update, (560.0, 480.0), (460.0, 360.0), None, cx));
    let titlebar = options.titlebar.expect("a title bar");
    assert_eq!(titlebar.title, Some("Software Update".into()));
    assert!(titlebar.appears_transparent);
    assert_eq!(titlebar.traffic_light_position, None);
    assert_eq!(options.window_min_size, Some(size(px(460.0), px(360.0))));
    let Some(WindowBounds::Windowed(bounds)) = options.window_bounds else {
        panic!("the window opens windowed");
    };
    assert_eq!(bounds.size, size(px(560.0), px(480.0)));
    let display = cx.update(|cx| {
        cx.primary_display()
            .expect("the test platform has a display")
    });
    assert_eq!(bounds.center(), display.bounds().center());
}

#[gpui::test]
fn an_auxiliary_window_asks_to_draw_its_own_frame(cx: &mut TestAppContext) {
    let options = cx.update(|cx| {
        auxiliary_options(
            WindowId::Settings,
            (560.0, 480.0),
            (460.0, 360.0),
            Some((14.0, 14.0)),
            cx,
        )
    });
    assert!(matches!(
        options.window_decorations,
        Some(WindowDecorations::Client)
    ));
    assert_eq!(
        options
            .titlebar
            .and_then(|titlebar| titlebar.traffic_light_position),
        Some(point(px(14.0), px(14.0)))
    );
}
