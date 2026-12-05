// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A walk over every node of a tree in tree order, and the count of its
//! nodes as the host counts them against its cap, so a gadget can read a
//! tree or keep it within the cap before it sends it.

use crate::Primitive;

impl<A> Primitive<A> {
    /// Calls `visit` with this node and then every node below it, depth
    /// first in tree order: each child, row and cell, and the placeholder
    /// of a list or grid after its items, as the host checks it like any
    /// node. The rows of a `RowSource` are not nodes until they are built,
    /// so a walk passes over a source's rows; the trees the host holds and
    /// those after the excerpt cut have no source.
    pub fn walk(&self, visit: &mut dyn FnMut(&Primitive<A>)) {
        visit(self);
        match self {
            Primitive::Div(props) => props.children.iter().for_each(|child| child.walk(visit)),
            Primitive::VirtualList(props) => {
                props.rows.built().iter().for_each(|row| row.walk(visit));
                props.placeholder.walk(visit);
            }
            Primitive::VirtualGrid(props) => {
                props.cells.built().iter().for_each(|cell| cell.walk(visit));
                props.placeholder.walk(visit);
            }
            Primitive::Actionable(props) => props.child.walk(visit),
            Primitive::Tabgroup(props) => props.child.walk(visit),
            Primitive::Overlay(props) => props.child.walk(visit),
            Primitive::Animate(props) => props.child.walk(visit),
            Primitive::Text(_)
            | Primitive::Time(_)
            | Primitive::Icon(_)
            | Primitive::Image(_)
            | Primitive::Markdown(_) => {}
        }
    }

    /// Every node of the tree, this one included, as [`Primitive::walk`]
    /// visits them.
    pub fn node_count(&self) -> usize {
        let mut count = 0;
        self.walk(&mut |_| count += 1);
        count
    }
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
