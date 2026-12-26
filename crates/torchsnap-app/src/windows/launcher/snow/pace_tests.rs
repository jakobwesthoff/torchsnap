// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, Render, TestAppContext, div};

use super::*;

struct Counted {
    drawn: usize,
}

impl Render for Counted {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        self.drawn += 1;
        div()
    }
}

/// How often a window is drawn in one second on a display of `rate` frames
/// a second.
fn drawn_in_a_second(rate: u64, cx: &mut TestAppContext) -> usize {
    let window = cx.add_window(|window, cx| {
        keep_drawing(window, cx);
        Counted { drawn: 0 }
    });
    cx.run_until_parked();
    let before = window.read_with(cx, |view, _| view.drawn).expect("open");
    for _ in 0..rate {
        cx.executor()
            .advance_clock(Duration::from_nanos(1_000_000_000 / rate));
        window
            .update(cx, |_, window, cx| window.simulate_next_frame(cx))
            .expect("open");
        cx.run_until_parked();
    }
    window.read_with(cx, |view, _| view.drawn).expect("open") - before
}

#[gpui::test]
fn every_display_draws_about_thirty_times_a_second(cx: &mut TestAppContext) {
    for rate in [30, 60, 120, 144] {
        let drawn = drawn_in_a_second(rate, cx);
        assert!((28..=32).contains(&drawn), "{drawn} at {rate} Hz");
    }
}

#[gpui::test]
fn after_a_pause_it_catches_up_nothing(cx: &mut TestAppContext) {
    let window = cx.add_window(|window, cx| {
        keep_drawing(window, cx);
        Counted { drawn: 0 }
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(10));
    let before = window.read_with(cx, |view, _| view.drawn).expect("open");
    // Three frames of a 120 Hz display right after the pause.
    for _ in 0..3 {
        window
            .update(cx, |_, window, cx| window.simulate_next_frame(cx))
            .expect("open");
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(8));
    }
    let drawn = window.read_with(cx, |view, _| view.drawn).expect("open") - before;
    assert!(drawn <= 2, "{drawn}");
}
