// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The flat table a tree travels in between a gadget and the host. It
//! has the shape of the WIT's `tree` record without depending on the
//! generated types: the SDK and the host each convert to and from their
//! own bindings.

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::node::{Align, Axis, Gap, IconSize, TextStyle, TimeStyle, Tone};
use crate::{Prop, Value};

/// One node of the table.
#[derive(Debug, Clone, PartialEq)]
pub struct WireNode {
    pub kind: String,
    pub key: Option<String>,
    pub props: Vec<Prop>,
    /// Indexes into [`WireTree::nodes`].
    pub children: Vec<u32>,
}

/// A tree as a table. Children are referenced by index, and every
/// reference must point to a higher index than its referrer.
#[derive(Debug, Clone, PartialEq)]
pub struct WireTree {
    pub nodes: Vec<WireNode>,
    /// Properties of the tree itself.
    pub props: Vec<Prop>,
}

impl WireTree {
    /// A hash over everything the host reads of the table, so a view's
    /// loop can tell an unchanged tree from a new one without keeping the
    /// last one.
    pub fn fingerprint(&self) -> u64 {
        fn value(hasher: &mut DefaultHasher, value: &Value) {
            std::mem::discriminant(value).hash(hasher);
            match value {
                Value::Text(text) => text.hash(hasher),
                Value::Int(int) => int.hash(hasher),
                Value::Float(float) => float.to_bits().hash(hasher),
                Value::Flag(flag) => flag.hash(hasher),
                Value::Nodes(nodes) => nodes.hash(hasher),
                Value::Texts(texts) => texts.hash(hasher),
                Value::Ints(ints) => ints.hash(hasher),
                Value::Floats(floats) => {
                    for float in floats {
                        float.to_bits().hash(hasher);
                    }
                }
                Value::Data(data) => data.hash(hasher),
            }
        }
        let mut hasher = DefaultHasher::new();
        for prop in &self.props {
            prop.name.hash(&mut hasher);
            value(&mut hasher, &prop.value);
        }
        for node in &self.nodes {
            node.kind.hash(&mut hasher);
            node.key.hash(&mut hasher);
            node.children.hash(&mut hasher);
            for prop in &node.props {
                prop.name.hash(&mut hasher);
                value(&mut hasher, &prop.value);
            }
        }
        hasher.finish()
    }

    /// The nodes the collection's items take: each item and every node it
    /// refers to, its accessories and its cell. 0 without a collection.
    pub fn item_nodes(&self) -> usize {
        fn below(tree: &WireTree, index: u32) -> usize {
            let Some(node) = tree.nodes.get(index as usize) else {
                return 0;
            };
            let referred = node.props.iter().flat_map(|prop| match &prop.value {
                crate::Value::Nodes(nodes) => nodes.clone(),
                _ => Vec::new(),
            });
            1 + node
                .children
                .iter()
                .copied()
                .chain(referred)
                .map(|child| below(tree, child))
                .sum::<usize>()
        }
        self.nodes
            .iter()
            .find(|node| node.kind == "ts.collection")
            .map_or(0, |collection| {
                collection
                    .children
                    .iter()
                    .map(|&item| below(self, item))
                    .sum()
            })
    }
}

// The wire names of a closed set of values, and the way back.
macro_rules! wire_names {
    ($type:ty { $($variant:ident => $name:literal),+ $(,)? }) => {
        impl $type {
            pub fn wire_name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }

            /// The value a wire name stands for; the host's validator reads the
            /// names a gadget sent.
            pub fn from_wire_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

wire_names!(Gap { None => "none", Small => "small", Medium => "medium", Large => "large" });
wire_names!(Align { Start => "start", Center => "center", End => "end", Stretch => "stretch" });
wire_names!(Axis { Vertical => "vertical", Horizontal => "horizontal" });
wire_names!(TextStyle {
    Body => "body",
    Caption => "caption",
    Title => "title",
    Display => "display",
    Mono => "mono",
});
wire_names!(Tone {
    Normal => "normal",
    Muted => "muted",
    Accent => "accent",
    Success => "success",
    Warning => "warning",
    Danger => "danger",
});
wire_names!(TimeStyle { Relative => "relative", Date => "date", DateTime => "date-time" });
wire_names!(IconSize { Small => "small", Regular => "regular" });
wire_names!(crate::geometry::RowSize { Single => "single", Double => "double", Triple => "triple" });
wire_names!(crate::panes::Share { Third => "third", TwoFifths => "two-fifths", Half => "half" });
wire_names!(crate::panes::ImageFit { Contain => "contain", Cover => "cover" });
wire_names!(crate::geometry::CellSize { Small => "small", Medium => "medium", Large => "large" });
wire_names!(crate::geometry::Aspect {
    Square => "square",
    Landscape => "landscape",
    Portrait => "portrait",
});

impl crate::Slot {
    /// The name the slot has inside property names, as in
    /// `action.open-settings.command`.
    pub fn wire_name(self) -> &'static str {
        match self {
            crate::Slot::Primary => "primary",
            crate::Slot::Secondary => "secondary",
            crate::Slot::Copy => "copy",
            crate::Slot::Reveal => "reveal",
            crate::Slot::Delete => "delete",
            crate::Slot::OpenSettings => "open-settings",
        }
    }
}
