// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::metadata;
use torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata;

#[test]
fn strings_are_the_ones_settings_lists() {
    assert_eq!(
        metadata(),
        GadgetMetadata {
            id: "app-torchsnap-launcher",
            label: "App Launcher",
            description: "Search and launch installed applications",
            icon: "heroicons:magnifying-glass",
        }
    );
}
