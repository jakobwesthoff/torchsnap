// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use jiff::civil::DateTime;

use torchsnap_gadget_sdk::testing::{self, TestSession};

// =========================================================
// The query
// =========================================================

#[test]
fn the_query_names_a_month_of_this_year_any_year_or_from_todays() {
    let today = date(2026, 12, 9);
    for (query, month) in [
        ("", date(2026, 12, 1)),
        ("3", date(2026, 3, 1)),
        ("03", date(2026, 3, 1)),
        ("2027-02", date(2027, 2, 1)),
        ("1999-7", date(1999, 7, 1)),
        ("+1", date(2027, 1, 1)),
        ("-12", date(2025, 12, 1)),
        ("+0", date(2026, 12, 1)),
        (" +2 ", date(2027, 2, 1)),
    ] {
        assert_eq!(month_of(query, today), month, "{query:?}");
    }
}

#[test]
fn a_query_that_names_no_month_shows_todays() {
    let today = date(2026, 12, 9);
    for query in [
        "march",
        "0",
        "13",
        "2027-13",
        "2027-00",
        "2027-",
        "-",
        "+",
        "+-1",
        "1.5",
        "0-06",
        "9999-12",
        "10000-01",
        "+99999999999",
        "-24400",
    ] {
        assert_eq!(month_of(query, today), date(2026, 12, 1), "{query:?}");
    }
}

#[test]
fn january_of_the_year_one_and_november_9999_are_the_ends() {
    assert_eq!(month_of("1-01", date(2026, 12, 9)), date(1, 1, 1));
    assert_eq!(month_of("9999-11", date(2026, 12, 9)), date(9999, 11, 1));
    // 1 January of the year 1 is a Monday, and 30 November 9999 a Tuesday.
    assert_eq!(weeks_of(date(1, 1, 1))[0][0], date(1, 1, 1));
    assert_eq!(
        weeks_of(date(9999, 11, 1))
            .last()
            .expect("a month has weeks")[6],
        date(9999, 12, 5)
    );
}

// =========================================================
// The weeks of a month
// =========================================================

#[test]
fn a_month_takes_the_weeks_its_days_fall_in() {
    let weeks = |year, month| weeks_of(date(year, month, 1)).len();
    // March and November 2026 start on a Sunday, August on a Saturday.
    let six: Vec<i8> = (1..=12).filter(|&month| weeks(2026, month) == 6).collect();
    assert_eq!(six, [3, 8, 11]);
    assert_eq!(weeks(2026, 12), 5);
    // February 2027 starts on a Monday and has 28 days.
    assert_eq!(weeks(2027, 2), 4);
}

#[test]
fn the_weeks_run_from_the_monday_before_the_first_to_the_sunday_after_the_last() {
    let weeks = weeks_of(date(2026, 12, 1));
    assert_eq!(weeks[0][0], date(2026, 11, 30));
    assert_eq!(weeks[4][6], date(2027, 1, 3));
    for week in &weeks {
        assert_eq!(week[0].weekday(), Weekday::Monday);
        assert_eq!(week[6].weekday(), Weekday::Sunday);
    }
}

#[test]
fn february_has_29_days_in_a_leap_year() {
    let last_day = |year| {
        *weeks_of(date(year, 2, 1))
            .concat()
            .iter()
            .rfind(|day| day.month() == 2)
            .expect("the weeks of February hold its days")
    };
    assert_eq!(last_day(2024), date(2024, 2, 29));
    assert_eq!(last_day(2026), date(2026, 2, 28));
    assert_eq!(last_day(2000), date(2000, 2, 29));
    assert_eq!(last_day(1900), date(1900, 2, 28));
}

// =========================================================
// The view
// =========================================================

/// One hour east of UTC, as in Berlin in winter.
const BERLIN: i32 = 3600;

