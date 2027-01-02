// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Running the action of a row or of the inline view, and recording its use.

use crate::GadgetHost;
use crate::effects::UserCall;
use crate::lifecycle::find_dispatch_target;
use crate::search::CurrentSearch;
use torchsnap_base::console::{Level, urls_without_secrets};
use torchsnap_gadget_manifest::{EntryRef, GadgetId, ItemId};
use torchsnap_gadget_services::host_api::commands::types::{ActionAnswer, NothingRan};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

impl GadgetHost {
    /// Run the action in `slot` of `entry`: hand its command to the gadget
    /// that owns the entry.
    ///
    /// Tokio runtime precondition: callers must invoke this from a
    /// thread that has a current Tokio runtime (a worker or a
    /// `spawn_blocking` task on a multi-thread runtime). A thread
    /// without a runtime, such as the main thread, does **not** satisfy
    /// this precondition: its caller wraps the call in
    /// `tokio::task::spawn_blocking`.
    ///
    /// `stamp` is the user interaction behind the call (the key press that
    /// ran the action); the gadget lends it to the requests the action
    /// starts.
    pub fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<ActionAnswer> {
        let EntryRef {
            gadget: source,
            item: item_id,
        } = entry;
        let command = match resolve_and_record_use(&self.current, &self.frecency, entry, slot) {
            Ok(command) => {
                if slot != Slot::OpenSettings && !records_use(item_id) {
                    torchsnap_base::record!(
                        self.console.for_gadget(source.as_str()),
                        Warn,
                        "gadget.execute",
                        entry = urls_without_secrets(item_id.as_str());
                        "Did not record the use of the entry {}: the prefix `view:` of a key is reserved for the items of views", urls_without_secrets(item_id.as_str())
                    );
                }
                command
            }
            Err(NothingRan::Gone) => {
                torchsnap_base::record!(
                    self.console.for_gadget(source.as_str()),
                    Debug,
                    "gadget.execute",
                    entry = urls_without_secrets(item_id.as_str());
                    "Ran nothing: the entry {} is not among the rows of the search, as a refresh may have taken it off", urls_without_secrets(item_id.as_str())
                );
                return Ok(ActionAnswer::NothingRan(NothingRan::Gone));
            }
            Err(NothingRan::EmptySlot) => {
                torchsnap_base::record!(
                    self.console.for_gadget(source.as_str()),
                    Error,
                    "gadget.execute",
                    entry = urls_without_secrets(item_id.as_str()),
                    slot = format!("{slot:?}");
                    "Ran nothing: the entry {} has no action in slot {slot:?} (bug: the UI should only offer filled slots)", urls_without_secrets(item_id.as_str())
                );
                return Ok(ActionAnswer::NothingRan(NothingRan::EmptySlot));
            }
        };

        // Read before the command runs, which may replace the rows.
        let title = self
            .console
            .wants(Level::Debug)
            .then(|| self.current.title(entry))
            .flatten();
        let call = UserCall::Entry {
            item: item_id,
            slot,
        };
        let answer = self.run_command(source, call, &command, stamp)?;
        if let Some(title) = title {
            torchsnap_base::record!(
                self.console.for_gadget(source.as_str()),
                Debug,
                "gadget.execute",
                entry = urls_without_secrets(item_id.as_str()),
                slot = format!("{slot:?}");
                "Ran the entry {}", urls_without_secrets(&title)
            );
        }
        Ok(answer)
    }

    /// Hand the `command` of `call` to `source`'s gadget and carry out what
    /// it answers. That the gadget is off or unknown is a failure of the call
    /// like any other.
    fn run_command(
        &self,
        source: &GadgetId,
        call: UserCall<'_>,
        command: &str,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<ActionAnswer> {
        let outcome = find_dispatch_target(&self.slots, source)
            .and_then(|slot| slot.gadget.execute(command, stamp));
        self.effects().finish(source, call, outcome)
    }

    /// Run the action in `slot` of the inline view `(source, key, serial)`:
    /// hand its command to the gadget that drew it. A view that is no
    /// longer the one on screen runs nothing, quietly: the key press meant
    /// an earlier view.
    ///
    /// The Tokio runtime precondition of [`GadgetHost::execute`] holds
    /// here too, and `stamp` is the user interaction behind the call.
    pub fn execute_inline(
        &self,
        source: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<ActionAnswer> {
        let command = match self.current.inline_command(source, key, serial, slot) {
            Ok(command) => command,
            Err(NothingRan::Gone) => {
                torchsnap_base::record!(
                    self.console.for_gadget(source.as_str()),
                    Debug,
                    "gadget.execute",
                    entry = key;
                    "Ran nothing: the inline view {key} is not the one on screen any more"
                );
                return Ok(ActionAnswer::NothingRan(NothingRan::Gone));
            }
            Err(NothingRan::EmptySlot) => {
                torchsnap_base::record!(
                    self.console.for_gadget(source.as_str()),
                    Error,
                    "gadget.execute",
                    entry = key,
                    slot = format!("{slot:?}");
                    "Ran nothing: the inline view {key} has no action in slot {slot:?} (bug: the UI should only offer filled slots)"
                );
                return Ok(ActionAnswer::NothingRan(NothingRan::EmptySlot));
            }
        };
        let answer =
            self.run_command(source, UserCall::InlineView { key, slot }, &command, stamp)?;
        torchsnap_base::record!(
            self.console.for_gadget(source.as_str()),
            Debug,
            "gadget.execute",
            entry = key,
            slot = format!("{slot:?}");
            "Ran an action of the inline view {key}"
        );
        Ok(answer)
    }
}

/// Whether a use of the result row `item_id` is recorded. The prefix
/// `view:` belongs to the items of views, which are recorded as
/// `view:<view>:<key>`, so a row whose key starts with it would count for
/// the item of a view of that name.
fn records_use(item_id: &ItemId) -> bool {
    !torchsnap_gadget_services::host_api::frecency::is_view_item(item_id.as_str())
}

/// Resolve the command in `slot` of the entry on screen and record the
/// selection for frecency. Recording happens before the gadget runs
/// the command, so a use counts even when the action fails. An
/// unresolved action ran nothing, and opening an entry's settings
/// inspects it rather than using it, so neither is recorded.
fn resolve_and_record_use(
    current: &CurrentSearch,
    frecency: &FrecencyStore,
    entry: &EntryRef,
    slot: Slot,
) -> Result<String, NothingRan> {
    let command = current.command(entry, slot)?;
    if slot != Slot::OpenSettings && records_use(&entry.item) {
        frecency.record(entry);
    }
    Ok(command)
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
