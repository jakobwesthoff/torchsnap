// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The effects of a gadget's background calls that reach the launcher: a
//! request the user's action started has finished, and the gadget asks to
//! dismiss the launcher or to show a line.

use gpui::App;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::commands::types::Effect;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

use super::FooterLine;
use super::lifecycle;
use crate::services::unseen_messages;

/// Acts on the effects of a background call of `gadget_id`, on the main
/// thread. Nothing happens while the launcher is hidden: the user has
/// moved on, and a line shown now would greet the next show.
///
/// A `dismiss` and a `show-message` need the stamp of the latest
/// interaction. Any key the user pressed since the gadget's request
/// started has moved the count, and the launcher then belongs to what
/// they are doing now.
pub fn apply(
    gadget_id: &GadgetId,
    stamp: Option<UserStamp>,
    mut effects: Vec<Effect>,
    cx: &mut App,
) {
    if !lifecycle::is_visible(cx) {
        unseen_messages::drop_messages(gadget_id, &mut effects, "the launcher is hidden");
        if effects.is_empty() {
            return;
        }
        log::debug!(gadget:% = gadget_id; "Dropped the effects of a call: the launcher is hidden");
        return;
    }
    let latest = lifecycle::interaction(cx).current();
    let current = stamp.is_some_and(|stamp| stamp.value == latest);
    if !current {
        unseen_messages::drop_messages(gadget_id, &mut effects, "the user did something since");
    }
    for effect in effects {
        match effect {
            Effect::Dismiss if current => lifecycle::dismiss(cx),
            Effect::ShowMessage(text) => show_message(gadget_id, text, cx),
            Effect::Dismiss => {
                log::debug!(
                    gadget:% = gadget_id, effect = effect.name(); "Dropped the {} effect: the user did something since",
                    effect.name()
                );
            }
            other => log::warn!(
                gadget:% = gadget_id, effect = other.name(); "Dropped the {} effect: the launcher takes no such effect of a background call",
                other.name()
            ),
        }
    }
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
fn show_message(gadget_id: &GadgetId, text: String, cx: &mut App) {
    let name = gadget_name(gadget_id, cx);
    let Some(window) = lifecycle::launcher_window(cx) else {
        // A dismiss before the message in the same call took the window.
        let mut unseen = vec![Effect::ShowMessage(text)];
        unseen_messages::drop_messages(gadget_id, &mut unseen, "the launcher is hidden");
        return;
    };
    let line = FooterLine::from_gadget(&name, &text);
    torchsnap_ui::released::ignore_released(
        window.update(cx, |launcher, _, cx| launcher.show_footer(line, cx)),
    );
}
