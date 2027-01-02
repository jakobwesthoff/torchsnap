// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The calls of a gadget's settings page: its stats and its action buttons.

use crate::GadgetHost;
use crate::effects::UserCall;
use crate::lifecycle::find_dispatch_target;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

impl GadgetHost {
    /// The tree of a stats item of `source`'s settings page. Every gadget's
    /// tree is checked here as a display-only tree; one the host refuses is
    /// the item's error and a warning of the gadget.
    pub fn stats(
        &self,
        source: &GadgetId,
        item: &str,
    ) -> anyhow::Result<torchsnap_ui_kit::Primitive<String>> {
        use torchsnap_gadget_ui_host::{Caps, FromWire, Root};
        let tree = find_dispatch_target(&self.slots, source)?
            .gadget
            .stats(item)?;
        torchsnap_ui_kit::Primitive::from_wire(&tree, Root::Stats, &Caps::HOST).map_err(|refusal| {
            torchsnap_base::record!(
                self.console.for_gadget(source.as_str()),
                Warn,
                "gadget.ui";
                "refused the tree of the statistics \"{item}\": {refusal}"
            );
            anyhow::anyhow!("Could not show the statistics: {refusal}")
        })
    }

    /// Runs an action item of `source`'s settings page. `stamp` is that of
    /// the click on its button. The gadget's own text about a failure is a
    /// `GadgetMessage`.
    pub fn settings_action(
        &self,
        source: &GadgetId,
        item: &str,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<()> {
        let outcome = find_dispatch_target(&self.slots, source)
            .and_then(|slot| slot.gadget.settings_action(item, stamp));
        // The rest of the answer is for the launcher, which a page has none of.
        self.effects()
            .finish(source, UserCall::SettingsAction(item), outcome)
            .map(|_| ())
    }
}

#[cfg(test)]
#[path = "settings_page_tests.rs"]
mod tests;
