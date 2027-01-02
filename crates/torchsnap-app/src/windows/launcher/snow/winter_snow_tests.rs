// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use gpui::{Context, Empty, Render, TestAppContext, WindowHandle};
use serde_json::json;

use super::*;
use crate::test_support::settings::{FakeSettings, settings_model};

#[derive(Default)]
struct Blank {
    drawn: usize,
}

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn += 1;
        Empty
    }
}

fn january() -> ZonedDateTime {
    "2027-01-10T20:00:00+01:00[+01:00]"
        .parse()
        .expect("a valid time")
}

fn may() -> ZonedDateTime {
    "2027-05-10T20:00:00+02:00[+02:00]"
        .parse()
        .expect("a valid time")
}

struct Rig {
    settings: Entity<SettingsModel>,
    window: WindowHandle<Blank>,
}

/// A window beside a snowfall under `clock`, without a time zone table, so
/// the place is unknown.
fn rig(clock: fn() -> ZonedDateTime, cx: &mut TestAppContext) -> Rig {
    let settings = cx.update(|cx| {
        let settings = settings_model(FakeSettings::new([]), cx);
        init(settings.clone(), Arc::default(), clock, cx);
        settings
    });
    let window = cx.add_window(|_, _| Blank::default());
    Rig { settings, window }
}

fn figure() -> StandingFigure {
    let pixels = image::RgbaImage::from_fn(96, 96, |x, y| {
        let inside = (24..72).contains(&x) && y >= 24;
        image::Rgba([120, 80, 40, if inside { 255 } else { 0 }])
    });
    StandingFigure {
        image: Arc::new(render_image_from_rgba(pixels)),
        stand: Stand {
            left: 292.0,
            top: -86.0,
            size: 96.0,
            ground: 10.0,
        },
    }
}

impl Rig {
    fn let_full_snow_slide(&self, cx: &mut TestAppContext) {
        self.settings.update(cx, |settings, cx| {
            settings.set_raw("launcher_snow_slides", json!(true), cx);
        });
        cx.run_until_parked();
    }

    fn open_with(&self, figure: Option<StandingFigure>, cx: &mut TestAppContext) -> Option<Snow> {
        self.window
            .update(cx, |_, window, cx| begin(figure, 1.0, window, cx))
            .expect("the window is open")
    }

    fn open(&self, cx: &mut TestAppContext) -> Option<Snow> {
        self.open_with(None, cx)
    }

    fn open_times(&self, times: u32, cx: &mut TestAppContext) -> Snow {
        for _ in 1..times {
            self.open(cx).expect("it snows");
        }
        self.open(cx).expect("it snows")
    }
}

const CARD_BOTTOM: Pixels = px(260.0);
const WINDOW: Size<Pixels> = Size {
    width: px(808.0),
    height: px(796.0),
};

/// How many pictures lie on the card and on the figure `after` the opening.
fn lying(snow: &mut Snow, after: f32, cx: &mut TestAppContext) -> (usize, usize) {
    let passed = cx.update(|cx| cx.background_executor().now() - snow.opened);
    cx.executor()
        .advance_clock(Duration::from_secs_f32(after).saturating_sub(passed));
    let layers = cx.update(|cx| snow.layers(Some(CARD_BOTTOM), WINDOW, cx));
    assert!(layers.behind.is_some() && layers.in_front.is_some());
    (layers.on_card.len(), layers.on_figure.len())
}

// ---- when it snows ----

#[gpui::test]
fn without_a_start_it_never_snows(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| Blank::default());
    let snow = window
        .update(cx, |_, window, cx| begin(None, 1.0, window, cx))
        .expect("the window is open");
    assert!(snow.is_none());
}

#[gpui::test]
fn it_snows_in_winter_and_not_in_spring(cx: &mut TestAppContext) {
    assert!(rig(january, cx).open(cx).is_some());
    assert!(rig(may, cx).open(cx).is_none());
}

#[gpui::test]
fn the_setting_ends_the_snow_and_clears_the_card(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    rig.open_times(5, cx);
    let set = |on: bool, cx: &mut TestAppContext| {
        rig.settings.update(cx, |settings, cx| {
            settings.set_raw("launcher_snow", json!(on), cx);
        });
        cx.run_until_parked();
    };
    set(false, cx);
    assert!(rig.open(cx).is_none());
    set(true, cx);
    let snow = rig.open(cx).expect("it snows again");
    assert!(snow.before.is_none());
}

#[gpui::test]
fn with_reduced_motion_it_does_not_snow(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    cx.update(|cx| torchsnap_ui::theme::Theme::set_reduce_motion(true, cx));
    assert!(rig.open(cx).is_none());
}

// ---- across openings ----

#[gpui::test]
fn snow_stays_from_opening_to_opening_until_it_is_full_and_starts_anew(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    assert!(rig.open_times(1, cx).before.is_none());
    for opening in 2..=12 {
        let before = rig.open_times(1, cx).before;
        assert!(before.is_some(), "opening {opening}");
    }
    let anew = rig.open_times(1, cx);
    assert!(anew.before.is_none());
    assert_eq!(anew.cover, SnowCover::after(None));
    assert!(rig.open_times(1, cx).before.is_some());
}

#[gpui::test]
fn every_opening_has_its_own_snowfall(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    let (first, second) = (rig.open_times(1, cx), rig.open_times(1, cx));
    assert_ne!(first.flakes.random(1), second.flakes.random(1));
}

// ---- in one window ----

