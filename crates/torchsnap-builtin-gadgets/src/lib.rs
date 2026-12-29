// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Native gadgets
//
// The gadgets compiled into the app. The contract they implement
// lives in `gadget_contract` of `torchsnap-gadget-services`.
//
// Native gadgets are on the way out, as every gadget moves to WASM.
// The clipboard history is the last one compiled into the app
// (`01M8MKPGG152CAW8KQ2Z5KRE7V-work-out-what-the-clipboard-history-needs-to-become-a-wasm-gadget.md`).
// The code around native gadgets is therefore written for that one:
// no layer types their commands and no machinery handles a set of them,
// and neither should be added. The gadget implements `Search` as it
// stands, and the loader and `listed_metadata` name it directly.
// =========================================================

pub mod clipboard;
pub mod ports;

use torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata;

/// The built-in gadgets Settings lists: the clipboard history, the last
/// native gadget (header above).
pub fn listed_metadata() -> [GadgetMetadata; 1] {
    [clipboard::metadata()]
}

#[cfg(test)]
mod view_names_tests;
