// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};

fn listed(id: &str, title: &str) -> CatalogEntry {
    CatalogEntry {
        id: ItemId::new(id),
        title: title.to_owned(),
        subtitle: Some("from the list".to_owned()),
        icon: Some(EntryIcon::Hero("star".into())),
        keywords: vec!["hidden".to_owned()],
        actions: Actions::new().primary("Open", id.to_owned()),
    }
}

/// Two lists, ranked with the second list's entry first.
fn matched(query: &str) -> Hits {
    let lists = vec![
        (gid("first"), Arc::from([listed("a", "Alpha")])),
        (
            gid("second"),
            Arc::from([listed("b", "Beta"), listed("g", "Gamma\n\u{202e}ray")]),
        ),
    ];
    let hit = |list, entry, score| CatalogHit { list, entry, score };
    Hits::matched(
        Matcher::new(query),
        lists,
        vec![hit(1, 1, 30), hit(0, 0, 20)],
    )
}

#[test]
fn a_matched_row_reads_the_entry_its_hit_points_at() {
    let hits = matched("a");

    assert_eq!(hits.len(), 2);
    assert!(!hits.is_empty());
    assert_eq!(hits.rank(1), (20, &gid("first")));
    let row = hits.row(1);
    assert_eq!(row.source, &gid("first"));
    assert_eq!(row.id, "a");
    assert_eq!(row.title, "Alpha");
    assert_eq!(row.subtitle, Some("from the list"));
    assert_eq!(row.icon, Some(&EntryIcon::Hero("star".into())));
    assert_eq!(row.score, 20);
    assert!(
        matches!(row.title, Cow::Borrowed(_)),
        "a plain title is lent"
    );
}

#[test]
fn a_matched_title_that_is_not_a_clean_line_is_cleaned_and_marked_as_drawn() {
    let hits = matched("ray");

    let title = hits.row(0).title;
    assert_eq!(
        title,
        torchsnap_ui_kit::text::clean_line("Gamma\n\u{202e}ray")
    );
    assert_eq!(
        hits.title_marks(0).as_ref(),
        Matcher::new("ray").highlights(&title)
    );
    assert!(!hits.title_marks(0).is_empty());
    assert!(hits.subtitle_marks(0).is_empty());
}

#[test]
fn an_answered_row_keeps_the_marks_of_the_gadget() {
    let row = ScoredEntry {
        id: ItemId::new("x"),
        title: "Xylophone".to_owned(),
        subtitle: Some("instrument".to_owned()),
        icon: None,
        score: 7,
        title_positions: Utf16Positions(vec![0, 1]),
        subtitle_positions: Utf16Positions(vec![2]),
        actions: Actions::new(),
    };
    let hits = Hits::answered(vec![SourcedEntry::new(gid("music"), row)]);

    assert_eq!(hits.title_marks(0).as_ref(), [0, 1]);
    assert_eq!(hits.subtitle_marks(0), [2]);
    assert_eq!(hits.rank(0), (7, &gid("music")));
    assert_eq!(hits.row(0).subtitle, Some("instrument"));
    assert_eq!(hits.find(&address("music", "x")), Some(0));
}

#[test]
fn a_row_is_found_by_its_gadget_and_id() {
    let hits = matched("a");

    assert_eq!(hits.find(&address("second", "g")), Some(0));
    assert_eq!(hits.find(&address("first", "a")), Some(1));
    assert_eq!(
        hits.find(&address("second", "a")),
        None,
        "another gadget's id"
    );
    assert_eq!(hits.find(&address("second", "b")), None, "not a hit");
}

#[test]
fn an_answer_without_rows_is_empty() {
    let hits = Hits::answered(Vec::new());

    assert!(hits.is_empty());
    assert_eq!(hits.find(&address("music", "x")), None);
}
