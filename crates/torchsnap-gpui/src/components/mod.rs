// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's stateless GPUI components, one per file: plain structs built
//! with `new(..)` and consuming setters, rendered through `RenderOnce`. They
//! hold no state across frames; selection, handlers and data come from the
//! view that builds them, and colours from the theme global
//! (`theme::palette`).
//!
//! Names and measurements follow the React components they replace (file
//! named in each module). The shape follows Zed's `ui` crate (`ListItem`,
//! `DiffStat`); that crate is GPL, so nothing here is taken from it.
//!
//! A component with a fixed height exports it as `HEIGHT`, and the
//! launcher sizes its window from these constants.

mod card;
mod key_binding_pill;
mod launcher_footer;
mod launcher_mascot;
mod result_icon;
mod result_row;
mod search_row;

pub use card::Card;
pub use key_binding_pill::KeyBindingPill;
pub use launcher_footer::LauncherFooter;
pub use launcher_mascot::LauncherMascot;
pub use result_icon::ResultIcon;
pub use result_row::ResultRow;
pub use search_row::SearchRow;

#[cfg(test)]
pub(crate) mod test_support {
    use gpui::{
        AnyElement, Bounds, Context, Pixels, TestAppContext, VisualTestContext, Window, div,
        prelude::*, px,
    };

    /// A window whose only content is one element under a debug selector.
    struct Probe {
        build: Box<dyn Fn() -> AnyElement>,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().flex_col().w(px(680.)).child(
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
    pub fn laid_out_height(
        cx: &mut TestAppContext,
        build: impl Fn() -> AnyElement + 'static,
    ) -> f32 {
        f32::from(probe(cx, build).0.size.height)
    }
}
