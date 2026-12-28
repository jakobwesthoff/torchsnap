// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The GPUI renderer of the layout primitives: it draws a tree of
//! `torchsnap_ui_kit::Primitive`, with the look taken from the theme.
//!
//! The renderer walks the tree from its root down. A [`Context`] goes
//! along: the node's path, which names its element, its key path, which
//! names the state of a scrolling `div`, a list, a grid or a tabgroup,
//! the parent's grid tracks, which a child's grid placement goes by, the
//! state of the nearest actionable above it, which a look in a state
//! depends on, and the corners of a rounded `div` the node stands in, which
//! the node rounds its own to (see `corners`). Each primitive has a module
//! with one `render` function; [`draw`] picks it, generated from the kit's
//! list of primitives, so a primitive the renderer does not draw fails to
//! compile.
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
mod corners;
mod div;
mod icon;
mod image;
mod inert;
pub mod keyboard;
mod lines;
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
use torchsnap_ui_kit::tokens::Tracks;
use torchsnap_ui_kit::{Action, Icon, Primitive, Slot, path};

use self::report::FrameReport;
use crate::scroll::ScrollbarVisibility;
use crate::text::time_format::Now;

// =========================================================
// The owner's side
// =========================================================

/// The state of an actionable that its owner decides. Whether it is
/// disabled is not the owner's to say: the tree does, by the actionable's
/// own `disabled` flag.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActionableState {
    pub selected: bool,
    pub focused: bool,
}

/// The state an element is drawn in: what the owner decided and whether
/// the actionable above is disabled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct DrawnState {
    selected: bool,
    focused: bool,
    disabled: bool,
}

