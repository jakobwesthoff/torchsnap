// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui_host::model;

use super::super::test_support::{OP, failures, state_with_console};
use super::*;
use crate::bindings::torchsnap::gadget::catalog::Host;
use crate::published_catalog::PublishedCatalog;
use torchsnap_base::console::Collector;

fn one_entry() -> Tree {
    model::encode_catalog(
        &[ui::item("greet", "Say Hello").primary("Run", "run")],
        |m| Ok((*m).to_owned()),
    )
    .tree
    .into_string()
}

#[test]
fn a_publish_replaces_the_list_of_the_instance_under_the_running_call() {
    let collector = Collector::new(true);
    let catalog = Arc::new(PublishedCatalog::new(collector.log().for_gadget("cat")));
    let mut state = state_with_console(&collector);
    state.published = Some(Arc::clone(&catalog));

    state.publish(one_entry());

    let entries = catalog.snapshot(|sent| {
        let entries = sent.iter().cloned();
        let entries = entries.map(|entry| entry.and_then_icon(|_| None));
        (entries.collect(), Vec::new())
    });
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "greet");
    let published = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.catalog")
        .expect("the publish is recorded");
    assert_eq!(published.op, Some(OP));
}

#[test]
fn a_publish_tells_the_gadget_what_the_host_did() {
    let collector = Collector::new(true);
    let catalog = Arc::new(PublishedCatalog::new(collector.log().for_gadget("cat")));
    let mut state = state_with_console(&collector);
    state.published = Some(Arc::clone(&catalog));

    let taken = state.publish(one_entry());
    assert!(taken.accepted);
    assert_eq!(taken.reason, None);

    let broken = one_entry().replace("\"key\"", "\"kee\"");
    let refused = state.publish(broken);
    assert!(!refused.accepted);
    assert!(refused.reason.is_some_and(|reason| !reason.is_empty()));
}

#[test]
fn a_publish_without_a_catalog_says_it_was_not_accepted() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    let outcome = state.publish(one_entry());

    assert!(!outcome.accepted);
    assert_eq!(
        outcome.reason.as_deref(),
        Some("the instance keeps no catalog")
    );
}

#[test]
fn a_publish_without_a_catalog_is_dropped_with_a_warning() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    state.publish(one_entry());

    let warnings = failures(&collector, "gadget.catalog");
    assert_eq!(warnings.len(), 1);
    assert!(
        warnings[0].message.contains("the publish is dropped"),
        "{}",
        warnings[0].message
    );
    assert_eq!(warnings[0].op, Some(OP));
}
