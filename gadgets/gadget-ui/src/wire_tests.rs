// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the wire table's fingerprint.

use crate::wire::WireTree;
use crate::{Never, Prop, Value, ui};

fn table(text: &str) -> WireTree {
    let node: ui::Node<Never> = ui::text(text).into();
    node.encode_with(|_| Ok(String::new())).expect("encodes")
}

#[test]
fn equal_tables_have_equal_fingerprints() {
    assert_eq!(table("4").fingerprint(), table("4").fingerprint());
}

#[test]
fn a_changed_text_a_tree_prop_or_a_float_changes_the_fingerprint() {
    let four = table("4");
    assert_ne!(four.fingerprint(), table("5").fingerprint());

    let mut with_prop = table("4");
    with_prop
        .props
        .push(Prop::new("section-titles", Value::Texts(vec!["A".into()])));
    assert_ne!(four.fingerprint(), with_prop.fingerprint());

    let mut floats = table("4");
    floats.props.push(Prop::new("ratio", Value::Float(0.5)));
    let mut other = table("4");
    other.props.push(Prop::new("ratio", Value::Float(0.25)));
    assert_ne!(floats.fingerprint(), other.fingerprint());
}

#[test]
fn a_value_of_another_kind_with_the_same_content_changes_the_fingerprint() {
    let mut text = table("4");
    text.props
        .push(Prop::new("x", Value::Texts(vec!["1".into()])));
    let mut ints = table("4");
    ints.props.push(Prop::new("x", Value::Ints(vec![1])));
    assert_ne!(text.fingerprint(), ints.fingerprint());
}
