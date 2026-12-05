// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The path of a node in a tree, the one name the host and the renderer
//! both use for it: the host keys its tables of actions, links and excerpts
//! by it, and the renderer names a node's element and state by it, so a
//! click on an element finds its action.
//!
//! A path is its parent's path, a `/`, and a segment: the node's key, or
//! `#` and its position among its siblings for a node without one. The
//! root is a child of whatever the caller starts from, so an unkeyed root
//! under the empty start is `/#0`. A row or cell of a virtual list or grid
//! takes its index in the whole collection as its position, so it keeps
//! its path as the excerpt of rows moves.

use crate::Primitive;

/// `key` as a path segment: `%`, `/` and `#` are escaped, so no key can
/// spell the path of another node.
pub fn segment(key: &str) -> String {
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

/// The path of the child at `position` below `parent`, keyed `key` or not.
pub fn child(parent: &str, key: Option<&str>, position: usize) -> String {
    match key {
        Some(key) => format!("{parent}/{}", segment(key)),
        None => format!("{parent}/#{position}"),
    }
}

/// The key path below `parent`, itself a key path, of a node keyed `key`
/// or not: the escaped keys of the node's keyed ancestors and its own,
/// joined by `/`, without a leading one. A list's or grid's excerpt goes by
/// it on the wire.
pub fn key_path_child(parent: &str, key: Option<&str>) -> String {
    match key {
        None => parent.to_owned(),
        Some(key) if parent.is_empty() => segment(key),
        Some(key) => format!("{parent}/{}", segment(key)),
    }
}

/// The key path of the node at `path` below the start `root`: the
/// segments of its keyed ancestors and its own, without the positions of
/// unkeyed nodes. A key's `#` is escaped, so only a position starts with
/// one.
pub fn key_path_of(path: &str, root: &str) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .split('/')
        .filter(|segment| !segment.is_empty() && !segment.starts_with('#'))
        .collect::<Vec<_>>()
        .join("/")
}

/// The key of a primitive, for its path. Primitives without a key field
/// have none.
pub fn key_of<A>(primitive: &Primitive<A>) -> Option<&str> {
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

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
