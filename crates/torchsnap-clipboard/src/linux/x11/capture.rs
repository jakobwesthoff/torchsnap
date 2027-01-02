// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One clipboard change read from its owner: `TARGETS`, the marks, then
//! the formats, ended early when a newer owner change arrives.
//!
//! Follows the capture of xwayclip 0.2.2 (Ray, MIT, see
//! `THIRD-PARTY-NOTICES`), which checks for a pending owner change before
//! each target. No code was copied.

use crate::linux::formats::{IMAGE_READ_TYPES, content_of, read_plan};
use crate::linux::limits::{HINT_READ_LIMITS, ReadFailure, ReadLimits, TARGETS_READ_LIMITS};
use crate::linux::marks::{
    PASSWORD_HINT_TYPE, hint_conceals, offers_own_write_marker, offers_password_hint,
};
use crate::linux::x11::atoms::TypeAtoms;
use crate::linux::x11::protocol::{atoms_of, targets_cleared};
use crate::linux::x11::reader::{Conversion, PendingChange};
use crate::marks::reads_content;
use crate::{ClipboardChange, ContentOrigin};
use x11rb::errors::{ConnectionError, ReplyError};
use x11rb::protocol::xproto::{Atom, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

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
/// always, then [`capture_offer`] over the offered targets whose names
/// [`offered_names`] gives. `content_limits` bounds the reads of the content.
pub(crate) fn capture_change(
    conversion: &Conversion<'_>,
    types: &TypeAtoms,
    pending: &mut PendingChange,
    content_limits: &ReadLimits,
) -> Result<Option<ClipboardChange>, CaptureEnd> {
    let targets =
        ends_capture(conversion.read(conversion.atoms.TARGETS, &TARGETS_READ_LIMITS, pending))?
            .map(|answer| atoms_of(&answer));
    if targets_cleared(&targets) {
        log::debug!(
            "Passed over a clipboard change: its owner offers no targets, as after a clear"
        );
        return Ok(None);
    }
    let offered = offered_names(
        &targets.unwrap_or_default(),
        |atom| types.name_of(atom),
        |atoms| atom_names(conversion.connection, atoms),
    )
    .map_err(CaptureEnd::Broken)?;
    let names: Vec<&str> = offered.iter().map(|(_, name)| name.as_str()).collect();
    capture_offer(&names, content_limits, |mime, limits| {
        let target = offered
            .iter()
            .find(|(_, name)| name == mime)
            .map(|&(atom, _)| atom)
            .ok_or(ReadFailure::Refused)?;
        conversion.read(target, limits, pending)
    })
}

/// The most targets the crate has no name for that a read asks the server
/// to name.
const MAX_NAMED_TARGETS: usize = 64;

/// The offered targets with their names, in the order of `targets`.
///
/// Those the crate knows are named without the server. The others are only
/// of interest as a picture of another type, so their names are asked for
/// only when no picture type of [`IMAGE_READ_TYPES`] is offered. `ask` gets
/// them all at once, which costs one round trip.
pub(crate) fn offered_names<E>(
    targets: &[Atom],
    known: impl Fn(Atom) -> Option<&'static str>,
    ask: impl FnOnce(&[Atom]) -> Result<Vec<Option<String>>, E>,
) -> Result<Vec<(Atom, String)>, E> {
    let mut offered: Vec<(Atom, Option<String>)> = targets
        .iter()
        .map(|&atom| (atom, known(atom).map(str::to_owned)))
        .collect();
    let knows_a_picture = offered
        .iter()
        .filter_map(|(_, name)| name.as_deref())
        .any(|name| IMAGE_READ_TYPES.contains(&name));
    let unknown: Vec<Atom> = offered
        .iter()
        .filter(|(_, name)| name.is_none())
        .map(|&(atom, _)| atom)
        .take(MAX_NAMED_TARGETS)
        .collect();
    if !knows_a_picture && !unknown.is_empty() {
        let mut names = ask(&unknown)?.into_iter();
        let nameless = offered.iter_mut().filter(|(_, name)| name.is_none());
        for (_, name) in nameless.take(unknown.len()) {
            *name = names.next().flatten();
        }
    }
    Ok(offered
        .into_iter()
        .filter_map(|(atom, name)| name.map(|name| (atom, name)))
        .collect())
}

/// The name of each atom, `None` for one the server does not name.
fn atom_names(
    connection: &RustConnection,
    atoms: &[Atom],
) -> Result<Vec<Option<String>>, ConnectionError> {
    // All requests go out before the first answer is read.
    let cookies = atoms
        .iter()
        .map(|&atom| connection.get_atom_name(atom))
        .collect::<Result<Vec<_>, _>>()?;
    cookies
        .into_iter()
        .map(|cookie| match cookie.reply() {
            Ok(reply) => Ok(String::from_utf8(reply.name).ok()),
            // An owner may list a target that is no atom.
            Err(ReplyError::X11Error(_)) => Ok(None),
            Err(ReplyError::ConnectionError(error)) => Err(error),
        })
        .collect()
}

/// The marks and formats of one owner's offer, read through `convert`,
/// which does one conversion of a type name within its limits.
///
/// The marker wins: an own write reads nothing. An offered password hint
/// is read before any content; `secret`, or a hint that cannot be read,
/// conceals the change and nothing more is read. For each format the
/// types of its row are tried in order until one answers: GPUI lists
/// `text/plain;charset=utf-8` and refuses it, and serves `UTF8_STRING`.
/// A format whose read times out or is too large is missing. The formats
/// share `content_limits.max_bytes`: each may take what the ones before it
/// left. A change with no format read is not delivered.
pub(crate) fn capture_offer(
    offered: &[&str],
    content_limits: &ReadLimits,
    mut convert: impl FnMut(&str, &ReadLimits) -> Result<Vec<u8>, ReadFailure>,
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
            contents: Vec::new(),
            origin,
        }));
    }

    let mut contents = Vec::new();
    let mut bytes_left = content_limits.max_bytes;
    for (format, types) in read_plan(offered) {
        for mime in types {
            let limits = ReadLimits {
                max_bytes: bytes_left,
                ..*content_limits
            };
            let read = ends_capture(convert(mime, &limits))?.and_then(|answer| {
                let bytes = answer.len();
                Ok((content_of(format, mime, answer)?, bytes))
            });
            match read {
                Ok((content, bytes)) => {
                    bytes_left = bytes_left.saturating_sub(bytes);
                    contents.push(content);
                    break;
                }
                Err(ReadFailure::Refused) => {
                    log::debug!(mime:% = mime, format:? = format; "Skipped {mime}, which was refused or invalid, for the next type of {format:?}");
                }
                Err(failure) => {
                    log::warn!(format:? = format, mime:% = mime, reason:% = failure; "Could not read the format {format:?} as {mime}: {failure}. The copy goes on without it.");
                    break;
                }
            }
        }
    }
    if contents.is_empty() {
        log::debug!("Passed over a clipboard change: no format could be read");
        return Ok(None);
    }
    Ok(Some(ClipboardChange { contents, origin }))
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
