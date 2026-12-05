// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::gid;

fn sample_scored_entry() -> ScoredEntry {
    ScoredEntry {
        id: ItemId::new("test-id"),
        title: "Test Title".to_string(),
        subtitle: Some("A subtitle".to_string()),
        icon: Some(EntryIcon::HeroIcon("star".to_string())),
        score: 42,
        title_positions: Utf16Positions(vec![0, 1, 2]),
        subtitle_positions: Utf16Positions::empty(),
        actions: EntryActions {
            copy: Some(Action::unlabeled("secret-copy".to_string())),
            ..EntryActions::new().primary("Open", "secret-open".to_string())
        },
    }
}

#[test]
fn actions_serialize_as_slot_and_label_without_commands() {
    let json = serde_json::to_value(sample_scored_entry()).expect("serialize");
    assert_eq!(
        json["actions"],
        serde_json::json!([
            { "slot": "primary", "label": "Open" },
            { "slot": "copy", "label": null },
        ])
    );
    assert!(
        !json.to_string().contains("secret"),
        "commands must never reach the launcher: {json}"
    );
}

#[test]
fn commands_do_not_leak_through_sourced_entry_flatten() {
    let sourced = SourcedEntry::new(gid("gadget"), sample_scored_entry());
    let json = serde_json::to_value(&sourced).expect("serialize");
    assert!(!json.to_string().contains("secret"), "{json}");
}

#[test]
fn the_inline_and_note_messages_never_serialize() {
    let note = SearchMessage::Note {
        gadget: gid("calculator"),
        text: "refused".to_owned(),
    };
    assert!(serde_json::to_value(&note).is_err());
    assert!(serde_json::to_value(SearchMessage::Inline(None)).is_err());
}

#[test]
fn slots_serialize_in_camel_case() {
    let json = serde_json::to_value([Slot::Primary, Slot::OpenSettings]).expect("serialize");
    assert_eq!(json, serde_json::json!(["primary", "openSettings"]));
    let slot: Slot = serde_json::from_str("\"openSettings\"").expect("deserialize");
    assert_eq!(slot, Slot::OpenSettings);
}

#[test]
fn serialization_contains_expected_fields() {
    let json = serde_json::to_value(sample_scored_entry()).expect("serialize");
    assert!(json.get("id").is_some());
    assert!(json.get("title").is_some());
    assert!(json.get("subtitle").is_some());
    assert!(json.get("icon").is_some());
    assert!(json.get("score").is_some());
    assert!(json.get("titlePositions").is_some());
    assert!(json.get("subtitlePositions").is_some());
    assert!(json.get("actions").is_some());
}

#[test]
fn serialization_field_values_match() {
    let json = serde_json::to_value(sample_scored_entry()).expect("serialize");
    assert_eq!(json["id"], "test-id");
    assert_eq!(json["title"], "Test Title");
    assert_eq!(json["subtitle"], "A subtitle");
    assert_eq!(json["score"], 42);
}

#[test]
fn sourced_entry_serializes_flat() {
    let sourced = SourcedEntry::new(gid("my-gadget"), sample_scored_entry());
    let json = serde_json::to_value(&sourced).expect("serialize");

    assert_eq!(json["source"], "my-gadget");
    assert_eq!(json["id"], "test-id");
    assert_eq!(json["title"], "Test Title");
    assert!(
        json.get("inner").is_none(),
        "flatten must not produce an 'inner' key"
    );
}

#[test]
fn cmp_sort_key_score_descending() {
    let high = SourcedEntry::new(
        gid("a"),
        ScoredEntry {
            score: 100,
            ..sample_scored_entry()
        },
    );
    let low = SourcedEntry::new(
        gid("a"),
        ScoredEntry {
            score: 50,
            ..sample_scored_entry()
        },
    );
    assert!(high.cmp_sort_key(&low).is_lt(), "higher score sorts first");
}

#[test]
fn cmp_sort_key_source_ascending_on_tie() {
    let a = SourcedEntry::new(gid("alpha"), sample_scored_entry());
    let b = SourcedEntry::new(gid("beta"), sample_scored_entry());
    assert!(
        a.cmp_sort_key(&b).is_lt(),
        "lower source sorts first on score tie"
    );
}

#[test]
fn cmp_sort_key_id_ascending_on_double_tie() {
    let mut e1 = sample_scored_entry();
    e1.id = ItemId::new("aaa");
    let mut e2 = sample_scored_entry();
    e2.id = ItemId::new("zzz");
    let a = SourcedEntry::new(gid("same"), e1);
    let b = SourcedEntry::new(gid("same"), e2);
    assert!(
        a.cmp_sort_key(&b).is_lt(),
        "lower id sorts first on source+score tie"
    );
}

// Fixtures where code point
// order and UTF-16 unit order disagree.
#[test]
fn cmp_sort_key_orders_ids_by_code_point() {
    let sorted = |ids: &[&str]| {
        let mut entries: Vec<SourcedEntry> = ids
            .iter()
            .map(|id| {
                let mut inner = sample_scored_entry();
                inner.id = ItemId::new(*id);
                SourcedEntry::new(gid("same"), inner)
            })
            .collect();
        entries.sort_by(SourcedEntry::cmp_sort_key);
        entries.into_iter().map(|e| e.inner.id).collect::<Vec<_>>()
    };

    assert_eq!(
        sorted(&["\u{1F600}", "\u{FDFD}"]),
        ["\u{FDFD}", "\u{1F600}"]
    );
    assert_eq!(
        sorted(&["a\u{1F600}", "a\u{E000}", "a\u{D7FF}"]),
        ["a\u{D7FF}", "a\u{E000}", "a\u{1F600}"]
    );
    assert_eq!(
        sorted(&["\u{1F601}", "\u{1F600}"]),
        ["\u{1F600}", "\u{1F601}"]
    );
}
