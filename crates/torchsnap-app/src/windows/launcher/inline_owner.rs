// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The owner the renderer draws a search's inline view for. It is built
//! anew for each frame, like a view's owner, and strips the content's
//! prefix before it asks the host's tables.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, Pixels, Point, SharedString, Window};
use torchsnap_markdown::Document;
use torchsnap_ui::controls::time_label::{Now, TimeSource};
use torchsnap_ui::primitive::{ActionableState, Picture, TreeOwner};
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::text::Block;
use torchsnap_ui_kit::{Action, Icon, Slot};

use crate::views::owner::{FramePictures, IconPictures};

/// The owner of a search's inline view: it shows, and runs nothing. Its
/// actions run as the frame's, from the launcher's keys and clicks.
pub(super) struct InlineOwner {
    /// The host's parse of the content's markdown, by the UI tree path.
    pub(super) markdown: HashMap<String, Arc<Document>>,
    pub(super) images: FramePictures,
    pub(super) icons: IconPictures,
    /// What the renderer's path of a content node has before its UI tree
    /// path (`inline_view::content_prefix`).
    pub(super) content_prefix: SharedString,
    /// Whether the launcher's selection is on the view.
    pub(super) selected: bool,
    pub(super) time_source: Arc<dyn TimeSource>,
}

impl TreeOwner<String> for InlineOwner {
    fn run(&self, _: &str, _: Slot, _: &Action<String>, _: &mut Window, _: &mut App) {}

    fn dismiss(&self, _: &str, _: &String, _: &mut Window, _: &mut App) {}

    /// The view holds no actionables of its own, so the one actionable
    /// asked about is the one around the card.
    fn actionable_state(&self, _: &str) -> ActionableState {
        ActionableState {
            selected: self.selected,
            ..ActionableState::default()
        }
    }

    fn selected_index(&self, _: &str) -> Option<u32> {
        None
    }

    fn image(&self, path: &str, source: &ImageSource) -> Picture {
        self.images.get(path, source)
    }

    fn icon_image(&self, icon: &Icon, side: f32) -> Picture {
        self.icons.get(icon, side)
    }

    fn document(&self, path: &str, _: &Block) -> Option<Arc<Document>> {
        let ui_tree_path = path
            .strip_prefix(self.content_prefix.as_ref())
            .unwrap_or(path);
        self.markdown.get(ui_tree_path).cloned()
    }

    // A search has no session that could open a link; the host's documents
    // keep each link's text without a target.
    fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}

    fn pointed(&self, _: &str, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

    fn now(&self) -> Now {
        self.time_source.now()
    }
}