/// The view in `language` on the day whose local clock reads `local`,
/// with `query` typed after the prefix.
fn opened_at(local: DateTime, language: &str, query: &str) -> TestSession<MonthView> {
    let berlin = Offset::from_seconds(BERLIN).expect("an hour is an offset");
    let unix_seconds = berlin
        .to_timestamp(local)
        .expect("the tests name times of this century")
        .as_second();
    let gadget = testing::start_with::<Calendar>(|fakes| {
        fakes.set_setting("language", &format!("\"{language}\""));
        fakes.set_local_now(unix_seconds, BERLIN);
    })
    .expect("the calendar starts");
    testing::open::<MonthView>(&gadget, OpenRequest::new(query)).expect("the month view opens")
}

/// The view on `day` at noon.
fn opened_on(day: Date, language: &str, query: &str) -> TestSession<MonthView> {
    opened_at(day.at(12, 0, 0, 0), language, query)
}

fn shows(session: &TestSession<MonthView>, expected: &str) -> bool {
    session.texts().iter().any(|text| text == expected)
}

/// The texts inside each box whose own look `marks`, in tree order.
fn marked(session: &TestSession<MonthView>, marks: fn(&Style) -> bool) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    session.tree().walk(&mut |node| {
        if let ui::Primitive::Div(div) = node
            && marks(&div.look.base)
        {
            let mut texts = Vec::new();
            node.walk(&mut |inner| {
                if let ui::Primitive::Text(text) = inner {
                    texts.push(text.text.as_str().to_owned());
                }
            });
            found.push(texts);
        }
    });
    found
}

fn ringed(look: &Style) -> bool {
    look.border.is_some() && look.radius == Some(Radius::Full)
}

fn banded(look: &Style) -> bool {
    look.fill == Some(Color::Selection)
}

/// Each header label of the grid in tree order, with whether the label is
/// in the accent and whether the bar under it is filled with it. A header
/// cell is the one box that holds a text and a box beside it.
fn headers(session: &TestSession<MonthView>) -> Vec<(String, bool, bool)> {
    let accent = Color::Accent(Step::of(11));
    let mut found = Vec::new();
    session.tree().walk(&mut |node| {
        if let ui::Primitive::Div(cell) = node
            && let [ui::Primitive::Text(label), ui::Primitive::Div(bar)] = cell.children.as_slice()
        {
            found.push((
                label.text.as_str().to_owned(),
                label.color == accent,
                bar.look.base.fill == Some(accent),
            ));
        }
    });
    found
}

/// The headers with `marked` as the one in the accent and underlined.
fn headers_marking(marked: Option<&str>) -> Vec<(String, bool, bool)> {
    ["CW", "Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .into_iter()
        .map(|name| {
            let today = Some(name) == marked;
            (name.to_owned(), today, today)
        })
        .collect()
}

#[test]
fn the_banner_writes_today_out_in_english_by_default() {
    let gadget = testing::start_with::<Calendar>(|fakes| {
        fakes.set_local_now(1_796_817_600, 0);
    })
    .expect("the calendar starts");
    let session = testing::open::<MonthView>(&gadget, OpenRequest::new("")).expect("it opens");
    for expected in [
        "Wednesday, 9 December 2026",
        "CW 50",
        "Day 343",
        "December",
        "2026",
    ] {
        assert!(shows(&session, expected), "{expected}");
    }
    for weekday in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su", "CW"] {
        assert!(shows(&session, weekday), "{weekday}");
    }
}

#[test]
fn the_german_setting_writes_german_names() {
    let session = opened_on(date(2026, 12, 9), "de", "");
    for expected in [
        "Mittwoch, 9. Dezember 2026",
        "KW 50",
        "Tag 343",
        "Dezember",
        "Mo",
        "Di",
        "Mi",
        "Do",
        "Fr",
        "Sa",
        "So",
        "KW",
    ] {
        assert!(shows(&session, expected), "{expected}");
    }
}

#[test]
fn an_unknown_language_writes_english() {
    let session = opened_on(date(2026, 12, 9), "fr", "");
    assert!(shows(&session, "Wednesday, 9 December 2026"));
}

#[test]
fn today_is_the_local_date_not_the_utc_one() {
    // 00:30 in Berlin is still the 8th in UTC.
    let half_past_midnight = date(2026, 12, 9).at(0, 30, 0, 0);
    let session = opened_at(half_past_midnight, "en", "");
    assert!(shows(&session, "Wednesday, 9 December 2026"));
}

