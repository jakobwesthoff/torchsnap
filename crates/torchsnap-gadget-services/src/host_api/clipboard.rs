// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The types of a clipboard change, which the host and the gadgets hand
//! each other. The backends stay with the platform.

pub use torchsnap_clipboard::{
    ClipContent, ClipFormat, ClipboardChange, ContentOrigin, OnChange, WatchHandle, WriteMarks,
};
