// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The X11 clipboard: XFixes for the owner changes, conversions of the
//! `CLIPBOARD` selection for the content, and an owner thread that holds
//! what Torchsnap writes and hands it to the clipboard manager at quit.
//!
//! Each thread owns its connection and nothing shares one, so no thread
//! reads another's events. The X server sends a connection its events and
//! replies in the order it produces them, so a new owner's change arrives
//! before that owner's answer to a conversion; the capture relies on it.

mod atoms;
mod capture;
mod clipboard;
mod owner;
mod protocol;
mod reader;
mod wait;
mod watch;

pub use clipboard::{X11Clipboard, XServer};
