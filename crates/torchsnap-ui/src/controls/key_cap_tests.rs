// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::laid_out_width;
use crate::test_support::laid_out_height;

#[test]
fn a_spoken_cap_is_a_label_named_by_its_key_and_a_plain_cap_is_silent() {
    let cap = KeyCap::new("⌘").spoken("cap");
    assert_eq!(
        cap.accessible(),
        Some(Accessible::labelled(Role::Label, "Command"))
    );
    assert_eq!(KeyCap::new("⌘").accessible(), None);
}

#[gpui::test]
fn a_cap_takes_its_fixed_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || KeyCap::new("Esc").into_any_element());
    assert_eq!(height, KeyCap::HEIGHT);
}

#[gpui::test]
fn a_single_glyph_cap_is_square(cx: &mut TestAppContext) {
    let width = laid_out_width(cx, || KeyCap::new("K"));
    assert_eq!(width, KeyCap::MIN_WIDTH);
}

#[gpui::test]
fn a_name_makes_the_cap_wider(cx: &mut TestAppContext) {
    let glyph = laid_out_width(cx, || KeyCap::new("K"));
    let name = laid_out_width(cx, || KeyCap::new("Escape"));
    assert!(name > glyph, "{name} is not wider than {glyph}");
}
