// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout components: sidebar, section, row, banner, window chrome.

pub mod banner;
pub mod card;
pub mod hint_bar;
pub mod permission_list;
pub mod row;
pub mod row_note;
mod search_row;
pub mod section;
mod selectable;
pub mod sidebar;
pub mod switch_row;
pub mod window_chrome;

pub use card::Card;
pub use hint_bar::{HintAction, HintBar, HintItem};
pub use search_row::SearchRow;
pub use selectable::selectable;
pub use switch_row::SwitchRow;

pub(crate) use crate::controls::interaction::Handler;