#[test]
fn today_is_ringed_and_its_week_banded() {
    let session = opened_on(date(2026, 12, 9), "en", "");
    assert_eq!(marked(&session, ringed), [vec!["9"]]);
    assert_eq!(
        marked(&session, banded),
        [vec!["50", "7", "8", "9", "10", "11", "12", "13"]]
    );
}

#[test]
fn another_month_marks_today_only_where_its_weeks_reach_it() {
    let session = opened_on(date(2026, 12, 9), "en", "+1");
    assert!(shows(&session, "January"));
    assert!(marked(&session, ringed).is_empty());
    assert!(marked(&session, banded).is_empty());

    // January 2027 starts on a Friday, so its first week holds 28 to 31
    // December.
    let session = opened_on(date(2026, 12, 30), "en", "+1");
    assert_eq!(marked(&session, ringed), [vec!["30"]]);
}

/// The colors of the texts that read `label`, in tree order.
fn colors_of(session: &TestSession<MonthView>, label: &str) -> Vec<Color> {
    let mut colors = Vec::new();
    session.tree().walk(&mut |node| {
        if let ui::Primitive::Text(text) = node
            && text.text.as_str() == label
        {
            colors.push(text.color);
        }
    });
    colors
}

#[test]
fn a_day_of_a_neighbouring_month_is_a_shade_stronger_on_the_band() {
    // December 2026 shows 30 November in a plain week and 1 to 3 January
    // in the week of the 28th.
    let plain = Color::Neutral(Step::of(6));
    let on_the_band = Color::Neutral(Step::of(8));

    let session = opened_on(date(2026, 12, 28), "en", "");
    assert_eq!(colors_of(&session, "30"), [plain, Color::Text]);
    // The first of the two is December's own day.
    assert_eq!(colors_of(&session, "1"), [Color::Text, on_the_band]);

    let session = opened_on(date(2026, 12, 9), "en", "");
    assert_eq!(colors_of(&session, "1"), [Color::Text, plain]);
}

#[test]
fn todays_weekday_is_accented_and_underlined_in_the_header() {
    // 9 December 2026 is a Wednesday.
    let session = opened_on(date(2026, 12, 9), "en", "");
    assert_eq!(headers(&session), headers_marking(Some("We")));
}

#[test]
fn the_header_marks_today_only_where_the_weeks_reach_it() {
    let session = opened_on(date(2026, 12, 9), "en", "+1");
    assert_eq!(headers(&session), headers_marking(None));
    let session = opened_on(date(2026, 12, 9), "en", "2027-03");
    assert_eq!(headers(&session), headers_marking(None));

    // As the band and the ring, the mark follows today into the first
    // week of January 2027, which holds Wednesday 30 December.
    let session = opened_on(date(2026, 12, 30), "en", "+1");
    assert_eq!(headers(&session), headers_marking(Some("We")));
}

#[test]
fn the_query_pages_while_today_stays() {
    let mut session = opened_on(date(2026, 12, 9), "en", "");
    let _ = session.query("2027-02");
    assert!(shows(&session, "February") && shows(&session, "2027"));
    assert!(shows(&session, "Wednesday, 9 December 2026"));
    let _ = session.query("nonsense");
    assert!(shows(&session, "December"));
}

#[test]
fn the_week_of_new_year_counts_into_the_year_of_its_thursday() {
    for (day, week) in [
        (date(2026, 12, 28), "CW 53"),
        (date(2027, 1, 1), "CW 53"),
        (date(2027, 1, 4), "CW 1"),
        (date(2021, 1, 3), "CW 53"),
        (date(2024, 12, 30), "CW 1"),
    ] {
        assert!(shows(&opened_on(day, "en", ""), week), "{day} {week}");
    }
    // The grid's first week of January 2021 is week 53 of 2020.
    let session = opened_on(date(2026, 12, 9), "en", "2021-01");
    assert!(shows(&session, "53"));
}

#[test]
fn the_day_of_the_year_counts_the_leap_day() {
    assert!(shows(&opened_on(date(2024, 12, 31), "en", ""), "Day 366"));
    assert!(shows(&opened_on(date(2026, 12, 31), "en", ""), "Day 365"));
}
