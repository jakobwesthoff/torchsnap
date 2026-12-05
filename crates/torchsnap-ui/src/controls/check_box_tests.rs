// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext};

use super::*;
use crate::controls::testing::{laid_out_width, paints_background};
use crate::test_support::{laid_out_height, probe};

#[gpui::test]
fn the_box_is_16_points_square_checked_or_not(cx: &mut TestAppContext) {
    for checked in [false, true] {
        let height = laid_out_height(cx, move || {
            check_box(checked, &Colors::light(), &Metrics::standard()).into_any_element()
        });
        assert_eq!(height, BOX);
        let width = laid_out_width(cx, move || {
            check_box(checked, &Colors::light(), &Metrics::standard())
        });
        assert_eq!(width, BOX);
    }
}

#[gpui::test]
fn a_checked_box_is_filled_in_the_accent_and_an_unchecked_one_in_the_surface(
    cx: &mut TestAppContext,
) {
    for (checked, expected) in [(true, "accent"), (false, "surface")] {
        let (_, cx) = probe(cx, move || {
            check_box(checked, &Colors::light(), &Metrics::standard()).into_any_element()
        });
        let palette = Colors::light();
        let fill = if checked {
            palette.accent
        } else {
            palette.surface
        };
        let other = if checked {
            palette.surface
        } else {
            palette.accent
        };
        assert!(paints_background(cx, fill), "{expected}");
        assert!(!paints_background(cx, other), "not the other fill");
    }
}
