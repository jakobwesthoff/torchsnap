// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the tests of this crate share: rows are built with the builders
//! and written as the SDK writes them, or written by hand as JSON when the
//! case is a tree no builder makes. Messages are `&str`, written as they
//! are.

use torchsnap_gadget_ui::Scored;
use torchsnap_gadget_ui::model::{TreeJson, encode_results};

/// A tree written by hand.
pub(crate) fn json(text: impl Into<String>) -> TreeJson {
    TreeJson::from_json(text)
}

/// The rows of a search response built with the builders, as the host
/// receives them.
pub(crate) fn results_json(rows: &[Scored<&'static str>]) -> TreeJson {
    let encoded = encode_results(rows, |message| Ok((*message).to_owned()));
    assert!(encoded.dropped.is_empty(), "{:?}", encoded.dropped);
    encoded.tree
}
