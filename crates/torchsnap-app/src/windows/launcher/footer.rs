// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the launcher's footer shows: the key hints of the selected entry
//! ([`FooterState`]), or one line in their place ([`FooterLine`], ADR 11).
//! Both turn into the `HintBar` of the ui crate, which draws them.

use gpui::{OperatingSystem, SharedString};
use torchsnap_ui::layout::{HintAction, HintBar, HintItem};
use torchsnap_ui::scroll::scrollbar::ScrollbarVisibility;
use torchsnap_ui_kit::Slot;

use super::slots::{RunSlot, action_label, slot_key};
use crate::ports::launcher::Action;

/// The name of the footer in the window, which its tests find it by.
const ID: &str = "launcher-footer";

/// The line the footer shows in place of the hints, until the next key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FooterLine {
    /// Something did not work.
    Error(SharedString),
    /// The user has to do something again.
    Warning(SharedString),
}

impl FooterLine {
    /// What failed, as a `sentence` headed by the `name` of the entry or of
    /// the gadget it belongs to.
    pub(super) fn failure(name: &str, sentence: &str) -> Self {
        Self::Error(format!("{name}: {sentence}").into())
    }

    pub(super) fn bar(&self) -> HintBar {
        match self {
            Self::Error(text) => HintBar::error(ID, text.clone()),
            Self::Warning(text) => HintBar::warning(ID, text.clone()),
        }
    }
}

/// The footer for a list entry: the primary action on the left, every
/// other filled slot on the right in the order the host sent them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct FooterState {
    pub(super) primary: Option<HintItem>,
    pub(super) hints: Vec<HintItem>,
}

impl FooterState {
    /// The footer with the slot keys of `os`.
    pub(super) fn for_entry(actions: &[Action], entry_title: &str, os: OperatingSystem) -> Self {
        let hint = |action: &Action| {
            HintItem::new(slot_key(action.slot, os), action_label(action, entry_title))
                .runs(HintAction::new(RunSlot(action.slot)))
        };
        Self {
            primary: actions
                .iter()
                .find(|action| action.slot == Slot::Primary)
                .map(hint),
            hints: actions
                .iter()
                .filter(|action| action.slot != Slot::Primary)
                .map(hint)
                .collect(),
        }
    }

    /// `None` without any hint, as the card leaves out an empty footer.
    pub(super) fn bar(self) -> Option<HintBar> {
        let empty = self.primary.is_none() && self.hints.is_empty();
        (!empty).then(|| {
            HintBar::new(ID, self.primary, self.hints).scrollbars(ScrollbarVisibility::OnHover)
        })
    }
}

#[cfg(test)]
#[path = "footer_tests.rs"]
mod tests;
