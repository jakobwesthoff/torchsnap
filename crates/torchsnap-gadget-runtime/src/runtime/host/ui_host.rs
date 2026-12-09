// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// ui-host import
//
// `ui-host.notify` queues a message for the calling gadget's open view
// sessions. It is open to every gadget and returns at once.
// =========================================================

use crate::bindings;

use super::super::GadgetState;

impl bindings::torchsnap::gadget::ui_host::Host for GadgetState {
    fn notify(&mut self, session: Option<u64>, message: String) {
        match &self.notify {
            Some(notify) => notify(
                session.map(torchsnap_gadget_services::host_api::views::SessionId),
                &message,
            ),
            None => {
                let log = self.console.with_op(self.current_op);
                torchsnap_base::record!(log, Debug, "gadget.ui"; "the gadget has no lane yet, the notify is dropped");
            }
        }
    }
}

#[cfg(test)]
#[path = "ui_host_tests.rs"]
mod tests;
