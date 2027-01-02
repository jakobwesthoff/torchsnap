// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// `TreeElement`: a tree as an element of a window
// =========================================================

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window, div,
};
use torchsnap_ui_kit::{Primitive, path};

use super::report::FrameReport;
use super::{Context, TreeOwner, draw, inert};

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
