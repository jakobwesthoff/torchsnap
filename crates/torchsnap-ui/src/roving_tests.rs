// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn go(key: &str, current: usize, len: usize) -> Option<usize> {
    target(key, &Modifiers::default(), current, len, Arrows::Any)
}

#[test]
fn arrows_step_and_wrap() {
    assert_eq!(go("right", 0, 3), Some(1));
    assert_eq!(go("right", 2, 3), Some(0));
    assert_eq!(go("left", 0, 3), Some(2));
    assert_eq!(go("down", 1, 3), Some(2));
    assert_eq!(go("up", 0, 3), Some(2));
}

#[test]
fn home_and_end_jump_to_the_ends() {
    assert_eq!(go("home", 2, 4), Some(0));
    assert_eq!(go("end", 0, 4), Some(3));
}

#[test]
fn a_vertical_list_ignores_left_and_right() {
    let target = |key| target(key, &Modifiers::default(), 1, 3, Arrows::Vertical);
    assert_eq!(target("left"), None);
    assert_eq!(target("right"), None);
    assert_eq!(target("down"), Some(2));
    assert_eq!(target("up"), Some(0));
}

#[test]
fn other_keys_modifiers_and_empty_groups_give_nothing() {
    assert_eq!(go("a", 0, 3), None);
    assert_eq!(go("tab", 0, 3), None);
    assert_eq!(go("right", 0, 0), None);
    let command = Modifiers::command();
    assert_eq!(target("right", &command, 0, 3, Arrows::Any), None);
    let shift = Modifiers::shift();
    assert_eq!(target("home", &shift, 1, 3, Arrows::Any), None);
}

#[test]
fn a_single_member_stays_put() {
    assert_eq!(go("right", 0, 1), Some(0));
    assert_eq!(go("up", 0, 1), Some(0));
}
