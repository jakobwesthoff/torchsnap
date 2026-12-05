// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

/// One named argument of an [`Effect::Extension`](crate::Effect::Extension).
#[derive(Debug, Clone, PartialEq)]
pub struct ExtensionArg {
    pub name: String,
    pub value: ExtensionValue,
}

impl ExtensionArg {
    pub fn new(name: impl Into<String>, value: ExtensionValue) -> Self {
        Self {
            name: name.into(),
            value,
        }
    }
}

/// The value kinds an extension argument can hold. The list is closed on
/// purpose: anything richer is an argument name the host knows, not a new
/// kind.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtensionValue {
    Text(String),
    Int(i64),
    Float(f64),
    Flag(bool),
    Texts(Vec<String>),
    Ints(Vec<i64>),
    Floats(Vec<f64>),
    Data(Vec<u8>),
}
