// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inline view of a search: the one gadget-drawn view above the rows
//! (ADR 0120). The shared renderer draws its frame
//! (`shared::gadget_view`); what the frame says, its option key and its
//! icons are the launcher's, since they read the port's `InlineView`.
//!
//! For assistive technology the frame is one option of the results list,
//! named by its title and caption.

use torchsnap_gadget_ui::ui::IconSize;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::traits::Selectable as _;

#[cfg(test)]
pub(super) use crate::shared::gadget_view::{CONTENT_ID, FRAME_ID};
pub(super) use crate::shared::gadget_view::{InlineFrame, InlineIcon, icon_points};
use crate::shared::gadget_view::{inline_label, node_icons};

use crate::ports::launcher::{EntryIcon, InlineContent, InlineView};

// =========================================================
// What the frame says
// =========================================================

/// The frame's name for assistive technology: the title, and after a
/// comma the caption, the first muted text of the content. A calculator's
/// answer reads "4, 2+2".
pub(super) fn label(view: &InlineView) -> String {
    inline_label(&view.title, &view.content)
}

/// The frame as an option of the results list. A stale frame, the view
/// of the previous query, is no option: it cannot be selected and leaves
/// the tree until its search answers.
pub(super) fn accessible(view: &InlineView, selected: bool, stale: bool) -> Accessible {
    let accessible = Accessible::labelled(Role::ListBoxOption, label(view)).selected(selected);
    if stale {
        accessible.hidden()
    } else {
        accessible
    }
}

/// The key the query field names the frame by as its active option. The
/// leading NUL keeps it apart from every row's `<source>/<id>`, which a
/// gadget can spell like anything else.
pub(super) fn option_key(view: &InlineView) -> String {
    format!("\u{0}inline/{}/{}", view.owner, view.key)
}

/// Every icon of `node` with the size it is drawn at, depth first.
pub(super) fn icons(node: &InlineContent) -> Vec<(&EntryIcon, IconSize)> {
    node_icons(node)
}

#[cfg(test)]
#[path = "inline_view_tests.rs"]
mod tests;
