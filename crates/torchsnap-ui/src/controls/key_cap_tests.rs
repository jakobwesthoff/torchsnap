// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::assets::{FONT_FAMILY, MONO_FONT_FAMILY};
use crate::controls::testing::laid_out_width;
use crate::test_support::laid_out_height;

#[test]
fn a_spoken_cap_is_a_label_named_by_its_words_and_a_plain_cap_is_silent() {
    let cap = KeyCap::new("⌘").spoken("cap", "Command");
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

#[test]
fn a_letter_and_a_digit_are_set_in_the_mono_font() {
    assert_eq!(cap_font("C"), MONO_FONT_FAMILY);
    assert_eq!(cap_font("7"), MONO_FONT_FAMILY);
}

#[test]
fn a_name_is_set_in_the_mono_font() {
    assert_eq!(cap_font("Esc"), MONO_FONT_FAMILY);
}

#[test]
fn an_empty_cap_is_set_in_the_mono_font() {
    assert_eq!(cap_font(""), MONO_FONT_FAMILY);
}

#[test]
fn a_modifier_symbol_is_set_in_the_ui_font() {
    for symbol in ["⌘", "⌥", "⌃", "⇧"] {
        assert_eq!(cap_font(symbol), FONT_FAMILY, "{symbol}");
    }
}

#[test]
fn an_arrow_is_set_in_the_ui_font() {
    for arrow in ["←", "→", "↑", "↓"] {
        assert_eq!(cap_font(arrow), FONT_FAMILY, "{arrow}");
    }
}

#[test]
fn the_return_delete_and_tab_symbols_are_set_in_the_ui_font() {
    for symbol in ["↵", "⌫", "⇥"] {
        assert_eq!(cap_font(symbol), FONT_FAMILY, "{symbol}");
    }
}

#[test]
fn a_cap_mixing_a_symbol_and_a_letter_is_set_in_the_ui_font() {
    assert_eq!(cap_font("⌘K"), FONT_FAMILY);
}
