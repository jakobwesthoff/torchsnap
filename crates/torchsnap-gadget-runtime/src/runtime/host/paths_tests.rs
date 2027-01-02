// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bindings::torchsnap::host::path_resolver::{Host, ResolveError as Wit};

use super::super::test_support::{OP, failures, state_with_console};
use super::*;
use torchsnap_base::console::Collector;

#[test]
fn an_unknown_variable_reaches_the_gadget_as_before_and_is_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    let error = state
        .resolve("${nope}/x".into())
        .expect_err("the variable is unknown");

    assert!(
        matches!(&error, Wit::UnknownVariable(name) if name == "nope"),
        "{error:?}"
    );
    let records = failures(&collector, "gadget.cap.path-resolver");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "Could not complete path-resolver resolve: unknown variable `${nope}`"
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn an_unterminated_reference_is_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    state
        .resolve("${home".into())
        .expect_err("the reference is not closed");

    let records = failures(&collector, "gadget.cap.path-resolver");
    assert_eq!(records.len(), 1);
    assert!(
        records[0]
            .message
            .starts_with("Could not complete path-resolver resolve: unterminated"),
        "{}",
        records[0].message
    );
}

#[test]
fn a_template_that_resolves_leaves_no_failure_record() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    state
        .resolve("${home}/x".into())
        .expect("the template resolves");

    assert!(failures(&collector, "gadget.cap.path-resolver").is_empty());
}
