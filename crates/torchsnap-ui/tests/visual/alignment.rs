// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A parent that centres its text must not move the text of the list
//! parts. Each part is rendered under a centring parent and under a
//! left-aligning one, and the two pictures must be equal. The pictures
//! are compared with each other, so no reference file is involved.

use gpui::{AnyElement, App, Window, div, prelude::*};
use torchsnap_ui::controls::ShortcutKeys;
use torchsnap_ui::icon::Icon;
use torchsnap_ui::layout::SearchRow;
use torchsnap_ui::list::ListRow;

use crate::harness::{APPEARANCES, render_story};
use crate::stories::Story;

fn row() -> ListRow {
    ListRow::new("alignment-row", "Safari")
        .title_matches(vec![0, 1])
        .subtitle("/Applications/Safari.app")
        .icon(Icon::hero_path("heroicons/globe-alt.svg").list_box())
}

fn search_row() -> SearchRow {
    SearchRow::new(div().child("Safari")).trailing(ShortcutKeys::new(["Esc"]))
}

fn row_under_centring_parent(_: &mut Window, _: &mut App) -> AnyElement {
    div().w_full().text_center().child(row()).into_any_element()
}

fn row_under_left_parent(_: &mut Window, _: &mut App) -> AnyElement {
    div().w_full().text_left().child(row()).into_any_element()
}

fn search_row_under_centring_parent(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w_full()
        .text_center()
        .child(search_row())
        .into_any_element()
}

fn search_row_under_left_parent(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w_full()
        .text_left()
        .child(search_row())
        .into_any_element()
}

fn assert_parent_alignment_is_ignored(
    centred: fn(&mut Window, &mut App) -> AnyElement,
    left: fn(&mut Window, &mut App) -> AnyElement,
    (width, height): (f32, f32),
) {
    for (suffix, appearance) in APPEARANCES {
        let under_centred = render_story(
            Story::new("Alignment", "centred", centred).sized(width, height),
            appearance,
        );
        let under_left = render_story(
            Story::new("Alignment", "left", left).sized(width, height),
            appearance,
        );
        assert!(
            under_centred == under_left,
            "the {suffix} rendering changes under a parent that centres its text"
        );
    }
}

#[test]
fn a_list_row_keeps_its_text_left_under_a_centring_parent() {
    assert_parent_alignment_is_ignored(
        row_under_centring_parent,
        row_under_left_parent,
        (420.0, 80.0),
    );
}

#[test]
fn the_search_row_keeps_its_text_left_under_a_centring_parent() {
    assert_parent_alignment_is_ignored(
        search_row_under_centring_parent,
        search_row_under_left_parent,
        (480.0, 80.0),
    );
}
