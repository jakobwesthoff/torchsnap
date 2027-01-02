// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The owner the renderer draws a search's inline view for. It is built
//! anew for each frame, like a view's owner, and strips the content's
//! prefix before it asks the host's tables.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::SharedString;
use torchsnap_markdown::Document;
use torchsnap_ui::primitive::{ActionableState, Picture, TreeOwner};
use torchsnap_ui::scroll::ScrollbarVisibility;
use torchsnap_ui::text::time_format::{Now, TimeSource};
use torchsnap_ui_kit::Icon;
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::text::Block;

use crate::components::gadget_view::owner::ui_tree_path;
use crate::components::gadget_view::owner::{FramePictures, IconPictures};

/// The owner of a search's inline view: it shows, and runs nothing. Its
/// actions run as the frame's, from the launcher's keys and clicks.
pub(in crate::windows::launcher) struct InlineOwner {
    /// The host's parse of the content's markdown, by the UI tree path.
    pub(in crate::windows::launcher) markdown: HashMap<String, Arc<Document>>,
    pub(in crate::windows::launcher) images: FramePictures,
    pub(in crate::windows::launcher) icons: IconPictures,
    /// What the renderer's path of a content node has before its UI tree
    /// path (`inline_view::content_prefix`).
    pub(in crate::windows::launcher) content_prefix: SharedString,
    /// Whether the launcher's selection is on the view.
    pub(in crate::windows::launcher) selected: bool,
    pub(in crate::windows::launcher) time_source: Arc<dyn TimeSource>,
}

impl TreeOwner<String> for InlineOwner {
    /// The view holds no actionables of its own, so the one actionable
    /// asked about is the one around the card.
    fn actionable_state(&self, _: &str) -> ActionableState {
        ActionableState {
            selected: self.selected,
            ..ActionableState::default()
        }
    }

    fn image(&self, path: &str, source: &ImageSource) -> Picture {
        self.images.get(path, source)
    }

    fn icon_image(&self, icon: &Icon, side: f32) -> Picture {
        self.icons.get(icon, side)
    }

    fn document(&self, path: &str, _: &Block) -> Option<Arc<Document>> {
        self.markdown
            .get(ui_tree_path(&self.content_prefix, path))
            .cloned()
    }

    // `open_link` keeps its default: a search has no session that could
    // open a link, and the host's documents keep each link's text without
    // a target.

    fn now(&self) -> Now {
        self.time_source.now()
    }

    fn scrollbars(&self) -> ScrollbarVisibility {
        ScrollbarVisibility::OnHover
    }
}
