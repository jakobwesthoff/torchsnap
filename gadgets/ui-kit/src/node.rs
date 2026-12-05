// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of primitives, once, and what it generates: the wire node,
//! the kinds without their props, and `Node::build`, which hands a wire
//! tree to any `Ui` backend.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::Key;
use crate::check::Report;
use crate::primitives::*;
use crate::ui::Ui;

/// Every primitive once: the `Ui` method that builds it, its variant, its
/// shape and its props. The wire name is the method's name. The shape says
/// how `build` reaches the nodes inside: a `leaf` holds none, `nodes`
/// holds some in its props, and `boxed` holds them in props that the node
/// boxes, because they hold a node directly rather than in a list.
macro_rules! primitives {
    ($( $method:ident => $variant:ident, $shape:ident: $props:ty; )*) => {
        /// A node of the wire tree: one primitive and its props, written
        /// `{"div": {…}}`. `A` is what an actionable triggers.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(
            rename_all = "snake_case",
            bound(serialize = "A: Serialize", deserialize = "A: Deserialize<'de>")
        )]
        pub enum Node<A> {
            $( $variant($props), )*
        }

        /// The kind of a primitive, without its props.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum PrimitiveKind {
            $( $variant, )*
        }

        impl PrimitiveKind {
            pub const ALL: &'static [PrimitiveKind] = &[$( PrimitiveKind::$variant, )*];

            /// The primitive's name on the wire.
            pub fn name(self) -> &'static str {
                match self {
                    $( PrimitiveKind::$variant => stringify!($method), )*
                }
            }
        }

        impl<A> Node<A> {
            pub fn kind(&self) -> PrimitiveKind {
                match self {
                    $( Node::$variant(_) => PrimitiveKind::$variant, )*
                }
            }

            /// The tree built again by `ui`, children first.
            pub fn build<U: Ui<Action = A>>(self, ui: &mut U) -> U::Node {
                match self {
                    $( Node::$variant(props) => primitives!(@build $shape, $method, props, ui), )*
                }
            }
        }

        impl<A: Serialize + DeserializeOwned + Clone> Node<A> {
            pub fn key(&self) -> Option<&Key> {
                match self {
                    $( Node::$variant(props) => props.key(), )*
                }
            }

            /// Checks and repairs this node's props, not the nodes inside
            /// them.
            pub fn check(&mut self, report: &mut Report) {
                match self {
                    $( Node::$variant(props) => props.check(report), )*
                }
            }

            /// The `KIND` of the props type of this node.
            pub fn props_kind(&self) -> &'static str {
                match self {
                    $( Node::$variant(props) => primitives!(@kind $shape, props), )*
                }
            }
        }
    };

    (@build leaf, $method:ident, $props:ident, $ui:ident) => {
        $ui.$method($props)
    };
    (@build nodes, $method:ident, $props:ident, $ui:ident) => {{
        let props = $props.map_nodes(|node| node.build($ui));
        $ui.$method(props)
    }};
    (@build boxed, $method:ident, $props:ident, $ui:ident) => {{
        let props = (*$props).map_nodes(|node| node.build($ui));
        $ui.$method(props)
    }};

    (@kind boxed, $props:ident) => {
        kind_of(&**$props)
    };
    (@kind $shape:ident, $props:ident) => {
        kind_of($props)
    };
}

fn kind_of<P: Primitive>(_: &P) -> &'static str {
    P::KIND
}

primitives! {
    div => Div, nodes: DivProps<Node<A>>;
    text => Text, leaf: TextProps;
    time => Time, leaf: TimeProps;
    icon => Icon, leaf: IconProps;
    image => Image, leaf: ImageProps;
    markdown => Markdown, leaf: MarkdownProps;
    virtual_list => VirtualList, boxed: Box<VirtualListProps<Node<A>>>;
    virtual_grid => VirtualGrid, boxed: Box<VirtualGridProps<Node<A>>>;
    actionable => Actionable, boxed: Box<ActionableProps<A, Node<A>>>;
    tabgroup => Tabgroup, boxed: Box<TabgroupProps<Node<A>>>;
    overlay => Overlay, boxed: Box<OverlayProps<A, Node<A>>>;
    animate => Animate, boxed: Box<AnimateProps<Node<A>>>;
}
