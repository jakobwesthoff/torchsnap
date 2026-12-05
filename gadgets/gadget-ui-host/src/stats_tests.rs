// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tree a settings page `stats` item is answered with: one `ts.facts`
//! node at the root and nothing else.

use crate::model::{Caps, DiagnosticKind, RefusalKind};
use crate::test_support::{content_json, refusal_of_stats, valid_stats};
use torchsnap_gadget_ui::Never;
use torchsnap_gadget_ui::ui::{self, FactValue};

/// A facts node of `count` text facts, as the host receives it.
fn facts(count: usize) -> torchsnap_gadget_ui::wire::TreeJson {
    content_json(ui::facts((0..count).map(|n| {
        (format!("label {n}"), FactValue::from(format!("value {n}")))
    })))
}

#[test]
fn a_facts_root_gives_its_rows_in_order() {
    let checked = valid_stats(&facts(2));
    assert_eq!(
        checked.value,
        [
            ("label 0".to_owned(), FactValue::Text("value 0".into())),
            ("label 1".to_owned(), FactValue::Text("value 1".into())),
        ]
    );
    assert!(checked.diagnostics.is_empty());
}

#[test]
fn a_stats_tree_with_another_root_is_refused() {
    for root in [ui::Node::<Never>::from(ui::text("x")), ui::vstack().into()] {
        let refusal = refusal_of_stats(&content_json(root));
        assert_eq!(refusal.kind, RefusalKind::WrongRoot);
    }
}

#[test]
fn facts_over_the_cap_are_cut_and_reported() {
    let over = Caps::HOST.facts + 1;
    let checked = valid_stats(&facts(over));
    assert_eq!(checked.value.len(), Caps::HOST.facts);
    let kinds: Vec<_> = checked.diagnostics.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::FactsCut]);
}
