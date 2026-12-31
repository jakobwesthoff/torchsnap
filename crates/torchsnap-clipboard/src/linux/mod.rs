// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Linux backends and the format code they share.

mod data_control;
mod file_list;
mod formats;
mod limits;
mod marks;
mod pipe_read;
mod x11;

pub use data_control::DataControlClipboard;
pub use x11::{X11Clipboard, XServer};
