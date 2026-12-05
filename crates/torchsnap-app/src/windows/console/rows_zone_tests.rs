// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn utc() -> FixedOffset {
    FixedOffset::east_opt(0).expect("zero is an offset")
}

fn at_millis(millis: u64) -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_millis(millis)
}

const DAY: u64 = 24 * 3600 * 1000;

#[test]
fn the_day_follows_the_zone() {
    let last_of_the_first_day = at_millis(DAY - 1);
    let first_of_the_second_day = at_millis(DAY);
    assert_eq!(
        ClockZone::Fixed(utc()).day(last_of_the_first_day),
        "1970-01-01"
    );
    assert_eq!(
        ClockZone::Fixed(utc()).day(first_of_the_second_day),
        "1970-01-02"
    );
    let five_hours_east = FixedOffset::east_opt(5 * 3600).expect("five hours is an offset");
    assert_eq!(
        ClockZone::Fixed(five_hours_east).day(last_of_the_first_day),
        "1970-01-02",
        "23:59 UTC is already the next day five hours east"
    );
}

#[test]
fn the_divider_says_that_the_date_changed() {
    assert_eq!(day_label("1970-01-02"), "Date changed: 1970-01-02");
}

#[test]
fn the_divider_is_a_group_named_by_its_text() {
    assert_eq!(
        day_accessible("1970-01-02"),
        Accessible::labelled(Role::Group, "Date changed: 1970-01-02")
    );
}

#[test]
fn the_clock_shows_the_time_in_the_zone_it_is_given() {
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(24 * 3600 * 1000 - 1);
    let utc = FixedOffset::east_opt(0).expect("zero is an offset");
    let five_hours_east = FixedOffset::east_opt(5 * 3600).expect("five hours is an offset");
    assert_eq!(ClockZone::Fixed(utc).format(time), "23:59:59.999");
    assert_eq!(
        ClockZone::Fixed(five_hours_east).format(time),
        "04:59:59.999"
    );
}
