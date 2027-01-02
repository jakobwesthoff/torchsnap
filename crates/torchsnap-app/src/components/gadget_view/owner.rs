// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The owner the renderer draws a view's tree for, in the launcher and on
//! a gadget's settings page: it sends what the user does to the window's
//! [`ViewHandler`].
//!
//! An owner is built anew for each frame from what the window holds: the
//! tree and its version, the selection, the decoded pictures and the
//! icons. The renderer names every node by a prefix and the UI tree path:
//! a view's root. The owner strips the prefix before it asks the host's
//! tables.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Pixels, Point, SharedString, Window};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_markdown::Document;
use torchsnap_ui::primitive::report::FrameReport;
use torchsnap_ui::primitive::{ActionableState, ModalArea, Picture, TreeOwner};
use torchsnap_ui::scroll::ScrollbarVisibility;
use torchsnap_ui::text::time_format::{Now, TimeSource};
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::text::Block;
use torchsnap_ui_kit::{Action, Icon, Primitive, Slot};

use crate::ports::launcher::{SessionId, ViewTree};

// =========================================================
// Pictures and icons
// =========================================================

/// A picture of a view as the launcher decodes it: from the bytes of
/// `source`, fitted into a box of `box_px` device pixels as `fit` says.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ImageRequest {
    pub(crate) source: torchsnap_ui_kit::primitives::ImageSource,
    pub(crate) box_px: (u32, u32),
    pub(crate) fit: torchsnap_ui::image::Fit,
}

/// A decoded picture, or the end of trying: the image's box stays empty.
#[derive(Clone)]
pub(crate) enum ShownImage {
    Ready(Arc<gpui::RenderImage>),
    Failed,
}

/// The pictures the last frame of a tree drew, by path, as the image
/// decoder asks for them: the box of each in device pixels.
pub(crate) fn image_requests(
    report: &FrameReport,
    scale: f32,
) -> Vec<(SharedString, ImageRequest)> {
    report
        .images()
        .into_iter()
        .map(|frame| {
            let pixels = |points: Pixels| (f32::from(points) * scale).round().max(1.0) as u32;
            let request = ImageRequest {
                source: frame.source,
                box_px: (
                    pixels(frame.bounds.size.width),
                    pixels(frame.bounds.size.height),
                ),
                fit: match frame.fit {
                    torchsnap_ui_kit::tokens::ImageFit::Contain => {
                        torchsnap_ui::image::Fit::Contain
                    }
                    torchsnap_ui_kit::tokens::ImageFit::Cover => torchsnap_ui::image::Fit::Cover,
                },
            };
            (frame.path, request)
        })
        .collect()
}

/// The pictures an owner hands out for a frame, from what the frame before
/// drew. The frame before tells each image's box, which the decode is
/// for; the image at a path may show another source in the new tree, so
/// a picture goes by the source asked for, never by the path alone.
#[derive(Default)]
pub(crate) struct FramePictures {
    /// What the frame before drew at each path.
    drawn: HashMap<SharedString, ImageRequest>,
    /// The decoded and the failed pictures the launcher holds for it.
    shown: Arc<HashMap<ImageRequest, ShownImage>>,
}

impl FramePictures {
    pub(crate) fn new(
        requests: Vec<(SharedString, ImageRequest)>,
        shown: Arc<HashMap<ImageRequest, ShownImage>>,
    ) -> Self {
        Self {
            drawn: requests.into_iter().collect(),
            shown,
        }
    }

    /// The picture of `source` for the image at `path`: the frame before's
    /// picture there when it drew the same source, else the one the
    /// launcher holds of `source` at that box, else on its way. A path the
    /// frame before did not draw has no box yet; the frame that draws it
    /// asks for the decode, and `Launcher::view_frame` redraws when the
    /// launcher holds it already.
    pub(crate) fn get(&self, path: &str, source: &ImageSource) -> Picture {
        let Some(drawn) = self.drawn.get(path) else {
            return Picture::Loading;
        };
        match self.shown.get(&handed_out(drawn, source)) {
            Some(ShownImage::Ready(picture)) => Picture::Ready(Arc::clone(picture)),
            Some(ShownImage::Failed) => Picture::Failed,
            None => Picture::Loading,
        }
    }
}

