// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The GPUI renderer of the layout primitives: it draws a tree of
//! `torchsnap_ui_kit::Primitive`, with the look taken from the theme.
//!
//! The renderer walks the tree from its root down. A [`Context`] goes
//! along: the node's path, which names its element and its state, and the
//! state of the nearest actionable above it, which a look in a state
//! depends on. Each primitive has a module with one `render` function;
//! [`draw`] picks it, generated from the kit's list of primitives, so a
//! primitive the renderer does not draw fails to compile.
//!
//! What only the owner of the tree knows comes from a [`TreeOwner`]:
//! running a command, which actionables and rows are selected, the pixels
//! of an image, the parsed markdown, the time. What the owner needs to
//! know about the layout and the focus goes back to it in a
//! [`report::FrameReport`], which [`TreeElement::on_frame`] tells it is
//! complete.

mod actionable;
mod animate;
mod collection;
mod div;
mod icon;
mod image;
pub mod keyboard;
mod look;
mod markdown;
mod overlay;
pub mod report;
pub mod stops;
pub mod style;
mod tabgroup;
mod text;
mod time;
mod virtual_grid;
mod virtual_list;

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, ElementId, Entity, FocusHandle, IntoElement, ParentElement, Pixels,
    Point, RenderImage, RenderOnce, ScrollHandle, SharedString, Styled, Window, div,
};
use torchsnap_markdown::Document;
use torchsnap_ui_kit::primitives::*;
use torchsnap_ui_kit::text::Block;
use torchsnap_ui_kit::{Action, Icon, Primitive, Slot, path};

use self::report::FrameReport;
use crate::controls::time_label::Now;

// =========================================================
// The owner's side
// =========================================================

/// The state of an actionable that its owner decides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActionableState {
    pub selected: bool,
    pub focused: bool,
    pub disabled: bool,
}

/// What the owner of a tree provides to its primitives. A primitive names
/// itself to the owner by its path, the one [`stops`] gives it too, since a
/// key is unique only among its siblings.
pub trait TreeOwner<A> {
    /// The user ran the action in `slot` of the actionable at `path`, such
    /// as its primary action with a click. `action` is that action in the
    /// tree drawn; an owner that does not trust the tree, such as one
    /// drawing a tree another process sent, runs what it holds for `path`
    /// and `slot` instead.
    fn run(&self, path: &str, slot: Slot, action: &Action<A>, window: &mut Window, cx: &mut App);

    /// The user closed the overlay at `path` without one of its actions;
    /// `command` is its dismiss command in the tree drawn.
    fn dismiss(&self, path: &str, command: &A, window: &mut Window, cx: &mut App);

    /// The state of the actionable at `path`.
    fn actionable_state(&self, path: &str) -> ActionableState;

    /// The index of the selected row or cell of the list or grid at
    /// `path`, in the whole collection. The collection draws that item
    /// selected, and scrolls it into view in its first frame and whenever
    /// [`TreeOwner::reveal`] changes.
    fn selected_index(&self, path: &str) -> Option<u32>;

    /// The reveal generation of the list, grid or tabgroup at `stop_path`:
    /// a number that changes each time the selection in it moved by key,
    /// such as an arrow, a page key, a `select` effect or a new query. The
    /// stop scrolls its selection into view when the number changes, and
    /// leaves the scroll offset alone when the selection moved otherwise,
    /// such as under the pointer. An owner whose selections never move by
    /// key keeps the default.
    fn reveal(&self, _stop_path: &str) -> u64 {
        0
    }

    /// The picture of the image at `path`. The owner learns the box each
    /// image is drawn in from [`report::FrameReport::images`], so it can
    /// decode for that size.
    fn image(&self, path: &str, source: &ImageSource) -> Picture;

    /// The picture of an icon that is a picture rather than a Heroicon or
    /// an emoji, drawn `side` points square.
    fn icon_image(&self, icon: &Icon, side: f32) -> Picture;

    /// The parsed document of the markdown at `path`, whose source in the
    /// tree drawn is `source`. `None` draws nothing. An owner that parses
    /// the source itself returns that; one whose document comes parsed
    /// with the tree returns it, so its links are numbered as it numbers
    /// them.
    fn document(&self, path: &str, source: &Block) -> Option<Arc<Document>>;

    /// Opens link `index`, in reading order, of the markdown at `path`,
    /// whose target in the tree drawn is `url`.
    fn open_link(&self, path: &str, index: usize, url: &str, window: &mut Window, cx: &mut App);

    /// The pointer moved over the actionable at `path`, to `position` in
    /// window coordinates. An owner that selects a group's member under
    /// the pointer does it here.
    fn pointed(&self, path: &str, position: Point<Pixels>, window: &mut Window, cx: &mut App);

    /// The present, for a `time`.
    fn now(&self) -> Now;

    /// The window area a modal overlay of this tree darkens and centres its
    /// dialog in, such as the whole card around the view. `None` keeps it
    /// to the node the overlay sits in.
    fn modal_area(&self) -> Option<ModalArea> {
        None
    }
}

