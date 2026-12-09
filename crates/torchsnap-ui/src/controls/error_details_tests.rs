// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{TestAppContext, WindowAppearance};

use super::*;
use crate::test_support::quads::painted_quads;
use crate::test_support::ring::fill_colour;
use crate::test_support::{laid_out_height, probe};
use crate::theme::{self, Theme};

fn details() -> ErrorDetails {
    ErrorDetails::new(
        "failure",
        "No network",
        "error: dns",
        "Copy details",
        "Copied",
    )
}

#[gpui::test]
fn the_message_box_is_found_by_the_id_and_the_button_sits_below_it(cx: &mut TestAppContext) {
    let whole = laid_out_height(cx, || details().into_any_element());
    let (_, cx) = probe(cx, || details().into_any_element());
    let message = cx.debug_bounds("failure").expect("the message box");
    assert!(whole > f32::from(message.size.height));
}

/// The reason takes the look of an error banner: a fill of 10 % and an
/// edge of 30 % of the danger colour, in either appearance.
#[gpui::test]
fn the_message_box_is_drawn_in_the_error_colours(cx: &mut TestAppContext) {
    for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
        let danger = cx.update(|cx| {
            Theme::force(appearance, cx);
            theme::palette(cx).danger
        });
        let (_, cx) = probe(cx, || details().into_any_element());
        assert_eq!(
            fill_colour(cx, "failure"),
            Some(danger.opacity(0.1)),
            "{appearance:?}"
        );
        let edged = cx.update(|window, _| {
            painted_quads(window)
                .iter()
                .any(|quad| quad.border_color == danger.opacity(0.3))
        });
        assert!(edged, "{appearance:?}");
    }
}
