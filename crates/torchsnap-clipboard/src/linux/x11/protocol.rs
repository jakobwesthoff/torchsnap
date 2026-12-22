// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The decisions of the selection protocol, kept apart from the
//! connection so they are tested with plain atoms.

use crate::linux::limits::ReadFailure;
use std::ops::Range;
use x11rb::protocol::res::{ClientIdMask, ClientIdValue};
use x11rb::protocol::xproto::{Atom, Timestamp, Window};
use x11rb::{CURRENT_TIME, NONE};

/// The atoms of a `TARGETS` answer, a list of 32-bit values in the
/// client's byte order.
pub(crate) fn atoms_of(answer: &[u8]) -> Vec<Atom> {
    let (atoms, _) = answer.as_chunks::<4>();
    atoms
        .iter()
        .map(|atom| Atom::from_ne_bytes(*atom))
        .collect()
}

/// Whether a `TARGETS` answer means the clipboard was cleared: refused,
/// timed out, not an `ATOM` list (the reader refuses those) or without
/// atoms. On GNOME a clear looks like this: Mutter stays the owner and
/// refuses `TARGETS`.
pub(crate) fn targets_cleared(answer: &Result<Vec<Atom>, ReadFailure>) -> bool {
    match answer {
        Ok(targets) => targets.is_empty(),
        Err(_) => true,
    }
}

// =========================================================================
// The owner side
// =========================================================================
//
// The rules of rclipboard 0.0.1's owner (`src/platform/x11.rs`; GitHub,
// Inc., MIT, see `THIRD-PARTY-NOTICES`), taken out of the owner thread.

/// The targets the owner serves itself, beside the content.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MetaTargets {
    pub(crate) targets: Atom,
    pub(crate) timestamp: Atom,
    pub(crate) multiple: Atom,
    pub(crate) save_targets: Atom,
}

/// The `TARGETS` answer: the meta targets, then the content targets.
pub(crate) fn targets_answer(meta: &MetaTargets, content_targets: &[Atom]) -> Vec<Atom> {
    let mut answer = vec![
        meta.targets,
        meta.timestamp,
        meta.multiple,
        meta.save_targets,
    ];
    answer.extend_from_slice(content_targets);
    answer
}

/// The largest answer written as one property; a larger one goes out as
/// `INCR` in chunks of this size. `ChangeProperty` has a 24-byte header,
/// or 28 bytes with BIG-REQUESTS, so 32 bytes below the server's request
/// maximum leave room for either.
pub(crate) fn incr_threshold(maximum_request_bytes: usize) -> usize {
    maximum_request_bytes.saturating_sub(32)
}

/// The bytes of the `INCR` chunk that starts at `offset`. At the end of
/// the data it is empty: the zero-length chunk that ends the transfer.
pub(crate) fn chunk_at(offset: usize, len: usize, threshold: usize) -> Range<usize> {
    let start = offset.min(len);
    start..start.saturating_add(threshold).min(len)
}

/// Whether a request stamped `request_time` may see the content claimed
/// at `claim_time`: `CurrentTime`, or a time at or after the claim. X
/// times are 32-bit milliseconds that wrap, so the difference decides.
pub(crate) fn is_current(request_time: Timestamp, claim_time: Timestamp) -> bool {
    request_time == CURRENT_TIME || request_time.wrapping_sub(claim_time).cast_signed() >= 0
}

/// The list a `MULTIPLE` request gets back: its `ATOM_PAIR`s of target
/// and property, with the property of each pair `serve` could not write
/// set to `None`. `serve(target, property)` writes one answer, or starts
/// an `INCR` transfer on it. A pair that names `MULTIPLE` again, or no
/// property, is not served. `None` refuses the whole request: a list of
/// odd length is no list of pairs.
pub(crate) fn multiple_answers(
    multiple: Atom,
    pairs: &[Atom],
    mut serve: impl FnMut(Atom, Atom) -> bool,
) -> Option<Vec<Atom>> {
    let (pairs, odd) = pairs.as_chunks::<2>();
    if !odd.is_empty() {
        return None;
    }
    let answers = pairs
        .iter()
        .flat_map(|&[target, property]| {
            let served = target != multiple && property != NONE && serve(target, property);
            [target, if served { property } else { NONE }]
        })
        .collect();
    Some(answers)
}

/// The targets the clipboard manager is asked to save: the content
/// targets, without the ones the owner serves itself. xfsettingsd saves
/// nothing for an empty list.
pub(crate) fn save_targets_property(meta: &MetaTargets, content_targets: &[Atom]) -> Vec<Atom> {
    let served = [
        meta.targets,
        meta.timestamp,
        meta.multiple,
        meta.save_targets,
    ];
    content_targets
        .iter()
        .copied()
        .filter(|target| !served.contains(target))
        .collect()
}

// =========================================================================
// The hand-off at quit
// =========================================================================

/// What `hand_off` does, from the owners it found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HandOffStep {
    /// No clipboard manager runs.
    NoManager,
    /// The clipboard has no owner, or another process's.
    NotOurs,
    /// The owner thread holds the clipboard: hand it to the manager.
    HandOff,
    /// Another window of this process holds it, GPUI's: take its content
    /// over first, then hand it off.
    TakeOver,
}

/// `owner_pid` asks the X server for the process of a window's client;
/// it runs only for a clipboard owner that is not the owner thread's.
pub(crate) fn hand_off_step(
    manager: Window,
    clipboard_owner: Window,
    own_window: Option<Window>,
    owner_pid: impl FnOnce(Window) -> Option<u32>,
    this_pid: u32,
) -> HandOffStep {
    if manager == NONE {
        return HandOffStep::NoManager;
    }
    if clipboard_owner == NONE {
        return HandOffStep::NotOurs;
    }
    if own_window == Some(clipboard_owner) {
        return HandOffStep::HandOff;
    }
    if owner_pid(clipboard_owner) == Some(this_pid) {
        HandOffStep::TakeOver
    } else {
        HandOffStep::NotOurs
    }
}

/// The process id in an X-Resource `QueryClientIds` answer.
pub(crate) fn pid_from(ids: &[ClientIdValue]) -> Option<u32> {
    ids.iter()
        .find(|id| id.spec.mask.contains(ClientIdMask::LOCAL_CLIENT_PID))
        .and_then(|id| id.value.first().copied())
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
