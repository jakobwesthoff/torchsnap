// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The macOS pasteboard: clipboard-rs reads and writes the formats,
//! `NSPasteboard` gives the marks, the picture types the writing app put
//! there and the `changeCount` the watch polls.

mod clipboard;
mod marks;

pub use clipboard::MacClipboard;
