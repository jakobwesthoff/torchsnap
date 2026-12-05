// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Entity, TestAppContext};

use super::*;

fn overlay(reduce_motion: bool, cx: &mut TestAppContext) -> Entity<MascotInfoOverlay> {
    cx.update(|cx| {
        Theme::set_reduce_motion(reduce_motion, cx);
        cx.new(|_| MascotInfoOverlay::new())
    })
}

fn phase(overlay: &Entity<MascotInfoOverlay>, cx: &mut TestAppContext) -> Phase {
    overlay.read_with(cx, |overlay, _| overlay.phase())
}

fn show(overlay: &Entity<MascotInfoOverlay>, cx: &mut TestAppContext) {
    overlay.update(cx, |overlay, cx| overlay.show("Snappy waves.", cx));
}

#[gpui::test]
fn the_text_stays_three_seconds_then_fades_for_a_short_while(cx: &mut TestAppContext) {
    let overlay = overlay(false, cx);
    show(&overlay, cx);
    assert_eq!(phase(&overlay, cx), Phase::Shown);

    cx.executor()
        .advance_clock(VISIBLE_DURATION - Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(phase(&overlay, cx), Phase::Shown);

    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(phase(&overlay, cx), Phase::FadingOut);

    cx.executor().advance_clock(FADE_DURATION);
    cx.run_until_parked();
    assert_eq!(phase(&overlay, cx), Phase::Hidden);
}

#[gpui::test]
fn reduced_motion_hides_in_one_step(cx: &mut TestAppContext) {
    let overlay = overlay(true, cx);
    show(&overlay, cx);
    cx.executor().advance_clock(VISIBLE_DURATION);
    cx.run_until_parked();
    assert_eq!(phase(&overlay, cx), Phase::Hidden);
}

#[gpui::test]
fn showing_again_restarts_the_three_seconds(cx: &mut TestAppContext) {
    let overlay = overlay(false, cx);
    show(&overlay, cx);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    show(&overlay, cx);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(
        phase(&overlay, cx),
        Phase::Shown,
        "4 s after the first show, 2 s after the second"
    );
}

#[gpui::test]
fn hiding_by_hand_fades_out_and_ignores_a_hidden_overlay(cx: &mut TestAppContext) {
    let overlay = overlay(false, cx);
    overlay.update(cx, |overlay, cx| overlay.hide(cx));
    assert_eq!(phase(&overlay, cx), Phase::Hidden);
    show(&overlay, cx);
    overlay.update(cx, |overlay, cx| overlay.hide(cx));
    assert_eq!(phase(&overlay, cx), Phase::FadingOut);
    cx.executor().advance_clock(FADE_DURATION);
    cx.run_until_parked();
    assert_eq!(phase(&overlay, cx), Phase::Hidden);
}

#[gpui::test]
fn the_shown_text_is_a_node_keyed_by_the_step_of_the_overlay(cx: &mut TestAppContext) {
    let overlay = overlay(false, cx);
    show(&overlay, cx);
    let first = overlay.read_with(cx, |overlay, _| overlay.text_node());
    assert_eq!(first.text().as_ref(), "Snappy waves.");
    show(&overlay, cx);
    let second = overlay.read_with(cx, |overlay, _| overlay.text_node());
    assert_ne!(first.id(), second.id());
}

#[gpui::test]
fn the_shown_text_is_announced_as_a_status(cx: &mut TestAppContext) {
    let overlay = overlay(false, cx);
    show(&overlay, cx);
    let accessible = overlay.read_with(cx, |overlay, _| overlay.accessible());
    assert_eq!(
        accessible,
        Accessible::labelled(Role::Status, "Snappy waves.")
    );
}

#[test]
fn the_backdrop_is_opaque_so_the_search_row_never_shows_through() {
    for colors in [Colors::light(), Colors::dark()] {
        assert_eq!(
            backdrop(colors.surface).a,
            1.0,
            "the search field's placeholder and caret must not read through the overlay"
        );
    }
}

#[test]
fn the_text_has_the_full_text_colour_in_both_themes() {
    for colors in [Colors::light(), Colors::dark()] {
        assert_eq!(text_colour(&colors), colors.text);
    }
}
