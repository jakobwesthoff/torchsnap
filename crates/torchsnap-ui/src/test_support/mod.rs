// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers for tests of GPUI views, behind the `test-support` feature: a
//! layout probe that measures an element, and the screenshot harness.

pub mod contrast;
pub mod quads;
pub mod ring;
pub mod screenshot;
pub mod scrollbars;

use gpui::{
    AnyElement, Bounds, Context, Pixels, TestAppContext, VisualTestContext, Window, div,
    prelude::*, px,
};

/// The standard theme in both appearances, light first, for a test that
/// checks a colour's resolution in each.
pub fn both_themes() -> [crate::theme::Theme; 2] {
    use crate::theme::{Appearance, Colors, Fonts, Metrics, Theme};
    [
        (Appearance::Light, Colors::light()),
        (Appearance::Dark, Colors::dark()),
    ]
    .map(|(appearance, colors)| Theme {
        appearance,
        colors,
        metrics: Metrics::standard(),
        fonts: Fonts {
            sans: crate::assets::FONT_FAMILY,
            mono: crate::assets::MONO_FONT_FAMILY,
        },
        reduce_motion: false,
    })
}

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

/// English sample wording of the recorder's strings, for the recorder's
/// tests and the visual tests of its stories.
pub fn sample_recorder_text() -> crate::controls::shortcut_recorder::RecorderText {
    crate::controls::shortcut_recorder::RecorderText {
        hint_idle: "Hold ⌃, ⌥ or ⌘ and press a key. F-keys work on their own. Esc cancels.".into(),
        hint_rejected: "Add ⌃, ⌥ or ⌘. Without one, the key would stop working in every other app."
            .into(),
        cancel: "Cancel shortcut recording".into(),
        change_button: "Change".into(),
        waiting: "waiting…".into(),
        group: "Shortcut".into(),
        not_set: "not set".into(),
        change_name: |label, combo| match label {
            Some(label) => format!("Change shortcut: {label}, now {combo}"),
            None => format!("Change shortcut, now {combo}"),
        },
        committed: |combo| format!("Shortcut set to {combo}"),
    }
}
