// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The foundation every other Torchsnap host crate builds on: error
//! chains, best-effort helpers, panic recovery, path resolution, unicode
//! helpers, the app directories, bounded file reads, text search, the
//! clock, the recurring-work service, the handle
//! of the async runtime, the records of the dev console (`console`), the
//! settings store (`settings`), the helper processes (`helper`), the old ids
//! of the renamed gadgets (`renamed_gadgets`) and the content a gadget
//! handles without holding it (`blob`).
//!
//! The crate depends on no other Torchsnap host crate, only on the
//! manifest rules of `torchsnap-gadget-manifest`.

pub mod app_dirs;
pub mod best_effort;
pub mod blob;
pub mod console;
pub mod error;
pub mod fs_read;
pub mod helper;
pub mod panics;
pub mod paths;
pub mod recurring;
pub mod renamed_gadgets;
pub mod runtime;
pub mod search;
pub mod settings;
pub mod time;
pub mod unicode;
