// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Scrolling: scroll sources, the scrollbar, `ScrollView`, `VirtualList`
//! and the row steps of lists that scroll by rows.

use std::sync::Arc;

use gpui::ElementId;

pub mod columns;
pub mod handle_steps;
pub mod row_steps;
pub mod scroll_view;
pub mod scrollbar;
pub mod source;
pub mod virtual_list;

pub use columns::{ColumnHeader, ColumnInsets, ColumnLayout, ColumnSpec, Resize};
pub use row_steps::RowSteps;
pub use scroll_view::ScrollView;
pub use scrollbar::{Scrollbar, ScrollbarVisibility};
pub use source::ScrollSource;
pub use virtual_list::{TailTracker, VirtualList, VirtualListEvent};

/// The id of a part that a component owns inside the element `id`, so the
/// state of the parts stays apart.
pub(crate) fn child_id(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}
