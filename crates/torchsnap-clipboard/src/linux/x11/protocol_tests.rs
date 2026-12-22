// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_targets_answer_is_read_as_atoms() {
    let answer: Vec<u8> = [4_u32, 300, 70_000]
        .iter()
        .flat_map(|atom| atom.to_ne_bytes())
        .collect();
    assert_eq!(atoms_of(&answer), [4, 300, 70_000]);
}

#[test]
fn a_targets_answer_with_atoms_is_not_cleared() {
    assert!(!targets_cleared(&Ok(vec![4, 300])));
}

#[test]
fn a_refused_timed_out_or_empty_targets_answer_means_cleared() {
    assert!(targets_cleared(&Err(ReadFailure::Refused)));
    assert!(targets_cleared(&Err(ReadFailure::TimedOut)));
    assert!(targets_cleared(&Ok(Vec::new())));
}

// =========================================================================
// The owner side
// =========================================================================

const META: MetaTargets = MetaTargets {
    targets: 10,
    timestamp: 11,
    multiple: 12,
    save_targets: 13,
};

#[test]
fn the_targets_answer_lists_the_meta_targets_then_the_content() {
    assert_eq!(
        targets_answer(&META, &[300, 301]),
        [10, 11, 12, 13, 300, 301]
    );
}

#[test]
fn the_incr_threshold_is_32_bytes_below_the_request_maximum() {
    assert_eq!(incr_threshold(256 * 1024), 256 * 1024 - 32);
    assert_eq!(incr_threshold(4 * 1024 * 1024), 4 * 1024 * 1024 - 32);
    assert_eq!(incr_threshold(16 * 1024 * 1024), 16 * 1024 * 1024 - 32);
}

#[test]
fn incr_chunks_cover_the_data_and_end_with_an_empty_one() {
    assert_eq!(chunk_at(0, 10, 4), 0..4);
    assert_eq!(chunk_at(4, 10, 4), 4..8);
    assert_eq!(chunk_at(8, 10, 4), 8..10);
    assert_eq!(chunk_at(10, 10, 4), 10..10);
}

#[test]
fn a_request_at_or_after_the_claim_is_current() {
    assert!(is_current(1000, 1000));
    assert!(is_current(1001, 1000));
    assert!(is_current(CURRENT_TIME, 1000));
}

#[test]
fn a_request_before_the_claim_is_not_current() {
    assert!(!is_current(999, 1000));
}

/// The server's clock wraps after about 49 days.
#[test]
fn a_request_just_after_the_clock_wrapped_is_current() {
    assert!(is_current(5, u32::MAX - 5));
    assert!(!is_current(u32::MAX - 5, 5));
}

#[test]
fn multiple_serves_each_pair() {
    let mut served = Vec::new();
    let answers = multiple_answers(META.multiple, &[300, 400, 301, 401], |target, property| {
        served.push((target, property));
        true
    });
    assert_eq!(answers, Some(vec![300, 400, 301, 401]));
    assert_eq!(served, [(300, 400), (301, 401)]);
}

#[test]
fn multiple_sets_the_property_of_a_refused_pair_to_none() {
    let answers = multiple_answers(META.multiple, &[300, 400, 999, 401], |target, _| {
        target == 300
    });
    assert_eq!(answers, Some(vec![300, 400, 999, NONE]));
}

#[test]
fn multiple_never_serves_a_nested_multiple_or_a_pair_without_property() {
    let mut served = Vec::new();
    let answers = multiple_answers(
        META.multiple,
        &[META.multiple, 400, 300, NONE],
        |target, property| {
            served.push((target, property));
            true
        },
    );
    assert_eq!(answers, Some(vec![META.multiple, NONE, 300, NONE]));
    assert!(served.is_empty());
}

#[test]
fn multiple_with_an_odd_list_is_refused() {
    assert_eq!(
        multiple_answers(META.multiple, &[300, 400, 301], |_, _| true),
        None
    );
}

#[test]
fn the_save_targets_list_holds_the_content_targets_only() {
    assert_eq!(
        save_targets_property(&META, &[300, META.targets, 301, META.multiple]),
        [300, 301]
    );
}

// =========================================================================
// The hand-off at quit
// =========================================================================

const MANAGER: Window = 50;
const OWN_WINDOW: Window = 60;
const OTHER_WINDOW: Window = 70;

#[test]
fn the_own_owner_hands_off_to_the_manager() {
    assert_eq!(
        hand_off_step(MANAGER, OWN_WINDOW, Some(OWN_WINDOW)),
        HandOffStep::HandOff
    );
}

/// GPUI's window is one of this process, and its content stays with it.
#[test]
fn another_window_keeps_its_clipboard() {
    assert_eq!(
        hand_off_step(MANAGER, OTHER_WINDOW, Some(OWN_WINDOW)),
        HandOffStep::NotOurs
    );
    assert_eq!(
        hand_off_step(MANAGER, OTHER_WINDOW, None),
        HandOffStep::NotOurs
    );
}

#[test]
fn without_a_manager_nothing_is_handed_off() {
    assert_eq!(
        hand_off_step(NONE, OWN_WINDOW, Some(OWN_WINDOW)),
        HandOffStep::NoManager
    );
}

#[test]
fn a_cleared_clipboard_is_not_handed_off() {
    assert_eq!(
        hand_off_step(MANAGER, NONE, Some(OWN_WINDOW)),
        HandOffStep::NotOurs
    );
    assert_eq!(hand_off_step(MANAGER, NONE, None), HandOffStep::NotOurs);
}
