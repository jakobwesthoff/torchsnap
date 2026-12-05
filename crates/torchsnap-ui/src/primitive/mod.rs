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
//! of an image, the time. What the owner needs to know about the layout
//! goes back to it in a [`report::FrameReport`].

mod actionable;
mod animate;
mod collection;
mod div;
mod icon;
mod image;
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
    AnyElement, App, ElementId, IntoElement, RenderImage, RenderOnce, SharedString, Window,
};
use torchsnap_ui_kit::primitives::*;
use torchsnap_ui_kit::{Action, Icon, Primitive, Slot};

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
    /// selected and scrolls it into view whenever it changes.
    fn selected_index(&self, path: &str) -> Option<u32>;

    /// The pixels of an image, once they are loaded.
    fn image(&self, source: &ImageSource) -> Option<Arc<RenderImage>>;

    /// The pixels of an icon that is a picture rather than a Heroicon or
    /// an emoji, once they are loaded.
    fn icon_image(&self, icon: &Icon) -> Option<Arc<RenderImage>>;

    /// Opens link `index`, in reading order, of the markdown at `path`,
    /// whose target in the tree drawn is `url`.
    fn open_link(&self, path: &str, index: usize, url: &str, window: &mut Window, cx: &mut App);

    /// The present, for a `time`.
    fn now(&self) -> Now;
}

/// A tree drawn for its owner, as an element to put into a window.
#[derive(IntoElement)]
pub struct TreeElement<A: Clone + 'static> {
    tree: Rc<Primitive<A>>,
    owner: Rc<dyn TreeOwner<A>>,
    /// The first segment of every path in the tree, so two trees in one
    /// window keep their state apart.
    root: SharedString,
    report: Option<FrameReport>,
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
        }
    }

    /// Fills `report` with the layout of every frame drawn.
    #[must_use]
    pub fn report_to(mut self, report: FrameReport) -> Self {
        self.report = Some(report);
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
        let context = Context::root(self.root, self.report).child(child_key(&self.tree), 0);
        draw(&self.tree, &context, &self.owner, window, cx)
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
    report: Option<FrameReport>,
}

impl Context {
    fn root(root: SharedString, report: Option<FrameReport>) -> Self {
        Self {
            path: root,
            group: None,
            state: ActionableState::default(),
            spin: None,
            selected_item: false,
            report,
        }
    }

    /// The context of the child at `position`, keyed `key` or not.
    fn child(&self, key: Option<&str>, position: usize) -> Self {
        Self {
            path: child_path(&self.path, key, position),
            ..self.clone()
        }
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

/// The path of the child at `position` below `parent`: its key, or its
/// position for a child without one.
fn child_path(parent: &str, key: Option<&str>, position: usize) -> SharedString {
    let segment = match key {
        Some(key) => escape(key),
        None => format!("#{position}"),
    };
    format!("{parent}/{segment}").into()
}

/// A key as a path segment: `%`, `/` and `#` are escaped, so no key can
/// spell the path of another node, as the host's paths do.
fn escape(key: &str) -> String {
    let mut segment = String::with_capacity(key.len());
    for character in key.chars() {
        match character {
            '%' => segment.push_str("%25"),
            '/' => segment.push_str("%2F"),
            '#' => segment.push_str("%23"),
            other => segment.push(other),
        }
    }
    segment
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
            let context = context.child(child_key(child), position);
            draw(child, &context, owner, window, cx)
        })
        .collect()
}

/// The key of a primitive, for its path.
fn child_key<A>(primitive: &Primitive<A>) -> Option<&str> {
    match primitive {
        Primitive::Div(props) => props.key.as_deref(),
        Primitive::VirtualList(props) => Some(&props.key),
        Primitive::VirtualGrid(props) => Some(&props.key),
        Primitive::Actionable(props) => Some(&props.key),
        Primitive::Tabgroup(props) => Some(&props.key),
        Primitive::Text(_)
        | Primitive::Time(_)
        | Primitive::Icon(_)
        | Primitive::Image(_)
        | Primitive::Markdown(_)
        | Primitive::Overlay(_)
        | Primitive::Animate(_) => None,
    }
}

/// Draws the one primitive a primitive holds, as its first child.
fn only_child<A: Clone + 'static>(
    child: &Primitive<A>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    draw(
        child,
        &context.child(child_key(child), 0),
        owner,
        window,
        cx,
    )
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
