// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The decisions of the selection protocol, kept apart from the
//! connection so they are tested with plain atoms.

use crate::linux::limits::ReadFailure;
use x11rb::protocol::xproto::Atom;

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

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
