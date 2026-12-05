// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turning the commands of a tree into commands of another type, such as a
//! gadget's messages into the strings its tree sends over the wire.
//!
//! The tree is borrowed: a gadget's test harness checks the tree of an
//! answer it hands back to the test afterwards, and a message type need
//! not be `Clone` for that.

use crate::primitives::{
    ActionableProps, AnimateProps, DivProps, OverlayProps, TabgroupProps, VirtualGridProps,
    VirtualListProps,
};
use crate::{Actions, Primitive};

impl<A> Primitive<A> {
    /// The tree with every command turned into another by `convert`: the
    /// actions of each actionable and the dismiss command of an overlay.
    /// The first command that does not convert fails the whole tree.
    pub fn try_map_commands<B, E>(
        &self,
        convert: &mut dyn FnMut(&A) -> Result<B, E>,
    ) -> Result<Primitive<B>, E> {
        let mut failed = None;
        let mapped = map(self, convert, &mut failed);
        match failed {
            Some(error) => Err(error),
            None => Ok(mapped),
        }
    }
}

/// `node` with its commands converted. After the first failure, kept in
/// `failed`, every further node becomes an empty `div`, so the walk ends
/// without converting more; the caller drops the tree.
fn map<A, B, E>(
    node: &Primitive<A>,
    convert: &mut dyn FnMut(&A) -> Result<B, E>,
    failed: &mut Option<E>,
) -> Primitive<B> {
    if failed.is_some() {
        return Primitive::from(DivProps::default());
    }
    let mut nodes = |nodes: &[Primitive<A>], failed: &mut Option<E>| -> Vec<Primitive<B>> {
        nodes
            .iter()
            .map(|node| map(node, convert, failed))
            .collect()
    };
    match node {
        Primitive::Text(props) => Primitive::Text(props.clone()),
        Primitive::Time(props) => Primitive::Time(props.clone()),
        Primitive::Icon(props) => Primitive::Icon(props.clone()),
        Primitive::Image(props) => Primitive::Image(props.clone()),
        Primitive::Markdown(props) => Primitive::Markdown(props.clone()),
        Primitive::Div(props) => Primitive::Div(Box::new(DivProps {
            key: props.key.clone(),
            layout: props.layout,
            sizing: props.sizing,
            overflow: props.overflow,
            look: props.look,
            scroll_from_field: props.scroll_from_field,
            children: nodes(&props.children, failed),
        })),
        Primitive::VirtualList(props) => {
            // Converting a tree needs every row; after the cut a list holds
            // no source.
            let rows = props.rows.read_all(|rows| nodes(rows, failed));
            Primitive::VirtualList(Box::new(VirtualListProps {
                key: props.key.clone(),
                label: props.label.clone(),
                row_height: props.row_height,
                section_height: props.section_height,
                total: props.total,
                offset: props.offset,
                rows: rows.into(),
                sections: props.sections.clone(),
                placeholder: map(&props.placeholder, convert, failed),
                scroll_x: props.scroll_x,
                reading: props.reading,
                active: props.active,
            }))
        }
        Primitive::VirtualGrid(props) => {
            let cells = props.cells.read_all(|cells| nodes(cells, failed));
            Primitive::VirtualGrid(Box::new(VirtualGridProps {
                key: props.key.clone(),
                label: props.label.clone(),
                min_cell_width: props.min_cell_width,
                aspect: props.aspect,
                section_height: props.section_height,
                total: props.total,
                offset: props.offset,
                cells: cells.into(),
                sections: props.sections.clone(),
                placeholder: map(&props.placeholder, convert, failed),
                active: props.active,
            }))
        }
        Primitive::Tabgroup(props) => Primitive::Tabgroup(Box::new(TabgroupProps {
            key: props.key.clone(),
            active: props.active,
            initial: props.initial.clone(),
            child: map(&props.child, convert, failed),
        })),
        Primitive::Animate(props) => Primitive::Animate(Box::new(AnimateProps {
            animation: props.animation,
            child: map(&props.child, convert, failed),
        })),
        Primitive::Actionable(props) => {
            let actions = match props.actions.try_map(convert) {
                Ok(actions) => actions,
                Err((_, error)) => {
                    *failed = Some(error);
                    Actions::new()
                }
            };
            Primitive::Actionable(Box::new(ActionableProps {
                key: props.key.clone(),
                label: props.label.clone(),
                actions,
                disabled: props.disabled,
                query_preview: props.query_preview.clone(),
                child: map(&props.child, convert, failed),
            }))
        }
        Primitive::Overlay(props) => {
            let dismiss = match props.dismiss.as_ref().map(&mut *convert).transpose() {
                Ok(dismiss) => dismiss,
                Err(error) => {
                    *failed = Some(error);
                    None
                }
            };
            Primitive::Overlay(Box::new(OverlayProps {
                label: props.label.clone(),
                dismiss,
                child: map(&props.child, convert, failed),
            }))
        }
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
