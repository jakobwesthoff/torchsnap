// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    InteractiveElement, IntoElement, ParentElement, Styled, TestAppContext, VisualTestContext, div,
    px,
};

use super::*;
use crate::layout::window_chrome::WindowChrome;
use crate::layout::window_chrome::tests::{client, tiled};
use crate::test_support::probe;

fn framed(
    cx: &mut TestAppContext,
    chrome: Chrome,
) -> (gpui::Bounds<gpui::Pixels>, &mut VisualTestContext) {
    probe(cx, move || {
        div()
            .h(px(300.))
            .child(
                WindowChrome::new()
                    .title("Console")
                    .chrome(chrome)
                    .child(div().size_full().debug_selector(|| "chrome-content".into())),
            )
            .into_any_element()
    })
}

#[gpui::test]
fn a_free_frame_leaves_the_margin_on_every_side(cx: &mut TestAppContext) {
    let (outer, cx) = framed(cx, client());
    let frame = cx.debug_bounds("window-chrome-frame").expect("the frame");
    let inset = px(INSET);
    assert_eq!(frame.left() - outer.left(), inset);
    assert_eq!(outer.right() - frame.right(), inset);
    assert_eq!(frame.top() - outer.top(), inset);
    assert_eq!(outer.bottom() - frame.bottom(), inset);
    assert_eq!(cx.update(|window, _| window.client_inset()), Some(inset));
    for edge in resize_edges(Tiling::default()) {
        // The selectors of the test are leaked, as GPUI looks them up by
        // a static string.
        let grip: &'static str = format!("window-resize-{edge:?}").leak();
        assert!(cx.debug_bounds(grip).is_some(), "{grip}");
    }
}

/// A tiled edge meets the screen or a neighbour: the frame reaches it and
/// nothing there resizes the window.
#[gpui::test]
fn a_tiled_edge_has_no_margin_and_no_grip(cx: &mut TestAppContext) {
    let tiling = Tiling {
        left: true,
        top: true,
        bottom: true,
        right: false,
    };
    let (outer, cx) = framed(cx, tiled(tiling));
    let frame = cx.debug_bounds("window-chrome-frame").expect("the frame");
    assert_eq!(frame.left(), outer.left());
    assert_eq!(frame.top(), outer.top());
    assert_eq!(frame.bottom(), outer.bottom());
    assert_eq!(outer.right() - frame.right(), px(INSET));
    assert!(cx.debug_bounds("window-resize-Left").is_none());
    assert!(cx.debug_bounds("window-resize-Right").is_some());
}

/// The system frames the window itself, so the app's frame asks for no
/// margin and the surface fills the window.
#[gpui::test]
fn the_system_frame_takes_no_margin(cx: &mut TestAppContext) {
    let (outer, cx) = framed(cx, Chrome::System);
    assert!(cx.debug_bounds("window-chrome-frame").is_none());
    assert!(cx.debug_bounds("window-resize-Top").is_none());
    let content = cx.debug_bounds("chrome-content").expect("the content");
    assert_eq!(content.left(), outer.left());
    assert_eq!(cx.update(|window, _| window.client_inset()), Some(px(0.)));
}

#[test]
fn a_corner_resizes_only_between_two_free_edges() {
    use ResizeEdge::*;
    assert_eq!(
        resize_edges(Tiling::default()),
        vec![
            Top,
            TopRight,
            Right,
            BottomRight,
            Bottom,
            BottomLeft,
            Left,
            TopLeft
        ]
    );
    let left_half = Tiling {
        left: true,
        top: true,
        bottom: true,
        right: false,
    };
    assert_eq!(resize_edges(left_half), vec![Right]);
    assert_eq!(resize_edges(Tiling::tiled()), vec![]);
}
