// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of primitives, once, and what it generates: the tree type
//! `Primitive`, the kinds without their props, and a `From` for each props
//! type. A renderer takes the same list through [`primitive_list!`](crate::primitive_list!) to
//! generate its dispatch, so a new primitive that a renderer does not draw
//! fails to compile there.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::Key;
use crate::check::Report;
use crate::primitives::*;

/// Every primitive once: its wire name, its variant, its shape and its
/// props. A `Leaf` holds no primitive and stores its props in the tree; a
/// `Boxed` one holds primitives in its props, or props too large to stand
/// in every node, so the tree boxes them.
///
/// Passes the list to the macro `$callback`, as `name => Variant, shape:
/// Props;` lines. The props types name `Primitive<A>` and `A` as written
/// here; a callback that only dispatches may ignore them.
#[macro_export]
macro_rules! primitive_list {
    ($callback:ident) => {
        $callback! {
            div => Div, Boxed: DivProps<Primitive<A>>;
            text => Text, Leaf: TextProps;
            time => Time, Leaf: TimeProps;
            icon => Icon, Leaf: IconProps;
            image => Image, Leaf: ImageProps;
            markdown => Markdown, Leaf: MarkdownProps;
            virtual_list => VirtualList, Boxed: VirtualListProps<Primitive<A>>;
            virtual_grid => VirtualGrid, Boxed: VirtualGridProps<Primitive<A>>;
            actionable => Actionable, Boxed: ActionableProps<A, Primitive<A>>;
            tabgroup => Tabgroup, Boxed: TabgroupProps<Primitive<A>>;
            overlay => Overlay, Boxed: OverlayProps<A, Primitive<A>>;
            animate => Animate, Boxed: AnimateProps<Primitive<A>>;
        }
    };
}

macro_rules! primitives {
    ($( $name:ident => $variant:ident, $shape:ident: $props:ty; )*) => {
        /// One primitive with its props, and through them the primitives it
        /// holds: a tree. On the wire `{"div": {…}}`. `A` is what an
        /// actionable runs: a command string in a gadget's tree, an action
        /// of the host in its own.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(
            rename_all = "snake_case",
            bound(serialize = "A: Serialize", deserialize = "A: Deserialize<'de>")
        )]
        pub enum Primitive<A> {
            $( $variant($shape<$props>), )*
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
                    $( PrimitiveKind::$variant => stringify!($name), )*
                }
            }
        }

        impl<A> Primitive<A> {
            pub fn kind(&self) -> PrimitiveKind {
                match self {
                    $( Primitive::$variant(_) => PrimitiveKind::$variant, )*
                }
            }
        }

        impl<A: Serialize + DeserializeOwned + Clone> Primitive<A> {
            pub fn key(&self) -> Option<&Key> {
                match self {
                    $( Primitive::$variant(props) => props.key(), )*
                }
            }

            /// Checks this primitive's props, not the primitives inside
            /// them.
            pub fn check(&self, report: &mut Report) {
                match self {
                    $( Primitive::$variant(props) => props.check(report), )*
                }
            }

            /// The `KIND` of this primitive's props type.
            pub fn props_kind(&self) -> &'static str {
                match self {
                    $( Primitive::$variant(props) => kind_of::<$props>(props), )*
                }
            }
        }

        $( primitives!(@from $shape, $variant, $props); )*
    };

    (@from Boxed, $variant:ident, $props:ty) => {
        impl<A> From<$props> for Primitive<A> {
            fn from(props: $props) -> Self {
                Primitive::$variant(Box::new(props))
            }
        }
    };
    (@from $shape:ident, $variant:ident, $props:ty) => {
        impl<A> From<$props> for Primitive<A> {
            fn from(props: $props) -> Self {
                Primitive::$variant(props)
            }
        }
    };
}

// How each shape stores its props in the tree. The derive of `Primitive`
// takes no macro in a type, so the shapes are type aliases.
type Leaf<T> = T;
type Boxed<T> = Box<T>;

fn kind_of<P: PrimitiveProps>(_: &P) -> &'static str {
    P::KIND
}

primitive_list!(primitives);
