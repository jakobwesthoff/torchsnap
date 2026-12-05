// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Catalog host import
//
// `catalog.publish` replaces the entries the host keeps for the
// instance. It is open to every gadget and allowed from every export.
// A tree the host refuses never traps the call: it is a record in the
// gadget's console, not a crash, so a bad publish cannot turn a gadget
// into a crash loop. A tree whose lift passes the hostcall fuel (ADR
// 0118) fails the call like any other lift. The call's own budgets bound
// how often it can publish.
// =========================================================

use torchsnap_gadget_ui::wire::WireTree;

use crate::wasm::bindings;
use crate::wasm::bindings::torchsnap::gadget::catalog::PublishOutcome;
use crate::wasm::bindings::torchsnap::gadget::tree::Tree;

use super::super::GadgetState;

impl bindings::torchsnap::gadget::catalog::Host for GadgetState {
    fn publish(&mut self, entries: Tree) -> PublishOutcome {
        let Some(catalog) = &self.published else {
            let log = self.console.with_op(self.current_op);
            crate::record!(log, Warn, "gadget.catalog"; "the instance keeps no catalog, the publish is dropped");
            return PublishOutcome {
                accepted: false,
                cut: 0,
                reason: Some("the instance keeps no catalog".to_owned()),
                props: Vec::new(),
            };
        };
        let outcome = catalog.replace(&WireTree::from(entries), self.current_op);
        PublishOutcome {
            accepted: outcome.accepted,
            cut: outcome.cut,
            reason: outcome.reason,
            props: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use torchsnap_gadget_ui::model;
    use torchsnap_gadget_ui::ui;

    use super::super::test_support::{OP, failures, state_with_console};
    use super::*;
    use crate::console::Collector;
    use crate::wasm::bindings::torchsnap::gadget::catalog::Host;
    use crate::wasm::bindings::torchsnap::gadget::tree as wit_tree;
    use crate::wasm::published_catalog::PublishedCatalog;

    /// The table as the guest sends it.
    fn wit_of(tree: WireTree) -> Tree {
        let props = |props: Vec<torchsnap_gadget_ui::Prop>| {
            props
                .into_iter()
                .map(|prop| wit_tree::Prop {
                    name: prop.name,
                    value: match prop.value {
                        torchsnap_gadget_ui::Value::Text(text) => wit_tree::Value::Text(text),
                        torchsnap_gadget_ui::Value::Texts(texts) => wit_tree::Value::Texts(texts),
                        torchsnap_gadget_ui::Value::Int(int) => wit_tree::Value::Int(int),
                        other => panic!("the test trees hold no {other:?}"),
                    },
                })
                .collect()
        };
        Tree {
            nodes: tree
                .nodes
                .into_iter()
                .map(|node| wit_tree::Node {
                    kind: node.kind,
                    key: node.key,
                    props: props(node.props),
                    children: node.children,
                })
                .collect(),
            props: props(tree.props),
        }
    }

    fn one_entry() -> Tree {
        wit_of(
            model::encode_catalog(
                &[ui::item("greet", "Say Hello").primary("Run", "run")],
                |m| Ok((*m).to_owned()),
            )
            .tree,
        )
    }

    #[test]
    fn a_publish_replaces_the_list_of_the_instance_under_the_running_call() {
        let collector = Collector::new(true);
        let catalog = Arc::new(PublishedCatalog::new(collector.log().for_gadget("cat")));
        let mut state = state_with_console(&collector);
        state.published = Some(Arc::clone(&catalog));

        state.publish(one_entry());

        let entries = catalog.snapshot(|_| Vec::new());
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
        assert_eq!(taken.cut, 0);
        assert_eq!(taken.reason, None);

        let mut broken = one_entry();
        broken.nodes[0].kind = "ts.stack".to_owned();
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
}
