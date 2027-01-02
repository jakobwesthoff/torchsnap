// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's own updater (ADR 0025).
//!
//! It reads the same feed, trusts the same minisign key and installs the
//! same `Torchsnap.app.tar.gz` as the `tauri-plugin-updater` of 0.16.x
//! (ADR 0025), so both generations update from one release.
//!
//! - [`backend`]: the seam. The state machine and the update window know
//!   [`backend::UpdateBackend`] and its types, never the engine.
//! - [`engine`]: `FeedBackend`, the backend built from [`feed`],
//!   [`verify`], [`download`] and [`extract`], with the bundle swap behind
//!   [`backend::BundleSwap`], which the app implements over the platform
//!   crate.
//! - [`location`]: which install locations can replace themselves.
//! - [`release_file`]: the file a user downloads by hand, and its address.
//! - [`target`]: what the client differs in per system.
//! - [`state`], [`schedule`], [`release_notes`], [`marker`]: the update
//!   state machine, the check schedule, the release notes the window shows
//!   and the "show launcher after update" marker.
//! - [`welcome`]: the state of the first-run welcome.

pub mod backend;
pub mod download;
pub mod engine;
pub mod extract;
pub mod feed;
pub mod location;
pub mod marker;
pub mod release_file;
pub mod release_notes;
pub mod schedule;
pub mod state;
pub mod target;
#[cfg(test)]
mod testkit;
pub mod verify;
pub mod welcome;

use backend::{CheckError, InstallError};

/// The sentence the update window shows for a failed update. `error` is
/// what `Phase::Failed` holds: a [`CheckError`] or an [`InstallError`]
/// at its root. Any other error has no window sentence of its own, so
/// its whole chain stands in.
pub fn failure_sentence(error: &anyhow::Error) -> String {
    if let Some(error) = error.downcast_ref::<CheckError>() {
        error.sentence()
    } else if let Some(error) = error.downcast_ref::<InstallError>() {
        error.sentence()
    } else {
        format!("{error:#}")
    }
}

/// The sentence and the technical cause, for "Copy details".
pub fn failure_detail(error: &anyhow::Error) -> String {
    if let Some(error) = error.downcast_ref::<CheckError>() {
        error.detail()
    } else if let Some(error) = error.downcast_ref::<InstallError>() {
        error.detail()
    } else {
        format!("{error:#}")
    }
}

#[cfg(test)]
mod tests;
