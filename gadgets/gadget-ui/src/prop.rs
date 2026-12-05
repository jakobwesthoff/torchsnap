// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

/// One named property of an open-ended record, such as the arguments of an
/// [`Effect::Extension`](crate::Effect::Extension).
#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub name: String,
    pub value: Value,
}

impl Prop {
    pub fn new(name: impl Into<String>, value: Value) -> Self {
        Self {
            name: name.into(),
            value,
        }
    }
}

/// The value kinds a property can hold. The list is closed on purpose:
/// anything richer is a property name the host knows, not a new kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Int(i64),
    Float(f64),
    Flag(bool),
    Nodes(Vec<u32>),
    Texts(Vec<String>),
    Ints(Vec<i64>),
    Floats(Vec<f64>),
    Data(Vec<u8>),
}
