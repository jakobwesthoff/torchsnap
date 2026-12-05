// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's own updater (ADR 0079).
//!
//! It reads the same feed, trusts the same minisign key and installs the
//! same `Torchsnap.app.tar.gz` as the `tauri-plugin-updater` of 0.16.x
//! (ADR 0053), so both generations update from one release.
//!
//! - [`backend`]: the seam. The state machine and the update window know
//!   [`backend::UpdateBackend`] and its types, never the engine.
//! - [`engine`]: `FeedBackend`, the backend built from [`feed`],
//!   [`verify`], [`download`] and [`extract`], with the bundle swap behind
//!   [`backend::BundleSwap`], which the app implements over the platform
//!   crate.
//! - [`location`]: which install locations can replace themselves.
//! - [`state`], [`schedule`], [`release_notes`], [`marker`]: the update
//!   state machine, the check schedule, the release notes the window shows
//!   and the "show launcher after update" marker.

pub mod backend;
pub mod download;
pub mod engine;
pub mod extract;
pub mod feed;
pub mod location;
pub mod marker;
pub mod release_notes;
pub mod schedule;
pub mod state;
#[cfg(test)]
mod testkit;
pub mod verify;
