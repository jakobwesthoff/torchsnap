// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of where each cap of [`Caps`] draws its line for the rows of a
//! search response: the bytes of text they count, the node limit and the
//! rows a cap cuts. Each case takes the cap down to the tree's own size, so
//! a count that is off by one shows. The caps of trees of primitives are
//! tested with `FromWire` (`primitive_check_tests`).

use crate::model::{Caps, Refusal, RefusalKind, validate_results};
use crate::test_support::results_json;
use torchsnap_gadget_ui::ui::{self};
use torchsnap_gadget_ui::wire::TreeJson;

type Msg = &'static str;

fn is_text_cap(result: Result<impl Sized, Refusal>) -> bool {
    matches!(result, Err(refusal) if refusal.kind == RefusalKind::TooMuchText)
}

/// How many bytes of text the tree's cap counts: the least cap that does
/// not refuse it for its text.
fn counted_bytes(refuses: impl Fn(&Caps) -> bool) -> usize {
    (0..64)
        .find(|&limit| {
            !refuses(&Caps {
                tree_text_bytes: limit,
                ..Caps::HOST
            })
        })
        .expect("the trees of these cases hold under 64 bytes")
}

#[test]
fn the_rows_of_a_search_response_count_their_text() {
    let tree = results_json(&[ui::item::<Msg>("k", "t").subtitle("s").scored(1)]);
    let counted = counted_bytes(|caps| is_text_cap(validate_results(&tree, caps)));
    assert_eq!(counted, 3);
}

fn nodes_cap(nodes: usize) -> Caps {
    Caps {
        nodes,
        ..Caps::HOST
    }
}

#[test]
fn the_rows_of_a_response_hold_as_many_nodes_as_the_cap_and_no_more() {
    let rows = |count: usize| -> TreeJson {
        let rows: Vec<_> = (0..count)
            .map(|index| ui::item::<Msg>(format!("k{index}"), "t").scored(1))
            .collect();
        results_json(&rows)
    };
    // The rows and the response that holds them.
    assert!(validate_results(&rows(2), &nodes_cap(3)).is_ok());
    let refusal = validate_results(&rows(3), &nodes_cap(3)).expect_err("three rows");
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert_eq!(refusal.detail, "the tree holds 4 nodes, the limit is 3");
}

// --- what a cap cuts --------------------------------------------------------------------

#[test]
fn rows_past_the_cap_are_counted_as_cut() {
    let rows = |count: usize| -> TreeJson {
        let rows: Vec<_> = (0..count)
            .map(|index| ui::item::<Msg>(format!("k{index}"), "t").scored(1))
            .collect();
        results_json(&rows)
    };
    let caps = Caps {
        items: 2,
        ..Caps::HOST
    };
    let checked = validate_results(&rows(5), &caps).expect("valid");
    assert_eq!(checked.value.cut(), 3);
    assert_eq!(checked.value.items().len(), 2);
    let checked = validate_results(&rows(2), &caps).expect("valid");
    assert_eq!(checked.value.cut(), 0);
}
