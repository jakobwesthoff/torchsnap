// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers for tests of GPUI views, behind the `test-support` feature: a
//! layout probe that measures an element, and the screenshot harness.

pub mod contrast;
pub mod ring;
pub mod screenshot;
pub mod visual;

use gpui::{
    AnyElement, Bounds, Context, Pixels, TestAppContext, VisualTestContext, Window, div,
    prelude::*, px,
};

/// A window whose only content is one element under a debug selector.
struct Probe {
    build: Box<dyn Fn() -> AnyElement>,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::theme::window_root(cx)
            .flex()
            .flex_col()
            .w(px(680.))
            .child(
                div()
                    .debug_selector(|| "probe".into())
                    .child((self.build)()),
            )
    }
}

/// Draws `build`'s element in a new test window, laid out at the
/// card's width, and returns its bounds with the window's context.
pub fn probe(
    cx: &mut TestAppContext,
    build: impl Fn() -> AnyElement + 'static,
) -> (Bounds<Pixels>, &mut VisualTestContext) {
    let (_, cx) = cx.add_window_view(|_, _| Probe {
        build: Box::new(build),
    });
    let bounds = cx
        .debug_bounds("probe")
        .expect("debug builds record the probe's bounds");
    (bounds, cx)
}

/// The height `build`'s element takes. Text heights come from the
/// components' fixed line heights, so the test platform's fake glyph
/// metrics do not change it.
pub fn laid_out_height(cx: &mut TestAppContext, build: impl Fn() -> AnyElement + 'static) -> f32 {
    f32::from(probe(cx, build).0.size.height)
}
