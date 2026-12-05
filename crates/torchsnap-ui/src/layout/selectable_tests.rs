// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Styled, TestAppContext, px};

use super::*;
use crate::test_support::probe;

#[gpui::test]
fn the_wrapper_is_found_by_its_selector_and_is_as_big_as_its_element(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .w(px(120.))
            .child(selectable("target", div().w(px(80.)).h(px(24.))))
            .into_any_element()
    });
    let bounds = cx.debug_bounds("target").expect("the selector is known");
    assert_eq!(f32::from(bounds.size.height), 24.);
    assert!(cx.debug_bounds("other").is_none());
}

#[gpui::test]
fn a_selector_can_be_built_at_run_time(cx: &mut TestAppContext) {
    let id = 7;
    let (_, cx) = probe(cx, move || {
        selectable(format!("row-{id}"), div().h(px(10.))).into_any_element()
    });
    assert!(cx.debug_bounds("row-7").is_some());
}