/// What the owner of a tree provides to its primitives. A primitive names
/// itself to the owner by its path, the one [`stops`] gives it too, since a
/// key is unique only among its siblings.
///
/// An owner has to answer for [`TreeOwner::actionable_state`] and
/// [`TreeOwner::now`]. Every other method has a default that does nothing,
/// so an owner of a tree that only shows overrides what it serves. The
/// two without a default decide what a test would otherwise take from the
/// machine: a state, and the system clock.
pub trait TreeOwner<A> {
    /// The user ran the action in `slot` of the actionable at `path`, such
    /// as its primary action with a click. `action` is that action in the
    /// tree drawn; an owner that does not trust the tree, such as one
    /// drawing a tree another process sent, runs what it holds for `path`
    /// and `slot` instead. Runs nothing by default.
    fn run(
        &self,
        _path: &str,
        _slot: Slot,
        _action: &Action<A>,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    /// The user closed the overlay at `path` without one of its actions;
    /// `command` is its dismiss command in the tree drawn. Does nothing by
    /// default.
    fn dismiss(&self, _path: &str, _command: &A, _window: &mut Window, _cx: &mut App) {}

    /// The state of the actionable at `path`.
    fn actionable_state(&self, path: &str) -> ActionableState;

    /// The index of the selected row or cell of the list or grid at
    /// `path`, in the whole collection. The collection draws that item
    /// selected, and scrolls it into view in its first frame and whenever
    /// [`TreeOwner::reveal`] changes. `None`, nothing selected, by default.
    fn selected_index(&self, _path: &str) -> Option<u32> {
        None
    }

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
    /// decode for that size. Every picture stays away by default.
    fn image(&self, _path: &str, _source: &ImageSource) -> Picture {
        Picture::Failed
    }

    /// The picture of an icon that is a picture rather than a Heroicon or
    /// an emoji, drawn `side` points square. Stays away by default.
    fn icon_image(&self, _icon: &Icon, _side: f32) -> Picture {
        Picture::Failed
    }

    /// The SVG file of an icon that is a template icon: one colour, drawn
    /// as a mask in the icon's colour like a Heroicon, such as a
    /// freedesktop `-symbolic` icon. Asked before
    /// [`icon_image`](Self::icon_image); no icon is one by default.
    fn template_icon(&self, _icon: &Icon) -> Option<std::path::PathBuf> {
        None
    }

    /// The parsed document of the markdown at `path`, whose source in the
    /// tree drawn is `source`. `None` draws nothing. An owner that parses
    /// the source itself returns that; one whose document comes parsed
    /// with the tree returns it, so its links are numbered as it numbers
    /// them. `None`, which draws nothing, by default.
    fn document(&self, _path: &str, _source: &Block) -> Option<Arc<Document>> {
        None
    }

    /// Opens link `index`, in reading order, of the markdown at `path`,
    /// whose target in the tree drawn is `url`. Opens nothing by default.
    fn open_link(
        &self,
        _path: &str,
        _index: usize,
        _url: &str,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    /// The pointer moved over the actionable at `path`, to `position` in
    /// window coordinates. An owner that selects a group's member under
    /// the pointer does it here. Does nothing by default.
    fn pointed(&self, _path: &str, _position: Point<Pixels>, _window: &mut Window, _cx: &mut App) {}

    /// The present, for a `time`.
    fn now(&self) -> Now;

    /// The window area a modal overlay of this tree darkens and centres its
    /// dialog in, such as the whole card around the view. `None` keeps it
    /// to the node the overlay sits in.
    fn modal_area(&self) -> Option<ModalArea> {
        None
    }

    /// Whether the tree shows an overlay, as the kit's stop walk finds one
    /// (`torchsnap_ui_kit::stops::Stops::overlay`): the owner that keeps a
    /// keyboard ([`keyboard::Keyboard::overlay_shows`]) knows it from its
    /// walk. While one shows, the stops outside it take no focus handle, so
    /// Tab stays with the overlay's. `false`, no overlay, by default: a tree
    /// drawn without a keyboard shows only.
    fn overlay_shows(&self) -> bool {
        false
    }

    /// Whether the owner moves Tab and Shift+Tab itself while an overlay
    /// of this tree shows, such as the host's confirmation, which selects
    /// one of two buttons as data. When it does not, the overlay's dialog
    /// keeps both keys inside its own stops.
    fn moves_tab_itself(&self) -> bool {
        false
    }

    /// When the bars of the tree's lists, grids and scrolling `div`s
    /// show, which every one of them takes. A `div` with overflow `scroll`
    /// keeps its bar always shown. Follows the system by default.
    fn scrollbars(&self) -> ScrollbarVisibility {
        ScrollbarVisibility::FollowSystem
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

/// The key context of a view's stop that takes Return or the arrows itself:
/// a markdown link and a scrolling `div`. The element that holds the focus
/// carries it, so it is on the key path exactly while that stop has the
/// focus, and a binding that must leave those keys alone requires its
/// absence.
pub const CONTENT_FOCUS: &str = "content_focus";

/// The key context a scrolling `div` of a view carries beside
/// [`CONTENT_FOCUS`] while it has the focus; the arrows and the page keys
/// scroll it then.
pub const SCROLLER_FOCUS: &str = "scroller_focus";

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
    /// Shared with the owner, so a frame draws the tree it holds without
    /// copying it.
    tree: Arc<Primitive<A>>,
    owner: OwnerOfTree<A>,
    /// The first segment of every path in the tree, so two trees in one
    /// window keep their state apart.
    root: SharedString,
    report: Option<FrameReport>,
    on_frame: Option<OnFrame>,
    /// Whether the tree's stops take focus handles; see
    /// [`TreeElement::no_stops`].
    stops: bool,
    /// The corners of the box the tree stands in; see
    /// [`TreeElement::in_corners`].
    corners: gpui::Corners<Pixels>,
}

/// Who answers for a [`TreeElement`]: the owner it was given, or the inert
/// one, which needs the window to find its state and so is made when the
/// tree is drawn.
enum OwnerOfTree<A> {
    Given(Rc<dyn TreeOwner<A>>),
    Inert,
}

impl<A: Clone + 'static> TreeElement<A> {
    pub fn new(
        root: impl Into<SharedString>,
        tree: Arc<Primitive<A>>,
        owner: Rc<dyn TreeOwner<A>>,
    ) -> Self {
        Self::owned_by(root, tree, OwnerOfTree::Given(owner))
    }

    fn owned_by(
        root: impl Into<SharedString>,
        tree: Arc<Primitive<A>>,
        owner: OwnerOfTree<A>,
    ) -> Self {
        Self {
            tree,
            owner,
            root: root.into(),
            report: None,
            on_frame: None,
            stops: true,
            corners: gpui::Corners::default(),
        }
    }

    /// A tree that only shows: nothing in it runs, selects or opens, and
    /// its pictures stay away.
    pub fn inert(root: impl Into<SharedString>, tree: Arc<Primitive<A>>) -> Self {
        Self::owned_by(root, tree, OwnerOfTree::Inert)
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

    /// Draws the tree as standing in the corners of a rounded box the
    /// caller draws, with the inner curve of each corner in `corners`.
    /// The tree's root rounds its fill and its accent bar to them, as the
    /// child of a rounded `div` does (see `corners`). For a host that
    /// draws the box from plain GPUI elements.
    #[must_use]
    pub fn in_corners(mut self, corners: gpui::Corners<Pixels>) -> Self {
        self.corners = corners;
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
        // is part of every path below it, as in the UI tree paths the host
        // keys its tables by: a new root key starts the whole tree's state
        // over.
        if let Some(report) = &self.report {
            report.start_frame();
        }
        let owner = match self.owner {
            OwnerOfTree::Given(owner) => owner,
            // The owner is new in every frame, so what it parsed lives in
            // state GPUI keeps for the tree.
            OwnerOfTree::Inert => {
                let documents = window
                    .use_keyed_state(inert::documents_id(&self.root), cx, |_, _| {
                        inert::DocumentCache::default()
                    })
                    .read(cx)
                    .clone();
                Rc::new(inert::Inert { documents })
            }
        };
        let mut context = Context::root(
            self.root,
            self.report,
            self.stops,
            owner.overlay_shows(),
            owner.scrollbars(),
        )
        .child(path::key_of(&self.tree), 0);
        // `child` starts a node square, so the host's corners go on after it.
        context.corners = self.corners;
        let tree = draw(&self.tree, &context, &owner, window, cx);
        match self.on_frame {
            None => tree,
            // Children prepaint before their parent's hook runs, so every
            // element of the tree has reported by then. The least height of
            // 0 lets the column shrink in a parent column that is shorter
            // than the tree's content, such as one held at its greatest
            // height, so a list or scroll area in the tree scrolls there.
            Some(on_frame) => div()
                .size_full()
                .min_h_0()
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
    /// GPUI keeps for it from frame to frame unless that goes by
    /// `key_path`.
    path: SharedString,
    /// The first segment of every path, the tree's own.
    root: SharedString,
    /// The node's key path: the keys of its keyed ancestors and its own,
    /// without the positions of the unkeyed ones. The state of a scrolling
    /// `div`, a list, a grid and a tabgroup lives under it, so a new tree
    /// that moves unkeyed nodes around one, such as a banner that appears
    /// above, keeps it. The host refuses two of them under one key path.
    /// Two lone actionables may share a key path, so an actionable's focus
    /// stays under `path`.
    key_path: SharedString,
    /// The tracks of the grid `div` the node's element stands in, which its
    /// span and start apply along; `None` in a flex parent or any other
    /// element.
    grid: Option<Tracks>,
    /// Set below an `actionable` or an `animate` whose element took over
    /// the node's sizing in the parent: the node fills that element.
    fills_wrapper: bool,
    /// The GPUI group of the nearest actionable, which its hover and
    /// pressed looks key on: GPUI tracks the pointer, so they are no flag
    /// here.
    group: Option<SharedString>,
    state: DrawnState,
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
    /// The corners of the nearest rounded `div` above that this node
    /// stands in, as the curve its own corners take. GPUI clips with a
    /// rectangle, so only the node knows how to follow the curve. Square
    /// unless the `div` set them in [`children`].
    corners: gpui::Corners<Pixels>,
    /// Whether a stop of the tree takes a focus handle, false in a tree
    /// drawn with [`TreeElement::no_stops`].
    stops: bool,
    /// Set outside the overlay of a tree that shows one: GPUI's Tab walks
    /// every focus handle of the window, so a stop behind the scrim takes
    /// none, and Tab stays with the overlay's stops.
    behind_overlay: bool,
    /// The scroll handle of the nearest scrolling `div` above the node,
    /// which a tabgroup's selected member scrolls into view.
    scroller: Option<ScrollHandle>,
    /// Set inside a tabgroup: when its selection is to scroll into view.
    reveal: Option<Reveal>,
    /// When the bars of the tree's scroll views show, from the owner.
    scrollbars: ScrollbarVisibility,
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
    fn root(
        root: SharedString,
        report: Option<FrameReport>,
        stops: bool,
        behind_overlay: bool,
        scrollbars: ScrollbarVisibility,
    ) -> Self {
        Self {
            path: root.clone(),
            root,
            key_path: SharedString::default(),
            grid: None,
            fills_wrapper: false,
            group: None,
            state: DrawnState::default(),
            spin: None,
            selected_item: false,
            in_tabgroup: false,
            leaf: false,
            fills_cell: false,
            stop_focus: None,
            corners: gpui::Corners::default(),
            stops,
            behind_overlay,
            scroller: None,
            reveal: None,
            scrollbars,
            report,
        }
    }

    /// The context of the child at `position`, keyed `key` or not. The
    /// child stands where the node's element stands, as below a tabgroup;
    /// a primitive that draws an element of its own around its children
    /// sets their `grid` and `fills_wrapper`.
    fn child(&self, key: Option<&str>, position: usize) -> Self {
        Self {
            path: path::child(&self.path, key, position).into(),
            key_path: path::key_path_child(&self.key_path, key).into(),
            stop_focus: None,
            fills_cell: false,
            corners: gpui::Corners::default(),
            ..self.clone()
        }
    }

    /// The context of the children of a `div` laid out by `layout`: they
    /// stand in the `div`'s element, a grid's children along its tracks.
    fn in_div(&self, layout: &Layout) -> Self {
        Self {
            grid: match layout.display {
                torchsnap_ui_kit::tokens::Display::Grid(grid) => Some(grid.tracks),
                torchsnap_ui_kit::tokens::Display::Flex => None,
            },
            fills_wrapper: false,
            ..self.clone()
        }
    }

    /// The context of what a primitive draws inside an element of its own
    /// other than a `div`'s, such as an actionable's child: no grid places
    /// it, and it fills the element when the element took over its sizing.
    fn in_element(&self, fills_wrapper: bool) -> Self {
        Self {
            grid: None,
            fills_wrapper,
            ..self.clone()
        }
    }

    /// A focus handle kept for this node from frame to frame under `id`,
    /// that Tab stops at, and none in a tree drawn without stops, in a leaf
    /// or behind an overlay. The handle goes to the frame report, so the
    /// owner can move the focus to the stop.
    fn stop_handle(&self, id: ElementId, window: &mut Window, cx: &mut App) -> Option<FocusHandle> {
        if !self.takes_stops() {
            return None;
        }
        let handle = window
            .use_keyed_state(id, cx, |_, cx| cx.focus_handle().tab_stop(true))
            .read(cx)
            .clone();
        if let Some(report) = &self.report {
            report.stop_drawn(self.path.clone(), handle.clone());
        }
        Some(handle)
    }

    /// Whether a stop here takes a focus handle: not in a tree drawn
    /// without stops, nor in a leaf, nor behind an overlay.
    fn takes_stops(&self) -> bool {
        self.stops && !self.leaf && !self.behind_overlay
    }

    /// The element id of the node, from its path.
    fn id(&self) -> ElementId {
        ElementId::Name(self.path.clone())
    }

    /// The id of a part of the node, such as the label of a relative time.
    fn part(&self, part: &'static str) -> ElementId {
        ElementId::Name(format!("{}:{part}", self.path).into())
    }

    /// The id of a part of the node's state that goes by its key path, such
    /// as a list's scroll offset. A full path has a `/` after the root and
    /// a key path a `#`, which a key cannot hold unescaped, so neither id
    /// names the other.
    fn state(&self, part: &'static str) -> ElementId {
        ElementId::Name(format!("{}#{}:{part}", self.root, self.key_path).into())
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

/// Draws `children`, each in its own context below `context`, with the
/// corners `handed` gives it.
fn children<A: Clone + 'static>(
    children: &[Primitive<A>],
    context: &Context,
    handed: &corners::Handed,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let count = children.len();
    children
        .iter()
        .enumerate()
        .map(|(position, child)| {
            let mut context = context.child(path::key_of(child), position);
            context.corners = handed.for_child(child, position, count);
            draw(child, &context, owner, window, cx)
        })
        .collect()
}

/// Draws the one primitive a primitive holds, as its first child. A
/// tabgroup's focus handle and the corners the primitive stands in pass on
/// to it, so a primitive that draws as its child, such as an `animate`,
/// leaves the tab stop and the rounding to the element below.
fn only_child<A: Clone + 'static>(
    child: &Primitive<A>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut inner = context.child(path::key_of(child), 0);
    inner.stop_focus = context.stop_focus.clone();
    inner.corners = context.corners;
    draw(child, &inner, owner, window, cx)
}

/// The sizing in its parent of the element `primitive` draws as, which an
/// `actionable` or an `animate` around it takes over for its own element:
/// a `div`'s, also through the elements that take it over in turn, an
/// actionable, a pulse and a spin, and through a tabgroup, which draws as
/// its child. A sliding `animate` fills its parent by design and others
/// size themselves, so they have none.
///
/// A `div` that clips or scrolls on an axis has the minimum size 0 there,
/// as CSS gives it; the element in its place has no overflow of its own,
/// so it gets that minimum explicitly unless the `div` names one.
fn sizing_of<A>(primitive: &Primitive<A>) -> Option<Sizing> {
    use torchsnap_ui_kit::Size;
    use torchsnap_ui_kit::tokens::{Animation, OverflowMode};

    match primitive {
        Primitive::Div(props) => {
            let mut sizing = props.sizing;
            let zero = Size::Points(0.0);
            if props.overflow.x != OverflowMode::Visible && sizing.min.width == Size::Auto {
                sizing.min.width = zero;
            }
            if props.overflow.y != OverflowMode::Visible && sizing.min.height == Size::Auto {
                sizing.min.height = zero;
            }
            Some(sizing)
        }
        Primitive::Actionable(props) => sizing_of(&props.child),
        Primitive::Tabgroup(props) => sizing_of(&props.child),
        Primitive::Animate(props) if props.animation != Animation::Slide => sizing_of(&props.child),
        _ => None,
    }
}

/// Sizes `element`, the element an actionable or an animate draws around
/// `child`, in its parent: by the child's sizing ([`sizing_of`]), or, below
/// another such element, to fill that one. It is a column whose one child
/// stretches across it, as a block's would, and fills it along it when
/// the child's sizing was taken. Returns whether it was, which the child
/// is drawn with.
fn wrap<E: Styled, A>(element: E, child: &Primitive<A>, context: &Context) -> (E, bool) {
    let element = element.flex().flex_col();
    if context.fills_wrapper {
        return (style::fill_wrapper(element), true);
    }
    match sizing_of(child) {
        Some(sizing) => (style::apply_sizing(element, &sizing, context.grid), true),
        None => (element, false),
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
