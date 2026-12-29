// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget gets from the contract without saying anything.

use super::*;
use std::sync::LazyLock;
use torchsnap_gadget_manifest::test_support::gid;

/// A gadget that overrides nothing it may leave out.
struct PlainGadget;

impl Search for PlainGadget {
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
fn a_gadget_without_a_catalog_lists_no_entries() {
    assert!(PlainGadget.entries().is_empty());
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
}

#[test]
fn gadget_has_no_settings_page_unless_it_declares_one() {
    assert_eq!(PlainGadget.settings_page(), None);
}

#[test]
fn a_gadget_without_shortcuts_answers_a_press_with_no_outcome() {
    assert_eq!(
        PlainGadget.handle_shortcut("open", None).expect("answers"),
        NativeOutcome::none()
    );
}

#[test]
fn cutting_the_calls_of_a_gadget_that_keeps_no_calls_changes_nothing() {
    PlainGadget.abort_calls();
    assert!(PlainGadget.enable().is_ok(), "the gadget keeps working");
}

#[test]
fn a_gadget_message_is_its_text_and_an_error_in_a_chain() {
    let message = GadgetMessage("the key is missing".into());
    assert_eq!(message.to_string(), "the key is missing");

    let chain = anyhow::Error::new(message).context("enable the gadget");
    let found = torchsnap_base::error::find_source::<GadgetMessage>(chain.as_ref())
        .expect("the message is in the chain");
    assert_eq!(found.0, "the key is missing");
}
