// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the host gives a gadget, one module per job:
//!
//! - `host_api`: the contract between the host and its gadgets, with the
//!   `Gadget` trait, the commands and views, the host services, frecency
//!   and the status notes.
//! - `gadget_source`: where a gadget's files come from, path safety and
//!   the argument rules of commands.
//! - `caps`: the capabilities a gadget's manifest can grant.
//! - `clipboard_watch`: the one watch of the clipboard for all gadgets.
//! - `images`: the decode pool, the icon cache and the application icons.
//! - `network`: the guarded HTTP client and the website metadata service.

pub mod caps;
pub mod clipboard_watch;
pub mod gadget_source;
pub mod host_api;
pub mod images;
pub mod network;
