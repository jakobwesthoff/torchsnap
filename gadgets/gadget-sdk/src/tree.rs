// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The model crate's JSON tree and the WIT `tree`, which is that JSON as a
//! string.

use torchsnap_gadget_ui::wire::TreeJson;

/// The tree as the string the host lifts.
pub(crate) fn to_wit(tree: TreeJson) -> String {
    tree.into_string()
}

/// The string as the tree the host validates, for tests that read what a
/// gadget sent.
#[cfg(any(test, feature = "testing"))]
pub(crate) fn from_wit(tree: &str) -> TreeJson {
    TreeJson::from_json(tree)
}
