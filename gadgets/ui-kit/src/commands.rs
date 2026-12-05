// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turning the commands of a tree into commands of another type, such as a
//! gadget's messages into the strings its tree sends over the wire.

use crate::primitives::{ActionableProps, DivProps, OverlayProps};
use crate::{Actions, Primitive};

impl<A> Primitive<A> {
    /// The tree with every command turned into another by `convert`: the
    /// actions of each actionable and the dismiss command of an overlay.
    /// The first command that does not convert fails the whole tree.
    pub fn try_map_commands<B, E>(
        self,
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
    node: Primitive<A>,
    convert: &mut dyn FnMut(&A) -> Result<B, E>,
    failed: &mut Option<E>,
) -> Primitive<B> {
    if failed.is_some() {
        return Primitive::from(DivProps::default());
    }
    let mut child = |node: Primitive<A>| map(node, convert, failed);
    match node {
        Primitive::Div(props) => Primitive::Div(Box::new(props.map_nodes(&mut child))),
        Primitive::Text(props) => Primitive::Text(props),
        Primitive::Time(props) => Primitive::Time(props),
        Primitive::Icon(props) => Primitive::Icon(props),
        Primitive::Image(props) => Primitive::Image(props),
        Primitive::Markdown(props) => Primitive::Markdown(props),
        Primitive::VirtualList(props) => Primitive::VirtualList(Box::new(props.map_nodes(child))),
        Primitive::VirtualGrid(props) => Primitive::VirtualGrid(Box::new(props.map_nodes(child))),
        Primitive::Tabgroup(props) => Primitive::Tabgroup(Box::new(props.map_nodes(child))),
        Primitive::Animate(props) => Primitive::Animate(Box::new(props.map_nodes(child))),
        Primitive::Actionable(props) => {
            let ActionableProps {
                key,
                label,
                actions,
                disabled,
                child: inner,
            } = *props;
            let actions = match actions.try_map(convert) {
                Ok(actions) => actions,
                Err((_, error)) => {
                    *failed = Some(error);
                    Actions::new()
                }
            };
            let inner = map(inner, convert, failed);
            Primitive::Actionable(Box::new(ActionableProps {
                key,
                label,
                actions,
                disabled,
                child: inner,
            }))
        }
        Primitive::Overlay(props) => {
            let OverlayProps {
                label,
                dismiss,
                child: inner,
            } = *props;
            let dismiss = match dismiss.as_ref().map(&mut *convert).transpose() {
                Ok(dismiss) => dismiss,
                Err(error) => {
                    *failed = Some(error);
                    None
                }
            };
            let inner = map(inner, convert, failed);
            Primitive::Overlay(Box::new(OverlayProps {
                label,
                dismiss,
                child: inner,
            }))
        }
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
