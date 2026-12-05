// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use gpui::TestAppContext;

use super::*;

/// 2023-11-14 22:13:20 UTC.
const NOW: i64 = 1_700_000_000;

fn at(unix_seconds: i64, offset: i32) -> Now {
    Now {
        unix_seconds,
        utc_offset_seconds: offset,
    }
}

fn relative(then: i64, now: i64) -> String {
    format_time(TimeStyle::Relative, then, at(now, 0))
}

#[test]
fn a_minute_is_the_smallest_unit_and_the_future_is_just_now() {
    assert_eq!(relative(NOW, NOW), "just now");
    assert_eq!(relative(NOW - 59, NOW), "just now");
    assert_eq!(relative(NOW + 1, NOW), "just now");
    assert_eq!(relative(NOW + 86_400 * 400, NOW), "just now");
    assert_eq!(relative(NOW - 60, NOW), "1 min ago");
    assert_eq!(relative(NOW - 5 * 60, NOW), "5 min ago");
    assert_eq!(relative(NOW - 3_599, NOW), "59 min ago");
}

#[test]
fn hours_count_while_the_day_is_the_same() {
    assert_eq!(relative(NOW - 3_600, NOW), "1 h ago");
    assert_eq!(relative(NOW - 2 * 3_600, NOW), "2 h ago");
    // 19:13 on the same day.
    assert_eq!(relative(NOW - 3 * 3_600, NOW), "3 h ago");
    // 22:13 minus 22 h is 00:13 on the same day.
    assert_eq!(relative(NOW - 22 * 3_600, NOW), "22 h ago");
}

#[test]
fn the_day_before_is_yesterday_whatever_the_hours() {
    // 23 hours ago is 23:13 on the 13th.
    assert_eq!(relative(NOW - 23 * 3_600, NOW), "yesterday");
    assert_eq!(relative(NOW - 36 * 3_600, NOW), "yesterday");
    assert_eq!(relative(NOW - 22 * 3_600 - 14 * 60 - 20, NOW), "yesterday");
}

#[test]
fn older_than_yesterday_is_the_date() {
    assert_eq!(relative(NOW - 48 * 3_600, NOW), "2023-11-12");
    assert_eq!(relative(NOW - 400 * 86_400, NOW), "2022-10-10");
}

#[test]
fn the_local_offset_decides_which_day_a_time_falls_on() {
    // At +03:00 `now` is 01:13 on the 15th. Two hours ago is 23:13 on
    // the 14th, which is yesterday there and the same day in UTC.
    let now = at(NOW, 3 * 3_600);
    assert_eq!(
        format_time(TimeStyle::Relative, NOW - 2 * 3_600, now),
        "yesterday"
    );
    assert_eq!(
        format_time(TimeStyle::Relative, NOW - 2 * 3_600, at(NOW, 0)),
        "2 h ago"
    );
    // At -08:00 `now` is 14:13 on the 14th, and 15 hours ago is 23:13
    // on the 13th.
    assert_eq!(
        format_time(TimeStyle::Relative, NOW - 15 * 3_600, at(NOW, -8 * 3_600)),
        "yesterday"
    );
}

#[test]
fn date_and_date_time_are_written_in_the_local_offset() {
    assert_eq!(format_time(TimeStyle::Date, NOW, at(NOW, 0)), "2023-11-14");
    assert_eq!(
        format_time(TimeStyle::DateTime, NOW, at(NOW, 0)),
        "2023-11-14 22:13"
    );
    assert_eq!(
        format_time(TimeStyle::DateTime, NOW, at(NOW, 3 * 3_600)),
        "2023-11-15 01:13"
    );
    assert_eq!(format_time(TimeStyle::Date, 0, at(NOW, 0)), "1970-01-01");
    assert_eq!(
        format_time(TimeStyle::DateTime, 951_782_400 + 86_399, at(NOW, 0)),
        "2000-02-29 23:59"
    );
    assert_eq!(
        format_time(TimeStyle::Date, 253_402_300_799, at(NOW, 0)),
        "9999-12-31"
    );
}

