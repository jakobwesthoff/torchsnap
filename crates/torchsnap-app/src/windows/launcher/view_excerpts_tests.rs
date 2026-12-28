// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_ui::primitive::report::CollectionFrame;

use super::*;

/// A collection keyed `key_path` at the UI tree path `/<key_path>` of `total`
/// items, of which the tree holds `sent` from `offset` on.
fn collection(key_path: &str, total: u32, offset: u32, sent: u32) -> CollectionEntry {
    CollectionEntry {
        path: format!("/{key_path}"),
        key_path: key_path.to_owned(),
        total,
        offset,
        sent,
    }
}

/// A report in which the collection at `/<key_path>` shows `visible`.
fn showing(key_path: &str, visible: std::ops::Range<u32>) -> FrameReport {
    let report = FrameReport::default();
    report.record_collection(
        format!("view:1/{key_path}"),
        CollectionFrame {
            columns: 1,
            visible,
        },
    );
    report
}

fn asks(
    asked: &mut CollectionAsks,
    collections: &[CollectionEntry],
    report: &FrameReport,
) -> Vec<CollectionExcerpt> {
    asked.asks(collections, report, "view:1", |_| None)
}

#[test]
fn a_collection_whose_excerpt_holds_every_item_needs_no_excerpt() {
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 20, 0, 20)];
    assert_eq!(asks(&mut asked, &rows, &showing("rows", 10..18)), []);
}

#[test]
fn items_in_view_near_the_end_of_what_is_held_ask_a_page_around_them() {
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 1_000, 0, 50)];
    let excerpts = asks(&mut asked, &rows, &showing("rows", 44..52));
    assert_eq!(
        excerpts,
        [CollectionExcerpt {
            key_path: "rows".into(),
            start: 36,
            count: 24,
            selected: None,
            visible: 44..52,
        }]
    );
    // The same view while the host works on it asks nothing again.
    assert_eq!(asks(&mut asked, &rows, &showing("rows", 45..53)), []);
}

/// The first excerpt of a list of 7-node rows holds what the node budget
/// takes, with no ask from the launcher. Scrolling to its end asks the page
/// around the items in view, as for any other excerpt.
#[test]
fn a_first_excerpt_filled_by_the_node_budget_asks_a_page_around_the_items_in_view_near_its_end() {
    let first_page = torchsnap_gadget_ui::excerpt::MAX_EXCERPT_NODES / 7;
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 1_000, 0, first_page)];
    assert_eq!(asks(&mut asked, &rows, &showing("rows", 0..8)), []);
    let excerpts = asks(
        &mut asked,
        &rows,
        &showing("rows", first_page - 8..first_page),
    );
    assert_eq!(
        excerpts,
        [CollectionExcerpt {
            key_path: "rows".into(),
            start: first_page - 16,
            count: 24,
            selected: None,
            visible: first_page - 8..first_page,
        }]
    );
}

#[test]
fn items_far_from_the_held_edges_ask_nothing() {
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 1_000, 100, 50)];
    assert_eq!(asks(&mut asked, &rows, &showing("rows", 120..128)), []);
}

#[test]
fn each_collection_asks_by_its_own_key_path() {
    let mut asked = CollectionAsks::default();
    let both = [
        collection("left", 1_000, 0, 50),
        collection("right", 1_000, 0, 50),
    ];
    let report = showing("left", 46..54);
    report.record_collection(
        "view:1/right",
        CollectionFrame {
            columns: 1,
            visible: 10..18,
        },
    );
    let excerpts = asks(&mut asked, &both, &report);
    let key_paths: Vec<&str> = excerpts
        .iter()
        .map(|excerpt| excerpt.key_path.as_str())
        .collect();
    assert_eq!(key_paths, ["left"]);
}

#[test]
fn a_short_answer_makes_the_next_ask_start_at_the_items_in_view() {
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 1_000, 0, 50)];
    asks(&mut asked, &rows, &showing("rows", 44..52));
    // The gadget sent 10 of the 24 asked from 36.
    asked.answered(&[collection("rows", 1_000, 36, 10)]);
    let rows = [collection("rows", 1_000, 36, 10)];
    let excerpts = asks(&mut asked, &rows, &showing("rows", 44..52));
    assert_eq!(excerpts[0].start, 44);
}

#[test]
fn the_ask_after_a_short_answer_is_not_asked_again_while_it_waits() {
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 1_000, 0, 50)];
    asks(&mut asked, &rows, &showing("rows", 44..52));
    asked.answered(&[collection("rows", 1_000, 36, 10)]);
    let rows = [collection("rows", 1_000, 36, 10)];
    assert_eq!(asks(&mut asked, &rows, &showing("rows", 44..52)).len(), 1);
    // The next frame shows the same items while the host works on it.
    assert_eq!(asks(&mut asked, &rows, &showing("rows", 44..52)), []);
}

#[test]
fn an_excerpt_is_short_only_against_the_items_the_collection_has() {
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 1_000, 0, 50)];
    let excerpts = asks(&mut asked, &rows, &showing("rows", 990..998));
    assert_eq!((excerpts[0].start, excerpts[0].count), (982, 24));
    // The collection ends at item 999, so 18 items are all of the 24 asked.
    asked.answered(&[collection("rows", 1_000, 982, 18)]);
    let rows = [collection("rows", 1_000, 982, 18)];
    let excerpts = asks(&mut asked, &rows, &showing("rows", 980..988));
    assert_eq!(
        excerpts[0].start, 972,
        "a page above the items in view, as after a full answer"
    );
}

#[test]
fn clear_forgets_what_was_asked() {
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 1_000, 0, 50)];
    asks(&mut asked, &rows, &showing("rows", 44..52));
    asked.clear();
    assert_eq!(asks(&mut asked, &rows, &showing("rows", 44..52)).len(), 1);
}

#[test]
fn the_ask_names_the_key_selected_in_its_collection() {
    let mut asked = CollectionAsks::default();
    let rows = [collection("rows", 1_000, 0, 50)];
    let excerpts = asked.asks(&rows, &showing("rows", 44..52), "view:1", |key_path| {
        (key_path == "rows").then(|| "r45".to_owned())
    });
    assert_eq!(excerpts[0].selected.as_deref(), Some("r45"));
}
