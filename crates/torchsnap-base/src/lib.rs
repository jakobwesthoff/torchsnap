// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The foundation every other Torchsnap host crate builds on: error
//! chains, best-effort helpers, panic recovery, path resolution, unicode
//! helpers, the app directories, bounded file reads, the copy of a picked
//! file, text search, the clock, the recurring-work service and the handle
//! of the async runtime.
//!
//! The crate depends on no other Torchsnap host crate, only on the
//! manifest rules of `torchsnap-gadget-manifest`.

pub mod app_dirs;
pub mod best_effort;
pub mod error;
pub mod file_copy;
pub mod fs_read;
pub mod panics;
pub mod paths;
pub mod recurring;
pub mod runtime;
pub mod search;
pub mod time;
pub mod unicode;
