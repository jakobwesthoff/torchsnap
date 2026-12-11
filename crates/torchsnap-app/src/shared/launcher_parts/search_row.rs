// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The search row at the top of the card: the ui search row with the Escape
//! hint on its right, and the placement the sidekick mascot needs on it.

use gpui::{Div, IntoElement, Stateful, div, prelude::*};

use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::ShortcutKeys;
use torchsnap_ui::keys::{Label, PhysicalKey};
use torchsnap_ui::layout::SearchRow;

/// Half the Escape hint's width (about 15.2) plus the row's right padding.
const HINT_CENTER_FROM_RIGHT: f32 = 15.2 + SearchRow::PADDING_RIGHT;

/// What Escape is called. It is called the same on every system, so the
/// row shows it without asking which system the keys are bound for.
const ESCAPE: Label = PhysicalKey::Escape.labels().mac;

/// The slot of the Escape hint. The caps are drawn text no reader sees, so
/// the group says what the key does, `does`, as the footer's hints do.
fn escape_hint(does: &str) -> Stateful<Div> {
    Accessible::labelled(Role::Group, format!("{}, {does}", ESCAPE.spoken))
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
        .trailing(escape_hint(does).child(ShortcutKeys::new([ESCAPE.cap])))
        .trailing_margin_right(hint_margin(anchor_from_right))
}

#[cfg(test)]
#[path = "search_row_tests.rs"]
mod tests;
