// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A text form of a wire table, for snapshot tests: one line per node,
//! children indented below their parent.

use std::fmt::Write;

use crate::wire::WireTree;
use crate::{Prop, Value};

fn write_value(out: &mut String, value: &Value) {
    // `write!` into a `String` cannot fail.
    match value {
        Value::Text(text) => write!(out, "{text:?}"),
        Value::Int(int) => write!(out, "{int}"),
        Value::Float(float) => write!(out, "{float}"),
        Value::Flag(flag) => write!(out, "{flag}"),
        Value::Nodes(nodes) => write!(out, "{nodes:?}"),
        Value::Texts(texts) => write!(out, "{texts:?}"),
        Value::Ints(ints) => write!(out, "{ints:?}"),
        Value::Floats(floats) => write!(out, "{floats:?}"),
        Value::Data(data) => write!(out, "<{} bytes>", data.len()),
    }
    .expect("writing into a String cannot fail");
}

fn write_props(out: &mut String, props: &[Prop]) {
    for prop in props {
        out.push(' ');
        out.push_str(&prop.name);
        out.push('=');
        write_value(out, &prop.value);
    }
}

fn walk(tree: &WireTree, index: u32, depth: usize, seen: &mut Vec<bool>, out: &mut String) {
    out.push_str(&"  ".repeat(depth));
    let Some(node) = tree.nodes.get(index as usize) else {
        writeln!(out, "<missing node {index}>").expect("writing into a String cannot fail");
        return;
    };
    if std::mem::replace(&mut seen[index as usize], true) {
        writeln!(out, "<repeated node {index}>").expect("writing into a String cannot fail");
        return;
    }
    out.push_str(&node.kind);
    if let Some(key) = &node.key {
        out.push_str(" #");
        out.push_str(key);
    }
    write_props(out, &node.props);
    out.push('\n');
    for &child in &node.children {
        walk(tree, child, depth + 1, seen, out);
    }
}

/// The table as indented text. A reference to a missing or already
/// printed node shows as a marker, so a malformed table still prints.
pub fn dump(tree: &WireTree) -> String {
    let mut out = String::new();
    if !tree.props.is_empty() {
        out.push_str("tree");
        write_props(&mut out, &tree.props);
        out.push('\n');
    }
    let mut seen = vec![false; tree.nodes.len()];
    walk(tree, tree.root, 0, &mut seen, &mut out);
    out
}
