// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::PLUGIN_ID;
use super::metadata;
use torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata;

#[test]
fn strings_are_the_ones_settings_lists() {
    assert_eq!(
        metadata(),
        GadgetMetadata {
            id: "app-torchsnap-clipboard-manager",
            label: "Clipboard",
            description: "Clipboard history with search and paste",
            icon: "heroicons:clipboard-document-list",
        }
    );
}

#[test]
fn metadata_id_is_the_gadget_id() {
    assert_eq!(metadata().id, PLUGIN_ID);
}
