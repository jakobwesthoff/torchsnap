// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;

fn stamp(ring: &mut Ring, at_us: u64) {
    ring.push(at_us, Step::TextChanged, Detail::default());
}

fn seqs(answer: &Answer) -> Vec<u64> {
    answer.events.iter().map(|event| event.seq).collect()
}

#[test]
fn an_empty_ring_answers_nothing_and_a_zero_cursor() {
    let ring = Ring::new(4);

    let answer = ring.read(None).expect("no cursor is never ahead");

    assert_eq!(
        answer,
        Answer {
            events: vec![],
            next: 0,
            dropped: 0
        }
    );
}

#[test]
fn steps_come_back_oldest_first_with_their_numbers() {
    let mut ring = Ring::new(4);
    ring.push(10, Step::TextChanged, Detail::default());
    ring.push(25, Step::OpenSent, Detail::default());
    ring.push(40, Step::QuerySent, Detail::default());

    let answer = ring.read(None).expect("reads");

    assert_eq!(seqs(&answer), vec![1, 2, 3]);
    let steps: Vec<_> = answer.events.iter().map(|event| event.step).collect();
    assert_eq!(
        steps,
        vec![Step::TextChanged, Step::OpenSent, Step::QuerySent]
    );
    let stamps: Vec<_> = answer.events.iter().map(|event| event.at_us).collect();
    assert_eq!(stamps, vec![10, 25, 40]);
    assert_eq!((answer.next, answer.dropped), (3, 0));
}

#[test]
fn the_ring_never_holds_more_than_its_capacity() {
    let mut ring = Ring::new(3);
    for at in 0..5 {
        stamp(&mut ring, at);
    }

    let answer = ring.read(None).expect("reads");

    assert_eq!(seqs(&answer), vec![3, 4, 5]);
}

#[test]
fn a_wrapped_ring_says_how_many_steps_the_reader_missed() {
    let mut ring = Ring::new(3);
    for at in 0..5 {
        stamp(&mut ring, at);
    }

    let from_start = ring.read(None).expect("reads");
    assert_eq!((from_start.dropped, from_start.next), (2, 5));

    // The reader saw step 1; 2 is gone, 3 to 5 remain.
    let after_one = ring.read(Some(1)).expect("reads");
    assert_eq!(seqs(&after_one), vec![3, 4, 5]);
    assert_eq!(after_one.dropped, 1);
}

#[test]
fn a_reader_that_keeps_up_loses_nothing() {
    let mut ring = Ring::new(3);
    stamp(&mut ring, 1);
    stamp(&mut ring, 2);
    let first = ring.read(None).expect("reads");

    stamp(&mut ring, 3);
    stamp(&mut ring, 4);
    let second = ring.read(Some(first.next)).expect("reads");

    assert_eq!(seqs(&second), vec![3, 4]);
    assert_eq!(second.dropped, 0);
}

#[test]
fn the_cursor_of_the_newest_step_returns_nothing_and_the_same_cursor() {
    let mut ring = Ring::new(3);
    stamp(&mut ring, 1);

    let answer = ring.read(Some(1)).expect("reads");

    assert_eq!(
        answer,
        Answer {
            events: vec![],
            next: 1,
            dropped: 0
        }
    );
}

#[test]
fn a_cursor_ahead_of_the_newest_step_is_refused() {
    let mut ring = Ring::new(3);
    stamp(&mut ring, 1);

    let refused = ring.read(Some(9)).expect_err("step 9 is not recorded");

    assert_eq!(
        refused,
        CursorAhead {
            since: 9,
            newest: 1
        }
    );
}

#[test]
fn clearing_forgets_the_steps_but_keeps_the_numbering() {
    let mut ring = Ring::new(3);
    stamp(&mut ring, 1);
    stamp(&mut ring, 2);
    ring.clear();

    let cleared = ring
        .read(Some(2))
        .expect("a cursor from before stays valid");
    assert_eq!(
        (cleared.events.len(), cleared.next, cleared.dropped),
        (0, 2, 0)
    );

    let from_start = ring.read(None).expect("reads");
    assert_eq!((from_start.events.len(), from_start.dropped), (0, 2));

    stamp(&mut ring, 3);
    assert_eq!(seqs(&ring.read(Some(2)).expect("reads")), vec![3]);
}

#[test]
fn a_long_query_is_kept_only_up_to_its_first_256_characters() {
    // Multi-byte characters count as one each, so the cut never splits a
    // character.
    let mut ring = Ring::new(4);
    let long = "ü".repeat(300);
    ring.push(
        0,
        Step::TextChanged,
        Detail {
            query: Some(long),
            ..Detail::default()
        },
    );

    let answer = ring.read(None).expect("reads");
    let kept = answer.events[0]
        .query
        .as_deref()
        .expect("the step keeps its query");

    assert_eq!(kept, "ü".repeat(QUERY_LIMIT));
}

#[test]
fn a_cut_query_gives_back_the_memory_of_the_rest() {
    // The cut exists to bound the ring's memory, so the kept text must not
    // hold on to the allocation of the whole paste.
    let mut ring = Ring::new(4);
    ring.push(
        0,
        Step::TextChanged,
        Detail {
            query: Some("x".repeat(100_000)),
            ..Detail::default()
        },
    );

    // `read` hands out clones, which are allocated to their length, so
    // the check looks at the ring's own copy.
    let kept = ring.events[0]
        .query
        .as_ref()
        .expect("the step keeps its query");

    assert!(kept.capacity() < 1_000, "capacity {}", kept.capacity());
}

#[test]
fn a_query_within_the_limit_is_kept_whole() {
    let mut ring = Ring::new(4);
    ring.push(
        0,
        Step::QuerySent,
        Detail {
            query: Some(":kiss".to_owned()),
            ..Detail::default()
        },
    );

    let answer = ring.read(None).expect("reads");

    assert_eq!(answer.events[0].query.as_deref(), Some(":kiss"));
}

#[test]
fn an_event_leaves_out_the_details_its_step_has_none_of() {
    let mut ring = Ring::new(2);
    ring.push(
        7,
        Step::TreeReceived,
        Detail {
            version: Some(4),
            total: Some(1800),
            sent: Some(60),
            ..Detail::default()
        },
    );

    let wire = serde_json::to_value(ring.read(None).expect("reads")).expect("serializes");

    assert_eq!(
        wire,
        json!({
            "events": [{
                "seq": 1, "at_us": 7, "step": "tree_received",
                "version": 4, "total": 1800, "sent": 60
            }],
            "next": 1,
            "dropped": 0
        })
    );
}

#[test]
fn every_step_has_its_snake_case_wire_name() {
    let names: Vec<_> = [
        Step::TextChanged,
        Step::OpenSent,
        Step::QuerySent,
        Step::LaneReplied,
        Step::TreeReceived,
        Step::PanelStarted,
        Step::Prepainted,
        Step::ExcerptAsked,
    ]
    .map(|step| serde_json::to_value(step).expect("serializes"))
    .to_vec();

    assert_eq!(
        names,
        vec![
            json!("text_changed"),
            json!("open_sent"),
            json!("query_sent"),
            json!("lane_replied"),
            json!("tree_received"),
            json!("panel_started"),
            json!("prepainted"),
            json!("excerpt_asked"),
        ]
    );
}