/// Where the pixels of an `image` or of a picture icon are, as the owner
/// knows it.
#[derive(Clone)]
pub enum Picture {
    /// Decoded, drawn in the node's box.
    Ready(Arc<RenderImage>),
    /// On its way: the box shows a placeholder that pulses, after the
    /// loading wait every placeholder keeps.
    Loading,
    /// It does not come, such as a picture whose bytes do not decode or
    /// that the owner has none of: the placeholder stays, still, with the
    /// `photo` glyph in a box of 48 points or more each way.
    Failed,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(_) => f.write_str("Ready"),
            Self::Loading => f.write_str("Loading"),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

/// An area of the window a modal overlay covers, in window coordinates,
/// with the corner radius of what it covers, so the scrim's corners follow
/// a rounded card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModalArea {
    pub bounds: Bounds<Pixels>,
    pub corner_radius: Pixels,
}

/// The debug selector of an overlay's scrim, for tests that look up the
/// area it covers.
pub const OVERLAY_SCRIM_SELECTOR: &str = "overlay-scrim";

/// The debug selector of an overlay's dialog frame, for tests that look up
/// where the dialog sits.
pub const OVERLAY_DIALOG_SELECTOR: &str = "overlay-dialog";

/// What runs once a frame of the tree is laid out.
type OnFrame = Rc<dyn Fn(&mut Window, &mut App)>;

/// A tree drawn for its owner, as an element to put into a window.
#[derive(IntoElement)]
pub struct TreeElement<A: Clone + 'static> {
    tree: Rc<Primitive<A>>,
    owner: Rc<dyn TreeOwner<A>>,
    /// The first segment of every path in the tree, so two trees in one
    /// window keep their state apart.
    root: SharedString,
    report: Option<FrameReport>,
    on_frame: Option<OnFrame>,
    /// Whether the tree's stops take focus handles; see
    /// [`TreeElement::no_stops`].
    stops: bool,
}

impl<A: Clone + 'static> TreeElement<A> {
    pub fn new(
        root: impl Into<SharedString>,
        tree: Rc<Primitive<A>>,
        owner: Rc<dyn TreeOwner<A>>,
    ) -> Self {
        Self {
            tree,
            owner,
            root: root.into(),
            report: None,
            on_frame: None,
            stops: true,
        }
    }

    /// Draws the tree without tab stops: no element in it takes a focus
    /// handle, so neither Tab nor a click moves the focus into it. For a
    /// tree whose selection and keys its owner keeps elsewhere, such as a
    /// result row of a list while the focus stays in the search field.
    #[must_use]
    pub fn no_stops(mut self) -> Self {
        self.stops = false;
        self
    }

    /// Fills `report` with the layout of every frame drawn.
    #[must_use]
    pub fn report_to(mut self, report: FrameReport) -> Self {
        self.report = Some(report);
        self
    }

    /// Runs `on_frame` once every element of the tree is laid out in a
    /// frame, when the report holds the whole frame.
    ///
    /// The tree then stands in a column that fills the place given to the
    /// element, so the root primitive sizes itself against that place as
    /// it would without the column.
    #[must_use]
    pub fn on_frame(mut self, on_frame: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_frame = Some(Rc::new(on_frame));
        self
    }
}

impl<A: Clone + 'static> RenderOnce for TreeElement<A> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The root node takes a segment like every other node, so its key
        // is part of every path below it, as in the host's paths: a new
        // root key starts the whole tree's state over.
        if let Some(report) = &self.report {
            report.start_frame();
        }
        let context =
            Context::root(self.root, self.report, self.stops).child(path::key_of(&self.tree), 0);
        let tree = draw(&self.tree, &context, &self.owner, window, cx);
        match self.on_frame {
            None => tree,
            // Children prepaint before their parent's hook runs, so every
            // element of the tree has reported by then.
            Some(on_frame) => div()
                .size_full()
                .flex()
                .flex_col()
                .on_children_prepainted(move |_, window, cx| on_frame(window, cx))
                .child(tree)
                .into_any_element(),
        }
    }
}

// =========================================================
// The context a primitive is drawn in
// =========================================================

