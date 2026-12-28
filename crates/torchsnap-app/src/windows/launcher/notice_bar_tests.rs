// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn problem(name: &str, crashed: bool) -> GadgetProblem {
    GadgetProblem {
        key: name.to_owned(),
        name: name.to_owned(),
        line: format!("{name} has a problem"),
        crashed,
    }
}

fn crash(name: &str) -> Notice {
    Notice::Gadget(problem(name, true))
}

fn trouble(name: &str) -> Notice {
    Notice::Gadget(problem(name, false))
}

fn damaged() -> Notice {
    Notice::Recovery(PathBuf::from("/data/settings.json.broken"))
}

fn not_saved() -> Notice {
    Notice::SaveFailure(SaveState {
        retrying: true,
        ..SaveState::default()
    })
}

#[test]
fn without_anything_to_tell_there_is_no_notice_and_no_row() {
    assert!(notices(None, None, Vec::new(), &[]).is_empty());
    assert!(notice_rows(&[]).is_empty());
}

#[test]
fn crashes_come_first_then_the_settings_then_the_other_gadgets() {
    let Notice::Recovery(moved_to) = damaged() else {
        unreachable!("the helper makes a recovery notice")
    };
    let Notice::SaveFailure(save) = not_saved() else {
        unreachable!("the helper makes a save notice")
    };

    let ordered = notices(
        Some(moved_to),
        Some(save),
        vec![
            problem("Clipboard", false),
            problem("Weather", true),
            problem("Notes", false),
            problem("Calculator", true),
        ],
        &[],
    );

    assert_eq!(
        ordered,
        [
            crash("Weather"),
            crash("Calculator"),
            damaged(),
            not_saved(),
            trouble("Clipboard"),
            trouble("Notes"),
        ]
    );
}

#[test]
fn a_dismissed_problem_has_no_notice_and_the_others_keep_theirs() {
    let left = notices(
        None,
        None,
        vec![problem("Clipboard", false), problem("Weather", true)],
        &["Weather".to_owned()],
    );

    assert_eq!(left, [trouble("Clipboard")]);
}

#[test]
fn up_to_three_notices_have_a_row_each() {
    let all = [crash("Weather"), damaged(), trouble("Notes")];
    for count in 1..=3 {
        let rows: Vec<_> = all[..count].iter().map(NoticeRow::One).collect();
        assert_eq!(notice_rows(&all[..count]), rows, "{count} notices");
    }
}

#[test]
fn from_four_notices_on_the_third_row_counts_the_rest() {
    let all: Vec<_> = ["a", "b", "c", "d", "e", "f", "g"]
        .into_iter()
        .map(trouble)
        .collect();
    for count in [4, 7] {
        assert_eq!(
            notice_rows(&all[..count]),
            [
                NoticeRow::One(&all[0]),
                NoticeRow::One(&all[1]),
                NoticeRow::More(count - 2),
            ],
            "{count} notices"
        );
    }
    assert_eq!(more_text(5), "and 5 more");
}
