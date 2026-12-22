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