#[gpui::test]
fn a_window_with_snow_draws_by_itself(cx: &mut TestAppContext) {
    for (clock, moves) in [(january as fn() -> _, true), (may, false)] {
        let rig = rig(clock, cx);
        rig.open(cx);
        cx.run_until_parked();
        let drawn = |cx: &mut TestAppContext| {
            rig.window
                .read_with(cx, |view, _| view.drawn)
                .expect("the window is open")
        };
        let before = drawn(cx);
        for _ in 0..5 {
            cx.executor().advance_clock(Duration::from_millis(40));
            rig.window
                .update(cx, |_, window, cx| window.simulate_next_frame(cx))
                .expect("the window is open");
            cx.run_until_parked();
        }
        assert_eq!(drawn(cx) - before, if moves { 5 } else { 0 });
    }
}

#[gpui::test]
fn new_snow_fades_in_over_what_lay_there(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    let mut first = rig.open_times(1, cx);
    assert_eq!(lying(&mut first, 0.0, cx), (1, 0));
    assert_eq!(first.rise.at(0.0), 0.0);
    assert!(first.rise.at(1.0) > first.rise.at(0.5));
    assert_eq!(first.rise.at(GROW_AFTER + GROW_SECONDS + 0.01), 1.0);

    let mut second = rig.open_times(1, cx);
    assert_eq!(lying(&mut second, 3.0, cx), (2, 0));
}

#[gpui::test]
fn a_figure_carries_snow_of_its_own(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    let mut first = rig.open_with(Some(figure()), cx).expect("it snows");
    assert_eq!(lying(&mut first, 0.0, cx), (1, 1));
    let mut second = rig.open_with(Some(figure()), cx).expect("it snows");
    assert_eq!(lying(&mut second, 0.0, cx), (2, 2));
}

// ---- when the launcher closes ----

fn leave(snow: &mut Snow, cx: &mut TestAppContext) -> Duration {
    cx.update(|cx| snow.leave(cx))
}

#[gpui::test]
fn full_snow_slides_off_when_the_launcher_closes(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    rig.let_full_snow_slide(cx);
    rig.open_times(11, cx);
    let mut snow = rig.open_with(Some(figure()), cx).expect("it snows");
    let slide = leave(&mut snow, cx);
    assert_eq!(slide, Duration::from_secs_f32(slide::SECONDS));
    let (on_card, on_figure) = lying(&mut snow, 0.2, cx);
    assert!(on_card > 2, "the halves are cut into strips");
    assert_eq!(on_figure, 1);
    assert_eq!(lying(&mut snow, slide::SECONDS + 0.01, cx).0, 0);
}

#[gpui::test]
fn snow_that_is_not_full_stays_when_the_launcher_closes(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    rig.let_full_snow_slide(cx);
    let mut snow = rig.open_times(11, cx);
    assert_eq!(leave(&mut snow, cx), Duration::ZERO);
    assert_eq!(lying(&mut snow, 0.2, cx), (2, 0));
}

#[gpui::test]
fn by_default_full_snow_stays_and_the_next_opening_starts_anew(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    let mut snow = rig.open_times(12, cx);
    assert_eq!(leave(&mut snow, cx), Duration::ZERO);
    assert_eq!(lying(&mut snow, 0.2, cx), (2, 0));
    assert_eq!(rig.open_times(1, cx).cover, SnowCover::after(None));
}

// ---- the card's height ----

#[gpui::test]
fn no_flake_falls_behind_a_card_that_was_never_drawn(cx: &mut TestAppContext) {
    let mut snow = rig(january, cx).open_times(1, cx);
    let layers = cx.update(|cx| snow.layers(None, WINDOW, cx));
    assert!(layers.behind.is_none() && layers.in_front.is_some());
    assert!(
        cx.update(|cx| snow.layers(Some(CARD_BOTTOM), WINDOW, cx))
            .behind
            .is_some()
    );
}

// ---- while the launcher stays open ----

/// Draws once a second, as the pace would far more often.
fn stay_open(snow: &mut Snow, seconds: u32, cx: &mut TestAppContext) {
    for _ in 0..seconds {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.update(|cx| drop(snow.layers(Some(CARD_BOTTOM), WINDOW, cx)));
    }
}

#[gpui::test]
fn snow_rises_while_the_launcher_stays_open(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    let mut snow = rig.open_times(1, cx);
    let opened_with = snow.cover;
    stay_open(&mut snow, 2, cx);
    assert_eq!(snow.cover, opened_with, "the opening's piece still grows");
    stay_open(&mut snow, 1, cx);
    assert_eq!(Some(snow.cover), opened_with.with_another_piece());
    assert!(snow.before.is_some());
    // The next piece starts where the opening's ended, and rises evenly.
    let start = GROW_AFTER + GROW_SECONDS;
    assert_eq!(snow.rise.at(start), 0.0);
    assert!((snow.rise.at(start + PIECE_SECONDS / 2.0) - 0.5).abs() < 0.001);
    assert_eq!(snow.rise.at(start + PIECE_SECONDS + 0.01), 1.0);
}

#[gpui::test]
fn the_next_opening_goes_on_from_the_risen_snow(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    let mut snow = rig.open_times(1, cx);
    stay_open(&mut snow, 13, cx);
    let next = rig.open_times(1, cx);
    assert_eq!(Some(next.cover), snow.cover.with_another_piece());
}

#[gpui::test]
fn full_snow_stays_while_the_launcher_is_open(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    let mut snow = rig.open_times(1, cx);
    stay_open(&mut snow, 70, cx);
    assert!(snow.cover.is_full());
    assert_eq!(lying(&mut snow, 100.0, cx), (2, 0));
    assert!(snow.cover.is_full());
}

#[gpui::test]
fn snow_rises_on_the_figure_too(cx: &mut TestAppContext) {
    let rig = rig(january, cx);
    let mut snow = rig.open_with(Some(figure()), cx).expect("it snows");
    stay_open(&mut snow, 4, cx);
    assert_eq!(lying(&mut snow, 5.0, cx), (2, 2));
}