/// The pictures a frame drew, by path, from its requests. A path drawn
/// more than once in a frame keeps its last box.
pub(crate) fn drawn_by_path(
    requests: &[(SharedString, ImageRequest)],
) -> HashMap<SharedString, ImageRequest> {
    requests.iter().cloned().collect()
}

/// What [`FramePictures::get`] asks the launcher for when the frame before
/// drew `drawn` at the path and the new tree shows `source` there: the
/// decode of `source` for the same box.
fn handed_out(drawn: &ImageRequest, source: &ImageSource) -> ImageRequest {
    ImageRequest {
        source: source.clone(),
        ..drawn.clone()
    }
}

/// The pictures a frame that drew `now` drew on its way although the
/// launcher holds them, decoded or failed, for the boxes the frame gave
/// them: at a path the frame before did not draw, or where what the frame
/// before tells ([`FramePictures`]) found nothing held. Nothing else
/// redraws for a decode that is not coming.
pub(crate) fn drawn_late(
    before: &HashMap<SharedString, ImageRequest>,
    now: &HashMap<SharedString, ImageRequest>,
    holds: impl Fn(&ImageRequest) -> bool,
) -> Vec<(SharedString, ImageRequest)> {
    now.iter()
        .filter(|(path, request)| {
            let drawn = before
                .get(*path)
                .is_some_and(|drawn| holds(&handed_out(drawn, &request.source)));
            !drawn && holds(request)
        })
        .map(|(path, request)| (path.clone(), request.clone()))
        .collect()
}

/// Every picture icon of `tree` with the side it is drawn at, in points,
/// for the launcher to look up and load. A tree's walk, so the launcher
/// keeps the result for as long as it shows the tree.
pub(crate) fn tree_icons<A>(tree: &Primitive<A>) -> Vec<(Icon, f32)> {
    let mut icons = Vec::new();
    tree.walk(&mut |node| {
        if let Primitive::Icon(props) = node
            && props.icon.is_picture()
        {
            icons.push((
                props.icon.clone(),
                torchsnap_ui::primitive::style::icon_side(props.size),
            ));
        }
    });
    icons
}

/// The picture icons a frame can draw: each the host let through, at each
/// size the tree draws it, in device pixels, decoded or failed.
#[derive(Default)]
pub(crate) struct IconPictures {
    /// What the launcher draws for each icon of the tree.
    pub(crate) entries: Arc<HashMap<Icon, EntryIcon>>,
    pub(crate) pictures: HashMap<(EntryIcon, u32), Picture>,
    pub(crate) scale: f32,
}

impl IconPictures {
    /// The picture of `icon` at `side` points: on its way until the icon
    /// cache has decoded it or given up, and failed for an icon the host
    /// did not let through, which never loads.
    pub(crate) fn get(&self, icon: &Icon, side: f32) -> Picture {
        let Some(entry) = self.entries.get(icon) else {
            return Picture::Failed;
        };
        let pixels = (side * self.scale).round() as u32;
        self.pictures
            .get(&(entry.clone(), pixels))
            .cloned()
            .unwrap_or(Picture::Loading)
    }
}

// =========================================================
// A view's owner
// =========================================================

/// What the owner of a view's frame knows of the selection. The maps are
/// the keyboard's, shared with it until a selection moves.
#[derive(Default)]
pub(crate) struct Selection {
    /// The selected members of every group, by path.
    pub(crate) members: Rc<HashSet<SharedString>>,
    /// The selected member of the stop that has the keyboard focus.
    pub(crate) focused: Option<SharedString>,
    /// The selected row of every list and grid, by the collection's path.
    pub(crate) rows: Rc<HashMap<SharedString, u32>>,
    /// The reveal generation of every tabgroup, list and grid, by the
    /// stop's path.
    pub(crate) reveals: Rc<HashMap<SharedString, u64>>,
    /// Whether the tree shows an overlay.
    pub(crate) overlay: bool,
}

/// The UI tree path of the node the renderer names `renderer_path`: the
/// renderer's path without the `root` segment of its tree (`view:7/#0/rows/r1`
/// gives `/#0/rows/r1`). The tree's tables (actionables, markdown,
/// overlays) look nodes up by it. A path that is one already stays as it is.
pub(crate) fn ui_tree_path<'p>(root: &str, renderer_path: &'p str) -> &'p str {
    renderer_path.strip_prefix(root).unwrap_or(renderer_path)
}

