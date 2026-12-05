// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The owners the renderer draws a gadget's trees for: a view's, which
//! sends what the user does to the launcher, and a search's inline view's,
//! which only shows.
//!
//! An owner is built anew for each frame from what the launcher holds:
//! the tree and its version, the selection, the decoded pictures and the
//! icons. The renderer names every node by a prefix and the host's path:
//! a view's root, or for an inline view the root and the card around the
//! content. The owner strips the prefix before it asks the host's tables.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{App, Pixels, Point, SharedString, WeakEntity, Window};
use torchsnap_markdown::Document;
use torchsnap_ui::controls::time_label::{Now, TimeSource};
use torchsnap_ui::primitive::report::FrameReport;
use torchsnap_ui::primitive::{ActionableState, ModalArea, Picture, TreeOwner};
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::text::Block;
use torchsnap_ui_kit::{Action, Icon, Primitive, Slot};

use super::Launcher;
use super::content_images::{ImageRequest, ShownImage};
use crate::ports::launcher::{EntryIcon, ViewTree};

// =========================================================
// Pictures and icons
// =========================================================

/// The pictures the last frame of a tree drew, by path, as the image
/// decoder asks for them: the box of each in device pixels.
pub(super) fn image_requests(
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
pub(super) struct FramePictures {
    /// What the frame before drew at each path.
    drawn: HashMap<SharedString, ImageRequest>,
    /// The decoded and the failed pictures the launcher holds for it.
    shown: Arc<HashMap<ImageRequest, ShownImage>>,
}

impl FramePictures {
    pub(super) fn new(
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
    pub(super) fn get(&self, path: &str, source: &ImageSource) -> Picture {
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
pub(super) fn drawn_by_path(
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
pub(super) fn drawn_late(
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

/// The pictures a tree's frames drew late ([`drawn_late`]) and redrew for.
/// Each redraws once for as long as the tree shows: a box that changes
/// with what it shows, such as a picture whose decode lays out taller than
/// its placeholder, would otherwise redraw for ever.
#[derive(Default)]
pub(super) struct LateRedraws(HashSet<(SharedString, ImageRequest)>);

impl LateRedraws {
    /// Whether a frame that drew `late` redraws: one of them has not been
    /// redrawn for yet.
    pub(super) fn redraw(&mut self, late: Vec<(SharedString, ImageRequest)>) -> bool {
        // Every picture is noted, so none of them redraws again later.
        let mut redraw = false;
        for picture in late {
            redraw |= self.0.insert(picture);
        }
        redraw
    }

    /// A new tree shows: its pictures may redraw again.
    pub(super) fn forget(&mut self) {
        self.0.clear();
    }
}

/// Every picture icon of `tree` with the side it is drawn at, in points,
/// for the launcher to look up and load. A tree's walk, so the launcher
/// keeps the result for as long as it shows the tree.
pub(super) fn tree_icons<A>(tree: &Primitive<A>) -> Vec<(Icon, f32)> {
    let mut icons = Vec::new();
    tree.walk(&mut |node| {
        if let Primitive::Icon(props) = node
            && matches!(
                props.icon,
                Icon::AssetIcon(_) | Icon::DataUrl(_) | Icon::AppIcon(_)
            )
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
pub(super) struct IconPictures {
    /// What the launcher draws for each icon of the tree.
    pub(super) entries: HashMap<Icon, EntryIcon>,
    pub(super) pictures: HashMap<(EntryIcon, u32), Picture>,
    pub(super) scale: f32,
}

impl IconPictures {
    /// The picture of `icon` at `side` points: on its way until the icon
    /// cache has decoded it or given up, and failed for an icon the host
    /// did not let through, which never loads.
    pub(super) fn get(&self, icon: &Icon, side: f32) -> Picture {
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

/// What the owner of a view's frame knows of the selection.
#[derive(Default)]
pub(super) struct Selection {
    /// The selected members of every group, by path.
    pub(super) members: HashSet<SharedString>,
    /// The selected member of the stop that has the keyboard focus.
    pub(super) focused: Option<SharedString>,
    /// The selected row of every list and grid, by the collection's path.
    pub(super) rows: HashMap<SharedString, u32>,
    /// The reveal generation of every tabgroup, list and grid, by the
    /// stop's path.
    pub(super) reveals: HashMap<SharedString, u64>,
}

/// The owner of a view's tree for one frame.
pub(super) struct ViewOwner {
    pub(super) launcher: WeakEntity<Launcher>,
    pub(super) session: u64,
    /// The version of the tree drawn, which a click runs on.
    pub(super) version: u64,
    pub(super) tree: Arc<ViewTree>,
    pub(super) root: SharedString,
    pub(super) selection: Selection,
    pub(super) images: FramePictures,
    pub(super) icons: IconPictures,
    pub(super) time_source: Arc<dyn TimeSource>,
    /// The card around the view, which an overlay of the view darkens
    /// whole, as the launcher's own confirmation does. `None` until a frame
    /// has drawn the card.
    pub(super) card: Option<ModalArea>,
}

impl ViewOwner {
    fn host_path<'p>(&self, path: &'p str) -> &'p str {
        path.strip_prefix(self.root.as_ref()).unwrap_or(path)
    }
}

impl TreeOwner<String> for ViewOwner {
    fn run(&self, path: &str, slot: Slot, _: &Action<String>, window: &mut Window, cx: &mut App) {
        // The host runs what its table holds for the path; the tree's own
        // command is the gadget's word only.
        // A slot a later model crate adds runs nothing here.
        let Ok(slot) = crate::ports::launcher::ActionSlot::try_from(slot) else {
            return;
        };
        let (session, version, path) = (self.session, self.version, path.to_owned());
        torchsnap_ui::released::ignore_released(self.launcher.update(cx, |this, cx| {
            this.click_view_actionable(session, version, &path, slot, window, cx);
        }));
    }

    fn dismiss(&self, path: &str, _: &String, _: &mut Window, cx: &mut App) {
        let (session, version, path) =
            (self.session, self.version, self.host_path(path).to_owned());
        torchsnap_ui::released::ignore_released(self.launcher.update(cx, |this, cx| {
            this.dismiss_view_overlay(session, version, &path, cx);
        }));
    }

    fn actionable_state(&self, path: &str) -> ActionableState {
        ActionableState {
            selected: self.selection.members.contains(path),
            focused: self.selection.focused.as_deref() == Some(path),
            disabled: false,
        }
    }

    fn selected_index(&self, path: &str) -> Option<u32> {
        self.selection.rows.get(path).copied()
    }

    fn reveal(&self, stop_path: &str) -> u64 {
        self.selection.reveals.get(stop_path).copied().unwrap_or(0)
    }

    fn image(&self, path: &str, source: &ImageSource) -> Picture {
        self.images.get(path, source)
    }

    fn icon_image(&self, icon: &Icon, side: f32) -> Picture {
        self.icons.get(icon, side)
    }

    fn document(&self, path: &str, _: &Block) -> Option<Arc<Document>> {
        self.tree.markdown.get(self.host_path(path)).cloned()
    }

    fn open_link(&self, path: &str, index: usize, _: &str, window: &mut Window, cx: &mut App) {
        let (session, version, path) =
            (self.session, self.version, self.host_path(path).to_owned());
        torchsnap_ui::released::ignore_released(self.launcher.update(cx, |this, cx| {
            this.open_view_link(session, version, &path, index, Some(window), cx);
        }));
    }

    fn pointed(&self, path: &str, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let (session, path) = (self.session, path.to_owned());
        torchsnap_ui::released::ignore_released(self.launcher.update(cx, |this, cx| {
            this.point_view(session, &path, position, Some(window), cx);
        }));
    }

    fn now(&self) -> Now {
        self.time_source.now()
    }

    fn modal_area(&self) -> Option<ModalArea> {
        self.card
    }
}

// =========================================================
// An inline view's owner
// =========================================================

/// The owner of a search's inline view: it shows, and runs nothing. Its
/// actions run as the frame's, from the launcher's keys and clicks.
pub(super) struct InlineOwner {
    /// The host's parse of the content's markdown, by the host's path.
    pub(super) markdown: HashMap<String, Arc<Document>>,
    pub(super) images: FramePictures,
    pub(super) icons: IconPictures,
    /// What the renderer's path of a content node has before the host's
    /// path of it (`inline_view::content_prefix`).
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
        let host = path
            .strip_prefix(self.content_prefix.as_ref())
            .unwrap_or(path);
        self.markdown.get(host).cloned()
    }

    // A search has no session that could open a link; the host's documents
    // keep each link's text without a target.
    fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}

    fn pointed(&self, _: &str, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

    fn now(&self) -> Now {
        self.time_source.now()
    }
}

#[cfg(test)]
#[path = "view_owner_tests.rs"]
mod tests;
