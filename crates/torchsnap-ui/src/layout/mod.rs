// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout components: sidebar, section, row, banner, stat row, empty
//! state, split pane, detail pane, window chrome.

pub mod banner;
pub mod card;
pub mod detail_pane;
pub mod empty_state;
pub mod hint_bar;
pub mod permission_list;
pub mod row;
pub mod row_note;
mod search_row;
pub mod section;
mod selectable;
pub mod sidebar;
pub mod split_pane;
pub mod stat_row;
pub mod switch_row;
pub mod window_chrome;

pub use card::Card;
pub use detail_pane::DetailPane;
pub use empty_state::EmptyState;
pub use hint_bar::{HintBar, HintItem};
pub use search_row::SearchRow;
pub use selectable::selectable;
pub use split_pane::{SplitPane, SplitShare};
pub use switch_row::SwitchRow;

pub(crate) use crate::controls::interaction::Handler;
