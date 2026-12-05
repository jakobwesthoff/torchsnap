// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The parts of a result list: a row with an icon, a title and a subtitle
//! whose matches are highlighted, and the box its icon sits in.

pub mod list_icon;
pub mod list_row;
pub mod section_header;

pub use list_icon::ListIcon;
pub use list_row::ListRow;
pub use section_header::SectionHeader;
