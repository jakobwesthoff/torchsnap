// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The contract between Torchsnap's host and its gadgets: the commands and
//! entries a search returns, the views a gadget shows, the services the
//! embedding program provides (`host`), the `Gadget` trait with its erased
//! search and settings page (`gadget_contract`), the frecency store that
//! ranks entries and the notes about gadget problems that the settings UI
//! shows (`gadget_status`).

pub mod clipboard;
pub mod commands;
pub mod entry_store;
pub mod frecency;
pub mod gadget_contract;
pub mod gadget_name;
pub mod gadget_status;
pub mod host;
pub mod inline_pool;
pub mod search_order;
pub mod shortcuts;
pub mod sinks;
pub mod user_stamp;
pub mod views;
