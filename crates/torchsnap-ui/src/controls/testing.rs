// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shared steps of the control tests: draw one control in the layout
//! probe, then click it, focus it by Tab and press keys the way a person
//! does.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    ParentElement, Styled, VisualTestContext, div,
};

/// Counts how often a handler ran.
#[derive(Clone, Default)]
pub(crate) struct Count(Rc<Cell<usize>>);

impl Count {
    pub(crate) fn bump(&self) {
        self.0.set(self.0.get() + 1);
    }

    pub(crate) fn get(&self) -> usize {
        self.0.get()
    }
}

/// Wraps `control` so that it keeps its own width (the probe stretches
/// its content across the card) and can be found by [`click`].
pub(crate) fn target(control: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .child(div().debug_selector(|| "target".into()).child(control))
        .into_any_element()
}

/// A click in the middle of the control [`target`] wrapped.
pub(crate) fn click(cx: &mut VisualTestContext) {
    click_selector(cx, "target");
}

/// A click in the middle of the element with the debug selector `selector`.
pub(crate) fn click_selector(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect("the element was laid out");
    cx.simulate_click(bounds.center(), Modifiers::default());
}

/// Moves focus to the first tab stop, the way Tab does from a fresh
/// window, and draws the frame that registers its key handlers. The Tab
/// key down comes first because a focus ring shows only after keyboard
/// input.
pub(crate) fn focus_first_tab_stop(cx: &mut VisualTestContext) {
    focus_tab_stop(cx, 1);
}

/// Like [`focus_first_tab_stop`], for the `n`th tab stop.
pub(crate) fn focus_tab_stop(cx: &mut VisualTestContext, n: usize) {
    // The tab order is collected while a frame paints.
    cx.run_until_parked();
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse("tab").expect("tab is a valid key"),
        is_held: false,
        prefer_character_input: false,
    });
    for _ in 0..n {
        cx.update(|window, cx| window.focus_next(cx));
        cx.run_until_parked();
    }
}

/// Presses and releases `key` (a GPUI keystroke such as `enter`). The
/// focused element's keyboard click fires on the release.
pub(crate) fn press(cx: &mut VisualTestContext, key: &str) {
    let keystroke = Keystroke::parse(key).expect("the test names a valid key");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
}

/// Whether some painted quad has a border in `colour`, which is how the
/// focus ring shows.
pub(crate) fn paints_border(cx: &mut VisualTestContext, colour: gpui::Hsla) -> bool {
    cx.update(|window, _| {
        window
            .painted_quads()
            .iter()
            .any(|quad| quad.border_color == colour && quad.border_widths.top.0 > 0.0)
    })
}

/// Whether some painted quad is filled with the solid `colour`.
pub(crate) fn paints_background(cx: &mut VisualTestContext, colour: gpui::Hsla) -> bool {
    cx.update(|window, _| {
        window
            .painted_quads()
            .iter()
            .any(|quad| quad.background.as_solid() == Some(colour))
    })
}

/// The width a control takes when it keeps its natural width.
pub(crate) fn laid_out_width<E: IntoElement>(
    cx: &mut gpui::TestAppContext,
    build: impl Fn() -> E + 'static,
) -> f32 {
    let (_, cx) = crate::test_support::probe(cx, move || target(build()));
    let bounds = cx.debug_bounds("target").expect("the control was laid out");
    f32::from(bounds.size.width)
}
