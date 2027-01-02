// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use jiff::tz::offset;

use super::*;

const DAY: u64 = 24 * 3600 * 1000;

fn record_at_millis(millis: u64) -> Record {
    let mut record = Record::new(Level::Info, Origin::Host, "test", "message");
    record.time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(millis);
    record
}

#[test]
fn the_day_follows_the_zone() {
    let last_of_the_first_day = record_at_millis(DAY - 1);
    let first_of_the_second_day = record_at_millis(DAY);
    assert_eq!(day(&last_of_the_first_day, &TimeZone::UTC), "1970-01-01");
    assert_eq!(day(&first_of_the_second_day, &TimeZone::UTC), "1970-01-02");
    assert_eq!(
        day(&last_of_the_first_day, &offset(5).to_time_zone()),
        "1970-01-02",
        "23:59 UTC is already the next day five hours east"
    );
}

#[test]
fn a_fixed_clock_zone_is_its_offset() {
    let five_hours_east = ClockZone::Fixed(offset(5)).time_zone();
    assert_eq!(five_hours_east, offset(5).to_time_zone());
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
    let record = record_at_millis(DAY - 1);
    assert_eq!(clock(&record, &TimeZone::UTC), "23:59:59.999");
    assert_eq!(clock(&record, &offset(5).to_time_zone()), "04:59:59.999");
}
