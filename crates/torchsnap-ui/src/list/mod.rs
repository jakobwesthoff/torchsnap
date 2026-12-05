// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The parts of a result list: a row with an icon, a title and a subtitle
//! whose matches are highlighted, the box its icon sits in, section
//! headers, a grid of equal cells with its caption, and stand-ins for
//! items not loaded yet.

pub mod item_grid;
pub mod list_icon;
pub mod list_row;
pub mod placeholder;
pub mod section_header;

pub use item_grid::{GridCaption, GridCell, GridRow, ItemGrid};
pub use list_icon::ListIcon;
pub use list_row::{ListRow, RowHeight};
pub use placeholder::{PlaceholderCell, PlaceholderLook, PlaceholderRow};
pub use section_header::SectionHeader;
