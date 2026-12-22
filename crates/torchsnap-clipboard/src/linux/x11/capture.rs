// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One clipboard change read from its owner: `TARGETS`, the marks, then
//! the formats, ended early when a newer owner change arrives.
//!
//! Follows the capture of xwayclip 0.2.2 (Ray, MIT, see
//! `THIRD-PARTY-NOTICES`), which checks for a pending owner change before
//! each target. No code was copied.

use crate::linux::formats::{read_plan, stored_bytes};
use crate::linux::limits::{FORMAT_READ_LIMITS, HINT_READ_LIMITS, ReadFailure, ReadLimits};
use crate::linux::marks::{
    PASSWORD_HINT_TYPE, hint_conceals, offers_own_write_marker, offers_password_hint,
};
use crate::linux::x11::atoms::TypeAtoms;
use crate::linux::x11::protocol::{atoms_of, targets_cleared};
use crate::linux::x11::reader::{Conversion, PendingChange};
use crate::marks::reads_content;
use crate::{ClipboardChange, ContentOrigin};
use x11rb::errors::ConnectionError;

/// Why a capture ended without a change to deliver or to drop.
#[derive(Debug)]
pub(crate) enum CaptureEnd {
    /// A newer owner change arrived; it waits in `pending`.
    Superseded,
    /// The watch is stopping.
    Stopped,
    /// The X connection broke; the watch reconnects.
    Broken(ConnectionError),
}

/// Reads the change whose owner `conversion` asks: `TARGETS` first,
/// always, then [`capture_offer`] over the offered targets the crate
/// knows by name.
pub(crate) fn capture_change(
    conversion: &Conversion<'_>,
    types: &TypeAtoms,
    pending: &mut PendingChange,
) -> Result<Option<ClipboardChange>, CaptureEnd> {
    let targets =
        ends_capture(conversion.read(conversion.atoms.TARGETS, &FORMAT_READ_LIMITS, pending))?
            .map(|answer| atoms_of(&answer));
    if targets_cleared(&targets) {
        log::debug!("the clipboard was cleared: its owner offers no targets");
        return Ok(None);
    }
    let offered: Vec<&'static str> = targets
        .unwrap_or_default()
        .into_iter()
        .filter_map(|atom| types.name_of(atom))
        .collect();
    capture_offer(&offered, |mime, limits| {
        let target = types.atom_of(mime).ok_or(ReadFailure::Refused)?;
        conversion.read(target, limits, pending)
    })
}

/// The marks and formats of one owner's offer, read through `convert`,
/// which does one conversion of a type name within its limits.
///
/// The marker wins: an own write reads nothing. An offered password hint
/// is read before any content; `secret`, or a hint that cannot be read,
/// conceals the change and nothing more is read. For each format the
/// types of its row are tried in order until one answers: GPUI lists
/// `text/plain;charset=utf-8` and refuses it, and serves `UTF8_STRING`.
/// A format whose read times out or is too large is missing. A change
/// with no format read is not delivered.
pub(crate) fn capture_offer(
    offered: &[&str],
    mut convert: impl FnMut(&'static str, &ReadLimits) -> Result<Vec<u8>, ReadFailure>,
) -> Result<Option<ClipboardChange>, CaptureEnd> {
    let mut origin = ContentOrigin {
        own_write: offers_own_write_marker(offered),
        ..ContentOrigin::default()
    };
    if !origin.own_write && offers_password_hint(offered) {
        let hint = ends_capture(convert(PASSWORD_HINT_TYPE, &HINT_READ_LIMITS))?;
        origin.concealed = hint_conceals(&hint);
    }
    if !reads_content(&origin) {
        return Ok(Some(ClipboardChange {
            formats: Vec::new(),
            origin,
        }));
    }

    let mut formats = Vec::new();
    for (format, types) in read_plan(offered) {
        for mime in types {
            let read = ends_capture(convert(mime, &FORMAT_READ_LIMITS))?
                .and_then(|answer| stored_bytes(format, mime, answer));
            match read {
                Ok(bytes) => {
                    formats.push((format, bytes));
                    break;
                }
                Err(ReadFailure::Refused) => {
                    log::debug!("{mime} was refused or invalid; try the next type of {format:?}");
                }
                Err(failure) => {
                    log::warn!("read {format:?} as {mime}: {failure}; the format is missing");
                    break;
                }
            }
        }
    }
    if formats.is_empty() {
        log::debug!("no format of the clipboard change could be read");
        return Ok(None);
    }
    Ok(Some(ClipboardChange { formats, origin }))
}

/// Splits a read: a failure that ends the whole capture becomes the
/// `Err`, any other result is this format's.
fn ends_capture(
    read: Result<Vec<u8>, ReadFailure>,
) -> Result<Result<Vec<u8>, ReadFailure>, CaptureEnd> {
    match read {
        Err(ReadFailure::Superseded) => Err(CaptureEnd::Superseded),
        Err(ReadFailure::Stopped) => Err(CaptureEnd::Stopped),
        Err(ReadFailure::XConnection(error)) => Err(CaptureEnd::Broken(error)),
        other => Ok(other),
    }
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod tests;