/// What a window does with what the user did to a view's tree. Each call
/// names the session and the tree version the frame drew, so a window that
/// has moved on to another tree or session drops it.
///
/// `activate` and `point` get the renderer's path of the node, which the
/// window's keyboard state knows. `dismiss_overlay` and `open_link` get its
/// [`ui_tree_path`], which the host knows.
pub(crate) trait ViewHandler {
    /// The user ran the action in `slot` of the actionable at `path`.
    fn activate(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        slot: Slot,
        window: &mut Window,
        cx: &mut App,
    );

    /// The user closed the overlay at `path` with Escape.
    fn dismiss_overlay(&self, session: SessionId, version: u64, path: &str, cx: &mut App);

    /// The user opened link `index` of the markdown at `path`.
    fn open_link(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        index: usize,
        window: &mut Window,
        cx: &mut App,
    );

    /// The pointer moved over the node at `path`.
    fn point(
        &self,
        session: SessionId,
        path: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    );
}

/// The owner of a view's tree for one frame.
pub(crate) struct ViewOwner {
    pub(crate) handler: Rc<dyn ViewHandler>,
    pub(crate) session: SessionId,
    /// The version of the tree drawn, which a click runs on.
    pub(crate) version: u64,
    pub(crate) tree: Arc<ViewTree>,
    pub(crate) root: SharedString,
    pub(crate) selection: Selection,
    pub(crate) images: FramePictures,
    pub(crate) icons: IconPictures,
    pub(crate) time_source: Arc<dyn TimeSource>,
    /// The card around the view, which an overlay of the view darkens
    /// whole, as the launcher's own confirmation does. `None` until a frame
    /// has drawn the card.
    pub(crate) card: Option<ModalArea>,
    /// When the bars of the view's lists, grids and scrolling `div`s show.
    /// The launcher shows them on hover only, the settings pages follow the
    /// system.
    pub(crate) scrollbars: ScrollbarVisibility,
}

impl TreeOwner<String> for ViewOwner {
    fn run(&self, path: &str, slot: Slot, _: &Action<String>, window: &mut Window, cx: &mut App) {
        // The host runs what its table holds for the path; the tree's own
        // command is the gadget's word only.
        self.handler
            .activate(self.session, self.version, path, slot, window, cx);
    }

    fn dismiss(&self, path: &str, _: &String, _: &mut Window, cx: &mut App) {
        self.handler.dismiss_overlay(
            self.session,
            self.version,
            ui_tree_path(&self.root, path),
            cx,
        );
    }

    fn actionable_state(&self, path: &str) -> ActionableState {
        ActionableState {
            selected: self.selection.members.contains(path),
            focused: self.selection.focused.as_deref() == Some(path),
        }
    }

    fn selected_index(&self, path: &str) -> Option<u32> {
        self.selection.rows.get(path).copied()
    }

    fn reveal(&self, stop_path: &str) -> u64 {
        self.selection.reveals.get(stop_path).copied().unwrap_or(0)
    }

    fn overlay_shows(&self) -> bool {
        self.selection.overlay
    }

    fn scrollbars(&self) -> ScrollbarVisibility {
        self.scrollbars
    }

    fn image(&self, path: &str, source: &ImageSource) -> Picture {
        self.images.get(path, source)
    }

    fn icon_image(&self, icon: &Icon, side: f32) -> Picture {
        self.icons.get(icon, side)
    }

    fn document(&self, path: &str, _: &Block) -> Option<Arc<Document>> {
        self.tree
            .markdown
            .get(ui_tree_path(&self.root, path))
            .cloned()
    }

    fn open_link(&self, path: &str, index: usize, _: &str, window: &mut Window, cx: &mut App) {
        self.handler.open_link(
            self.session,
            self.version,
            ui_tree_path(&self.root, path),
            index,
            window,
            cx,
        );
    }

    fn pointed(&self, path: &str, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
        self.handler.point(self.session, path, position, window, cx);
    }

    fn now(&self) -> Now {
        self.time_source.now()
    }

    fn modal_area(&self) -> Option<ModalArea> {
        self.card
    }
}

#[cfg(test)]
#[path = "owner_tests.rs"]
mod tests;
