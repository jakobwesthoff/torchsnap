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
#[path = "catalog_tests.rs"]
mod tests;
