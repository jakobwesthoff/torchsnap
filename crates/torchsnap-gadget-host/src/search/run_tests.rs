// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::search::run::process_gadget_response;
use crate::test_support::mock_gadget::{rows_only, scored_entry};
use torchsnap_gadget_manifest::test_support::gid;

// =======================================================
// process_gadget_response() tests
// =======================================================

#[test]
fn results_response_extracts_entries() {
    let response = rows_only(vec![scored_entry("a", 100), scored_entry("b", 50)]);
    let entries = process_gadget_response(response, &gid("test-gadget"));
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].inner.id, "a");
    assert_eq!(entries[1].inner.id, "b");
    assert_eq!(entries[0].source, "test-gadget");
}

#[test]
fn empty_results_yields_empty_entries() {
    let response = rows_only(vec![]);
    let entries = process_gadget_response(response, &gid("p"));
    assert!(entries.is_empty());
}

#[test]
fn source_id_propagated_to_entries() {
    let response = rows_only(vec![scored_entry("x", 1)]);
    let entries = process_gadget_response(response, &gid("my-gadget"));
    assert_eq!(entries[0].source, "my-gadget");
}
