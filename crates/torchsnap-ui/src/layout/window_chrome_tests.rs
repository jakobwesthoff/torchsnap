// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{InteractiveElement, IntoElement, ParentElement, Styled, TestAppContext, div, px};

use super::*;
use crate::test_support::probe;

#[gpui::test]
fn the_title_strip_takes_its_height_and_the_content_the_rest(cx: &mut TestAppContext) {
    let (frame, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(
                WindowChrome::new()
                    .title("Console")
                    .child(div().size_full().debug_selector(|| "chrome-content".into())),
            )
            .into_any_element()
    });
    let strip = cx
        .debug_bounds("window-chrome-title-strip")
        .expect("the strip");
    let body = cx.debug_bounds("chrome-content").expect("the content");
    assert_eq!(f32::from(strip.size.height), WindowChrome::TITLE_HEIGHT);
    assert_eq!(strip.top(), frame.top());
    assert_eq!(
        f32::from(body.size.height),
        300.0 - WindowChrome::TITLE_HEIGHT
    );
}

#[gpui::test]
fn the_title_is_centred(cx: &mut TestAppContext) {
    let (frame, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(WindowChrome::new().title("Console"))
            .into_any_element()
    });
    let title = cx.debug_bounds("window-chrome-title").expect("the title");
    let offset = f32::from(title.center().x - frame.center().x);
    assert!(offset.abs() <= 0.5, "off centre by {offset}");
}

#[gpui::test]
fn without_a_title_the_content_fills_the_window(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(
                WindowChrome::new()
                    .child(div().size_full().debug_selector(|| "chrome-content".into())),
            )
            .into_any_element()
    });
    assert!(cx.debug_bounds("window-chrome-title-strip").is_none());
    let body = cx.debug_bounds("chrome-content").expect("the content");
    assert_eq!(f32::from(body.size.height), 300.0);
}
