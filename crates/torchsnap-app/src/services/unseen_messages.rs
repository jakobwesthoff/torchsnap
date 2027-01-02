// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The record of what a gadget said when no window shows it any more. Its
//! text is then only in the developer console and the log file.

use torchsnap_base::console::urls_without_secrets;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::commands::types::Effect;

use crate::ports::launcher::ViewMessage;

/// Takes the messages out of `effects` and records them, as `why` says that
/// nobody sees them.
pub fn drop_messages(gadget: &GadgetId, effects: &mut Vec<Effect>, why: &str) {
    let messages = effects
        .extract_if(.., |effect| matches!(effect, Effect::Fail(_)))
        .filter_map(|effect| match effect {
            Effect::Fail(text) => Some(text),
            _ => None,
        });
    record_messages(gadget, messages, why);
}

/// Records the messages of one call that nobody sees. One record per call
/// keeps a gadget that talks in a loop from filling the log.
pub fn record_messages(gadget: &GadgetId, messages: impl IntoIterator<Item = String>, why: &str) {
    let mut messages = messages.into_iter();
    let Some(first) = messages.next() else {
        return;
    };
    let count = 1 + messages.count();
    let text = urls_without_secrets(&first);
    log::warn!(
        gadget:% = gadget, count = count, text = text.as_str();
        "Dropped a message of the gadget, {count} in all: {why}. It said: {text}"
    );
}

/// Records what the user would have read of `message`, which reached a
/// window that no longer shows its view.
pub fn record_view_message(gadget: &GadgetId, message: ViewMessage, why: &str) {
    let failure = match message {
        ViewMessage::Update {
            failed,
            mut effects,
            ..
        } => {
            drop_messages(gadget, &mut effects, why);
            failed
        }
        ViewMessage::Failed { reason, .. } => Some(reason),
        ViewMessage::Ended { .. } => None,
    };
    if let Some(reason) = failure {
        let text = urls_without_secrets(&reason);
        log::warn!(
            gadget:% = gadget, text = text.as_str();
            "Dropped the failure of a view: {why}. It said: {text}"
        );
    }
}
