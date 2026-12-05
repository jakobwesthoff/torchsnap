// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A wrapper that lets a test find an element by name.

use gpui::{InteractiveElement, IntoElement, ParentElement, div};

/// Wraps `element` in a box that tests find under `selector`
/// (`VisualTestContext::debug_bounds`). GPUI keeps debug selectors out of
/// builds that are not tests, so the wrapper costs a box and nothing else
/// in a shipped app, which is why it is not behind the `test-support`
/// feature.
pub fn selectable(selector: impl Into<String>, element: impl IntoElement) -> impl IntoElement {
    let selector = selector.into();
    div().debug_selector(move || selector).child(element)
}

#[cfg(test)]
mod tests {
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
}