/// What a primitive is drawn in: its place in the tree and the state of
/// the nearest actionable above it.
#[derive(Debug, Clone)]
pub struct Context {
    /// The node's path: the keys of its keyed ancestors and its own, the
    /// position for a node without one. Names its element, and the state
    /// GPUI keeps for it from frame to frame.
    path: SharedString,
    /// The GPUI group of the nearest actionable, which its hover and
    /// pressed looks key on: GPUI tracks the pointer, so they are no flag
    /// here.
    group: Option<SharedString>,
    state: ActionableState,
    /// Set inside an `animate` that spins: the icon below turns, keyed by
    /// the animation's id. GPUI rotates only SVG, so the icon applies it,
    /// not the `animate`.
    spin: Option<ElementId>,
    /// Set on the item of a list or grid that the owner selected by
    /// index: the actionable that is the item draws as selected.
    selected_item: bool,
    /// Set inside a tabgroup: the group's element is the tab stop of its
    /// members, so an actionable takes a focus handle of its own only
    /// outside one.
    in_tabgroup: bool,
    /// Set below an actionable and in the items of a list or grid, the
    /// leaves of the kit's stop walk (`torchsnap_ui_kit::stops`): nothing
    /// there is a tab stop, so no element takes a focus handle and a
    /// markdown link is clicked, not tabbed to.
    leaf: bool,
    /// Set on the item of a list or grid, whose frame has the row's or the
    /// cell's size: an actionable that is the item fills it, so a child
    /// sized by a share of its parent takes a share of the cell.
    fills_cell: bool,
    /// The focus handle of the tabgroup this node is the child of. The
    /// node's element tracks it, so the group is a tab stop without an
    /// element of its own that would change the layout.
    stop_focus: Option<FocusHandle>,
    /// Whether a stop of the tree takes a focus handle, false in a tree
    /// drawn with [`TreeElement::no_stops`].
    stops: bool,
    /// The scroll handle of the nearest scrolling `div` above the node,
    /// which a tabgroup's selected member scrolls into view.
    scroller: Option<ScrollHandle>,
    /// Set inside a tabgroup: when its selection is to scroll into view.
    reveal: Option<Reveal>,
    report: Option<FrameReport>,
}

/// A tabgroup's reveal generation ([`TreeOwner::reveal`]) and the one its
/// selected member last scrolled into view on. They differ once the
/// selection moved by key, until the member is in view.
#[derive(Debug, Clone)]
struct Reveal {
    generation: u64,
    shown: Entity<u64>,
}

impl Context {
    fn root(root: SharedString, report: Option<FrameReport>, stops: bool) -> Self {
        Self {
            path: root,
            group: None,
            state: ActionableState::default(),
            spin: None,
            selected_item: false,
            in_tabgroup: false,
            leaf: false,
            fills_cell: false,
            stop_focus: None,
            stops,
            scroller: None,
            reveal: None,
            report,
        }
    }

    /// The context of the child at `position`, keyed `key` or not.
    fn child(&self, key: Option<&str>, position: usize) -> Self {
        Self {
            path: path::child(&self.path, key, position).into(),
            stop_focus: None,
            fills_cell: false,
            ..self.clone()
        }
    }

    /// A focus handle kept for this node from frame to frame, under its
    /// path, that Tab stops at, and none in a tree drawn without stops or
    /// in a leaf. The handle goes to the frame report, so the owner can
    /// move the focus to the stop.
    fn stop_handle(&self, window: &mut Window, cx: &mut App) -> Option<FocusHandle> {
        if !self.takes_stops() {
            return None;
        }
        let handle = window
            .use_keyed_state(self.part("focus"), cx, |_, cx| {
                cx.focus_handle().tab_stop(true)
            })
            .read(cx)
            .clone();
        if let Some(report) = &self.report {
            report.stop_drawn(self.path.clone(), handle.clone());
        }
        Some(handle)
    }

    /// Whether a stop here takes a focus handle: not in a tree drawn
    /// without stops, nor in a leaf.
    fn takes_stops(&self) -> bool {
        self.stops && !self.leaf
    }

    /// The element id of the node, from its path.
    fn id(&self) -> ElementId {
        ElementId::Name(self.path.clone())
    }

    /// The id of a part of the node, such as the label of a relative time.
    fn part(&self, part: &'static str) -> ElementId {
        ElementId::Name(format!("{}:{part}", self.path).into())
    }
}

// =========================================================
// Drawing
// =========================================================

macro_rules! dispatch {
    ($( $name:ident => $variant:ident, $shape:ident: $props:ty; )*) => {
        /// Draws `primitive` in `context`.
        pub(crate) fn draw<A: Clone + 'static>(
            primitive: &Primitive<A>,
            context: &Context,
            owner: &Rc<dyn TreeOwner<A>>,
            window: &mut Window,
            cx: &mut App,
        ) -> AnyElement {
            match primitive {
                $( Primitive::$variant(props) => $name::render(props, context, owner, window, cx), )*
            }
        }
    };
}

torchsnap_ui_kit::primitive_list!(dispatch);

/// Draws `children`, each in its own context below `context`.
fn children<A: Clone + 'static>(
    children: &[Primitive<A>],
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    children
        .iter()
        .enumerate()
        .map(|(position, child)| {
            let context = context.child(path::key_of(child), position);
            draw(child, &context, owner, window, cx)
        })
        .collect()
}

/// Draws the one primitive a primitive holds, as its first child. A
/// tabgroup's focus handle passes on to it, so a primitive that draws as
/// its child, such as an `animate`, leaves the tab stop to the element
/// below.
fn only_child<A: Clone + 'static>(
    child: &Primitive<A>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut inner = context.child(path::key_of(child), 0);
    inner.stop_focus = context.stop_focus.clone();
    draw(child, &inner, owner, window, cx)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
