// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::laid_out_width;
use crate::test_support::laid_out_height;

#[gpui::test]
fn the_row_is_as_high_as_its_caps(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || ShortcutKeys::new(["⌘", "⇧", "R"]).into_any_element());
    assert_eq!(height, ShortcutKeys::HEIGHT);
}

#[gpui::test]
fn each_cap_adds_its_width_and_a_two_point_gap(cx: &mut TestAppContext) {
    let one = laid_out_width(cx, || ShortcutKeys::new(["⌘"]));
    let three = laid_out_width(cx, || ShortcutKeys::new(["⌘", "⇧", "R"]));
    assert_eq!(one, KeyCap::MIN_WIDTH);
    assert_eq!(three, 3.0 * KeyCap::MIN_WIDTH + 2.0 * 2.0);
}

#[test]
fn a_spoken_row_is_a_group_named_by_the_words_it_is_given() {
    let keys = ShortcutKeys::new(["⌘", "⇧", "R"]).spoken("keys", "Command Shift R");
    assert_eq!(
        keys.accessible(),
        Some(Accessible::labelled(Role::Group, "Command Shift R"))
    );
    assert_eq!(ShortcutKeys::new(["⌘"]).accessible(), None);
}

#[test]
fn the_caps_keep_their_order() {
    let keys = ShortcutKeys::new(["⌘", "K"]);
    assert_eq!(keys.caps(), ["⌘", "K"]);
}