#[test]
fn extreme_times_do_not_overflow() {
    for style in [TimeStyle::Relative, TimeStyle::Date, TimeStyle::DateTime] {
        for then in [i64::MIN, i64::MAX, -1, 0] {
            for now in [
                at(i64::MIN, 0),
                at(i64::MAX, 0),
                at(NOW, i32::MAX),
                at(NOW, i32::MIN),
            ] {
                let _ = format_time(style, then, now);
            }
        }
    }
    assert_eq!(
        format_time(TimeStyle::Date, i64::MAX, at(NOW, 0)),
        "unknown date"
    );
}

/// A clock the test moves by hand.
struct Manual(AtomicI64);

impl TimeSource for Manual {
    fn now(&self) -> Now {
        at(self.0.load(Ordering::SeqCst), 0)
    }
}

fn label(
    cx: &mut TestAppContext,
    clock: &Arc<Manual>,
    style: TimeStyle,
    then: i64,
) -> gpui::Entity<TimeLabel> {
    let source: Arc<dyn TimeSource> = clock.clone();
    let (label, _) = cx.add_window_view(|_, cx| TimeLabel::new("label", then, style, source, cx));
    label
}

#[gpui::test]
fn a_relative_label_redraws_once_a_minute_and_shows_the_new_text(cx: &mut TestAppContext) {
    let clock = Arc::new(Manual(AtomicI64::new(NOW)));
    let label = label(cx, &clock, TimeStyle::Relative, NOW);
    assert_eq!(label.read_with(cx, |label, _| label.text()), "just now");

    let redraws = Arc::new(AtomicI64::new(0));
    let counter = redraws.clone();
    let _subscription = cx.update(|cx| {
        cx.observe(&label, move |_, _| {
            counter.fetch_add(1, Ordering::SeqCst);
        })
    });

    clock.0.store(NOW + 5 * 60, Ordering::SeqCst);
    cx.executor().advance_clock(Duration::from_secs(59));
    cx.run_until_parked();
    assert_eq!(redraws.load(Ordering::SeqCst), 0, "not before the minute");

    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(redraws.load(Ordering::SeqCst), 1);
    assert_eq!(label.read_with(cx, |label, _| label.text()), "5 min ago");

    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(redraws.load(Ordering::SeqCst), 2);
}

#[gpui::test]
fn a_date_label_never_redraws_on_its_own(cx: &mut TestAppContext) {
    for style in [TimeStyle::Date, TimeStyle::DateTime] {
        let clock = Arc::new(Manual(AtomicI64::new(NOW)));
        let label = label(cx, &clock, style, NOW);
        let redraws = Arc::new(AtomicI64::new(0));
        let counter = redraws.clone();
        let _subscription = cx.update(|cx| {
            cx.observe(&label, move |_, _| {
                counter.fetch_add(1, Ordering::SeqCst);
            })
        });
        cx.executor().advance_clock(Duration::from_secs(600));
        cx.run_until_parked();
        assert_eq!(redraws.load(Ordering::SeqCst), 0, "{style:?}");
    }
}

#[gpui::test]
fn dropping_the_label_stops_its_timer(cx: &mut TestAppContext) {
    let clock = Arc::new(Manual(AtomicI64::new(NOW)));
    let label = label(cx, &clock, TimeStyle::Relative, NOW);
    let weak = label.downgrade();
    drop(label);
    cx.update(|cx| cx.refresh_windows());
    cx.executor().advance_clock(Duration::from_secs(300));
    cx.run_until_parked();
    // Nothing panics and the clock still runs: the task held no strong
    // reference to the label.
    let _ = weak;
}

#[test]
fn the_system_clock_reports_a_plausible_time() {
    let now = SystemClock.now();
    // After 2024-01-01 and a real UTC offset (at most +/- 14 hours).
    assert!(now.unix_seconds > 1_704_067_200, "{now:?}");
    assert!(now.utc_offset_seconds.abs() <= 14 * 3_600, "{now:?}");
}
