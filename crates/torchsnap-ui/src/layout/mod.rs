// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout components: sidebar, section, row, banner, stat row, window
//! chrome.

pub mod banner;
pub mod row;
pub mod section;
pub mod sidebar;
pub mod stat_row;
pub mod window_chrome;

use std::rc::Rc;

use gpui::{App, Window};

/// A callback a component runs on activation. It sits in an `Rc` so a
/// component can hand it to several event listeners.
pub(crate) type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
