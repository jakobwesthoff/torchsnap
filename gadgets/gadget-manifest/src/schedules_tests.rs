// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn schedules(entries: &[(&str, &str)]) -> BTreeMap<String, ScheduleDef> {
    entries
        .iter()
        .map(|(id, cron)| {
            (
                (*id).to_owned(),
                ScheduleDef {
                    cron: (*cron).to_owned(),
                },
            )
        })
        .collect()
}

fn refusal(entries: &[(&str, &str)]) -> String {
    let error = validate_schedules(&schedules(entries)).unwrap_err();
    crate::chain::Chain(&error).to_string()
}

#[test]
fn no_schedules_is_ok() {
    validate_schedules(&BTreeMap::new()).unwrap();
}

#[test]
fn valid_5_field_cron_accepted() {
    validate_schedules(&schedules(&[("cleanup", "*/30 * * * *")])).unwrap();
    validate_schedules(&schedules(&[("daily", "0 4 * * *")])).unwrap();
}

#[test]
fn six_field_cron_rejected() {
    // Quartz-style 6-field input is out of scope so gadgets cannot
    // schedule at second resolution.
    assert!(refusal(&[("bad", "0 */30 * * * *")]).contains("schedule"));
}

#[test]
fn malformed_cron_rejected() {
    assert!(refusal(&[("bad", "not a cron")]).contains("schedule"));
}

#[test]
fn empty_schedule_rejected() {
    assert!(refusal(&[("bad", "")]).contains("5-field"));
}

#[test]
fn four_field_schedule_rejected() {
    assert!(refusal(&[("bad", "* * * *")]).contains("5-field"));
}

#[test]
fn seven_field_schedule_rejected() {
    assert!(refusal(&[("bad", "0 */30 * * * * *")]).contains("5-field"));
}

#[test]
fn all_wildcards_5_field_accepted() {
    validate_schedules(&schedules(&[("ok", "* * * * *")])).unwrap();
}

#[test]
fn quartz_macro_at_daily_rejected() {
    // `@daily` is a single-token macro; the field count catches it
    // before the `cron` crate sees it.
    assert!(refusal(&[("bad", "@daily")]).contains("5-field"));
}

#[test]
fn a_schedule_id_outside_the_charset_is_rejected() {
    assert!(refusal(&[("Bad_Id", "* * * * *")]).contains("schedule id"));
}
