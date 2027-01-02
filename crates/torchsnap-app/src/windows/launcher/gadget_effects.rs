// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget's background call asks of the launcher: a request the
//! user's action started has finished, and the gadget asks to dismiss the
//! launcher or to show a line.

use gpui::App;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::host::LauncherRequest;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

use super::FooterLine;
use super::lifecycle;
use crate::services::unseen_messages;

/// Does what a background call of `gadget_id` asks, on the main thread.
/// Nothing happens while the launcher is hidden: the user has moved on, and
/// a line shown now would greet the next show.
///
/// `stamp` has to be that of the latest interaction. Any key the user pressed
/// since the gadget's request started has moved the count, and the launcher
/// then belongs to what they are doing now.
pub fn carry_out(
    gadget_id: &GadgetId,
    stamp: UserStamp,
    requests: Vec<LauncherRequest>,
    cx: &mut App,
) {
    if !lifecycle::is_visible(cx) {
        drop_requests(gadget_id, requests, "the launcher is hidden");
        return;
    }
    if stamp.value != lifecycle::interaction(cx).current() {
        drop_requests(gadget_id, requests, "the user did something since");
        return;
    }
    for request in requests {
        match request {
            LauncherRequest::Dismiss => lifecycle::dismiss(cx),
            LauncherRequest::Fail(text) => show_failure(gadget_id, text, cx),
        }
    }
}

/// Records what the launcher does not do, and why.
fn drop_requests(gadget_id: &GadgetId, requests: Vec<LauncherRequest>, why: &str) {
    if requests.contains(&LauncherRequest::Dismiss) {
        log::debug!(gadget:% = gadget_id; "Dropped the dismiss effect: {why}");
    }
    let messages = requests.into_iter().filter_map(|request| match request {
        LauncherRequest::Fail(text) => Some(text),
        LauncherRequest::Dismiss => None,
    });
    unseen_messages::record_messages(gadget_id, messages, why);
}

/// The name the launcher heads a gadget's line with: its display name, or
/// its id when the gadgets model does not know it.
pub(super) fn gadget_name(gadget_id: &GadgetId, cx: &App) -> String {
    lifecycle::services(cx)
        .gadgets
        .read(cx)
        .gadgets()
        .iter()
        .find(|gadget| &gadget.id == gadget_id)
        .map(|gadget| gadget.name.clone())
        .unwrap_or_else(|| gadget_id.to_string())
}

/// The footer line of the launcher, headed by the gadget's name.
fn show_failure(gadget_id: &GadgetId, text: String, cx: &mut App) {
    let name = gadget_name(gadget_id, cx);
    let Some(window) = lifecycle::launcher_window(cx) else {
        // A dismiss before the failure in the same call took the window.
        unseen_messages::record_messages(gadget_id, [text], "the launcher is hidden");
        return;
    };
    let line = FooterLine::from_gadget(&name, &text);
    torchsnap_ui::released::ignore_released(
        window.update(cx, |launcher, _, cx| launcher.show_footer(line, cx)),
    );
}
