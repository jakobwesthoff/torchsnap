// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The search row at the top of the card: the ui search row with the Escape
//! hint on its right, and the placement the sidekick mascot needs on it.

use gpui::{Div, IntoElement, Stateful, div, prelude::*};

use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::ShortcutKeys;
use torchsnap_ui::keys::Combo;
use torchsnap_ui::layout::SearchRow;

/// Half the Escape hint's width (about 15.2) plus the row's right padding.
const HINT_CENTER_FROM_RIGHT: f32 = 15.2 + SearchRow::PADDING_RIGHT;

/// The slot of the Escape hint. The caps are drawn text no reader sees, so
/// the group says what the key does, `does`, as the footer's hints do.
fn escape_hint(does: &str) -> Stateful<Div> {
    Accessible::labelled(Role::Group, format!("Escape, {does}"))
        .apply(div().id("search-row-escape"))
}

/// How far the Escape hint moves left so that its centre sits under a
/// point `anchor` from the row's right edge, as far as the padding
/// allows. The sidekick mascot stands on the hint this way.
fn hint_margin(anchor_from_right: Option<f32>) -> f32 {
    anchor_from_right.map_or(0.0, |anchor| (anchor - HINT_CENTER_FROM_RIGHT).max(0.0))
}

/// The launcher's search row around `input`, with what Escape `does` now.
pub fn search_row(
    input: impl IntoElement,
    anchor_from_right: Option<f32>,
    does: &str,
) -> SearchRow {
    SearchRow::new(input)
        .trailing(escape_hint(does).child(ShortcutKeys::new(Combo::key("Escape").caps())))
        .trailing_margin_right(hint_margin(anchor_from_right))
}

#[cfg(test)]
mod tests {
    use gpui::{Element, accesskit::Node};

    use super::*;

    #[test]
    fn the_escape_hint_is_a_group_that_says_what_the_key_does() {
        let hint = escape_hint("Close");
        assert_eq!(Element::a11y_role(&hint), Some(Role::Group));
        let mut node = Node::new(Role::Group);
        Element::write_a11y_info(&hint, &mut node);
        assert_eq!(node.label(), Some("Escape, Close"));
    }

    #[test]
    fn the_escape_hint_says_what_escape_does_now() {
        let hint = escape_hint("Back to search");
        let mut node = Node::new(Role::Group);
        Element::write_a11y_info(&hint, &mut node);
        assert_eq!(node.label(), Some("Escape, Back to search"));
    }

    #[test]
    fn the_hint_margin_keeps_the_value_the_mascot_anchors_were_tuned_with() {
        assert_eq!(HINT_CENTER_FROM_RIGHT, 35.2);
        assert_eq!(hint_margin(None), 0.0);
        assert_eq!(hint_margin(Some(48.0)), 48.0 - 35.2);
        // An anchor inside the padding does not push the hint right.
        assert_eq!(hint_margin(Some(10.0)), 0.0);
    }
}
