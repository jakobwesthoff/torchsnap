// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{
    Count, click, focus_first_tab_stop, laid_out_width, press, ring_pixels, target,
};
use crate::test_support::contrast::{contrast, over};
use crate::test_support::{laid_out_height, probe};

fn recording(active: bool, asked: &Rc<RefCell<Vec<bool>>>) -> FilterPill {
    let asked = asked.clone();
    FilterPill::new("errors", "Errors", active)
        .on_change(move |value, _, _| asked.borrow_mut().push(*value))
}

/// A tint that no theme token equals.
fn red() -> Hsla {
    Palette::light().error.opacity(0.99)
}

#[test]
fn an_untinted_active_pill_keeps_the_accent_in_both_themes() {
    for palette in [Palette::light(), Palette::dark()] {
        assert_eq!(
            pill_colors(&palette, None, true),
            PillColors {
                border: palette.accent.opacity(0.5),
                fill: Some(palette.accent.opacity(0.1)),
                hover: palette.accent.opacity(0.2),
                text: palette.accent,
            }
        );
    }
}

#[test]
fn an_inactive_pill_is_neutral_with_or_without_a_tint() {
    for palette in [Palette::light(), Palette::dark()] {
        let neutral = PillColors {
            border: palette.border,
            fill: None,
            hover: palette.surface_hover,
            text: palette.text_secondary,
        };
        assert_eq!(pill_colors(&palette, None, false), neutral);
        assert_eq!(pill_colors(&palette, Some(red()), false), neutral);
    }
}

#[test]
fn a_tinted_active_pill_takes_its_border_fill_hover_and_text_from_the_tint() {
    let palette = Palette::light();
    assert_eq!(
        pill_colors(&palette, Some(red()), true),
        PillColors {
            border: red().opacity(0.5),
            fill: Some(red().opacity(0.1)),
            hover: red().opacity(0.2),
            text: palette.text_primary,
        }
    );
}

#[test]
fn the_label_of_a_tinted_pill_reads_on_every_tint_fill_in_both_themes() {
    for palette in [Palette::light(), Palette::dark()] {
        let surface = gpui::Rgba::from(palette.surface);
        for tint in [
            palette.error,
            palette.warning,
            palette.accent,
            palette.text_secondary,
            palette.text_muted,
        ] {
            let colors = pill_colors(&palette, Some(tint), true);
            let fill = over(colors.fill.expect("an active pill has a fill"), surface);
            let ratio = contrast(over(colors.text, fill), fill);
            assert!(ratio >= 4.5, "{ratio} for the tint {tint:?}");
        }
    }
}

#[gpui::test]
fn only_a_tinted_pill_shows_a_dot_and_toggling_keeps_its_width(cx: &mut TestAppContext) {
    let (_, plain) = probe(cx, || target(FilterPill::new("f", "Error", true)));
    assert!(plain.debug_bounds("filter-pill-dot").is_none());

    let widths: Vec<f32> = [true, false]
        .into_iter()
        .map(|active| {
            let (_, cx) = probe(cx, move || {
                target(FilterPill::new("f", "Error", active).tint(red()).count(3))
            });
            let dot = cx.debug_bounds("filter-pill-dot").expect("a dot");
            assert_eq!(f32::from(dot.size.width), FilterPill::DOT);
            f32::from(cx.debug_bounds("target").expect("laid out").size.width)
        })
        .collect();
    assert_eq!(widths[0], widths[1]);
}

#[gpui::test]
fn the_pill_takes_its_fixed_height_and_a_count_widens_it(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        FilterPill::new("f", "Errors", false).into_any_element()
    });
    assert_eq!(height, FilterPill::HEIGHT);
    let plain = laid_out_width(cx, || FilterPill::new("f", "Errors", false));
    let counted = laid_out_width(cx, || FilterPill::new("f", "Errors", false).count(12));
    assert!(counted > plain, "{counted} is not wider than {plain}");
}

#[gpui::test]
fn a_click_asks_for_the_opposite_value(cx: &mut TestAppContext) {
    for shown in [false, true] {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let asked = asked.clone();
            move || target(recording(shown, &asked))
        });
        click(cx);
        assert_eq!(*asked.borrow(), [!shown]);
    }
}

#[gpui::test]
fn enter_and_space_ask_for_the_opposite_value(cx: &mut TestAppContext) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, {
        let asked = asked.clone();
        move || target(recording(false, &asked))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(*asked.borrow(), [true, true]);
}

#[gpui::test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "needs the macOS screenshot harness, see 01M8AC4Q09H5QT3HCNJJA67E5C-run-the-screenshot-harness-and-its-tests-on-linux.md"
)]
fn a_disabled_pill_asks_for_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || {
            let count = count.clone();
            target(
                FilterPill::new("f", "Errors", false)
                    .disabled(true)
                    .on_change(move |_, _, _| count.bump()),
            )
        }
    });
    click(cx);
    focus_first_tab_stop(cx);
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(count.get(), 0);
    let (before, after) = ring_pixels(
        || {
            FilterPill::new("f", "Errors", false)
                .disabled(true)
                .into_any_element()
        },
        1,
    );
    assert_eq!(before, after, "a disabled control takes no focus ring");
}

#[test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "needs the macOS screenshot harness, see 01M8AC4Q09H5QT3HCNJJA67E5C-run-the-screenshot-harness-and-its-tests-on-linux.md"
)]
fn the_pill_is_a_tab_stop_and_shows_the_focus_ring() {
    let (before, after) = ring_pixels(
        || FilterPill::new("f", "Errors", false).into_any_element(),
        1,
    );
    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[test]
fn the_pill_is_a_toggle_button_named_by_its_text() {
    assert_eq!(
        FilterPill::new("f", "Errors", true).accessible(),
        &Accessible::labelled(Role::Button, "Errors")
    );
}

#[test]
fn the_count_is_the_value_of_the_pill() {
    let pill = FilterPill::new("f", "Errors", true).count(3);
    assert_eq!(pill.accessible().value.as_deref(), Some("3"));
}
