// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Ui`, one method per primitive, which the shared components build
//! with, and its SDK backend, which builds the wire tree. The GPUI backend
//! lives in `torchsnap-ui`.

use std::marker::PhantomData;

use crate::node::Node;
use crate::primitives::*;

/// What builds primitives. The props of a primitive that holds nodes hold
/// the backend's own nodes.
pub trait Ui {
    /// What a primitive builds: a GPUI element in the host, a wire node in
    /// the SDK.
    type Node;
    /// What an actionable triggers.
    type Action: Clone;

    fn div(&mut self, props: DivProps<Self::Node>) -> Self::Node;
    fn text(&mut self, props: TextProps) -> Self::Node;
    fn time(&mut self, props: TimeProps) -> Self::Node;
    fn icon(&mut self, props: IconProps) -> Self::Node;
    fn image(&mut self, props: ImageProps) -> Self::Node;
    fn markdown(&mut self, props: MarkdownProps) -> Self::Node;
    fn virtual_list(&mut self, props: VirtualListProps<Self::Node>) -> Self::Node;
    fn virtual_grid(&mut self, props: VirtualGridProps<Self::Node>) -> Self::Node;
    fn actionable(&mut self, props: ActionableProps<Self::Action, Self::Node>) -> Self::Node;
    fn tabgroup(&mut self, props: TabgroupProps<Self::Node>) -> Self::Node;
    fn overlay(&mut self, props: OverlayProps<Self::Action, Self::Node>) -> Self::Node;
    fn animate(&mut self, props: AnimateProps<Self::Node>) -> Self::Node;
}

/// The SDK backend: each method returns the wire node of its primitive.
pub struct WireUi<A>(PhantomData<fn() -> A>);

impl<A> WireUi<A> {
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

impl<A> Default for WireUi<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: Clone> Ui for WireUi<A> {
    type Node = Node<A>;
    type Action = A;

    fn div(&mut self, props: DivProps<Node<A>>) -> Node<A> {
        Node::Div(props)
    }

    fn text(&mut self, props: TextProps) -> Node<A> {
        Node::Text(props)
    }

    fn time(&mut self, props: TimeProps) -> Node<A> {
        Node::Time(props)
    }

    fn icon(&mut self, props: IconProps) -> Node<A> {
        Node::Icon(props)
    }

    fn image(&mut self, props: ImageProps) -> Node<A> {
        Node::Image(props)
    }

    fn markdown(&mut self, props: MarkdownProps) -> Node<A> {
        Node::Markdown(props)
    }

    fn virtual_list(&mut self, props: VirtualListProps<Node<A>>) -> Node<A> {
        Node::VirtualList(Box::new(props))
    }

    fn virtual_grid(&mut self, props: VirtualGridProps<Node<A>>) -> Node<A> {
        Node::VirtualGrid(Box::new(props))
    }

    fn actionable(&mut self, props: ActionableProps<A, Node<A>>) -> Node<A> {
        Node::Actionable(Box::new(props))
    }

    fn tabgroup(&mut self, props: TabgroupProps<Node<A>>) -> Node<A> {
        Node::Tabgroup(Box::new(props))
    }

    fn overlay(&mut self, props: OverlayProps<A, Node<A>>) -> Node<A> {
        Node::Overlay(Box::new(props))
    }

    fn animate(&mut self, props: AnimateProps<Node<A>>) -> Node<A> {
        Node::Animate(Box::new(props))
    }
}
