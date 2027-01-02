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
        let session = session.map(torchsnap_gadget_services::host_api::views::SessionId);
        if !(self.notify)(session, &message) {
            let log = self.console.with_op(self.current_op);
            torchsnap_base::record!(log, Debug, "gadget.ui"; "Dropped a notify(): the gadget takes no events yet");
        }
    }
}

#[cfg(test)]
#[path = "ui_host_tests.rs"]
mod tests;
