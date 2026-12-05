// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The updater: feed, verification, download, extraction, the state
//! machine and its schedule, behind the `UpdateBackend` seam.
//!
//! TODO: the updater contracts package fills `backend.rs` and this file's
//! contracts; R6 and R8 fill the rest.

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
pub mod verify;
