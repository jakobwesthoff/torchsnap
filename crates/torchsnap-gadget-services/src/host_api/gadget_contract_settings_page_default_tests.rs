// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host_api::user_stamp::UserStamp;
use std::sync::LazyLock;
use torchsnap_gadget_manifest::test_support::gid;

/// A gadget without a settings page of its own.
struct PlainGadget;

impl ErasedSearch for PlainGadget {
    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for PlainGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("plain-gadget"));
        &ID
    }
}

#[test]
fn a_gadget_without_page_items_answers_each_item_with_an_error_naming_it() {
    let stats = PlainGadget.stats("stats").expect_err("no statistics");
    assert_eq!(
        format!("{stats:#}"),
        "the gadget has no statistics \"stats\""
    );
    let action = PlainGadget
        .settings_action("clear", None)
        .expect_err("no action");
    assert_eq!(format!("{action:#}"), "the gadget has no action \"clear\"");
    let action = PlainGadget
        .settings_action("clear", None)
        .expect_err("no action");
    assert_eq!(format!("{action:#}"), "the gadget has no action \"clear\"");
}
