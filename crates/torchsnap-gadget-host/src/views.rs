// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sessions of the views a gadget has open.

use crate::GadgetHost;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use torchsnap_gadget_manifest::{EntryRef, GadgetId, ItemId};
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

impl GadgetHost {
    /// The prefix `gadget`'s view `view` declares, while the gadget runs.
    /// Whether it routes to the view is `route`'s to say: another gadget
    /// may hold the same prefix.
    pub fn view_prefix(&self, gadget: &GadgetId, view: &str) -> Option<String> {
        let slot = self.active_slot(gadget)?;
        slot.gadget
            .views()
            .iter()
            .find(|info| info.name == view)
            .and_then(|info| info.prefix.clone())
    }

    /// The sessions of the running gadget `gadget`.
    fn sessions_of(
        &self,
        gadget: &GadgetId,
    ) -> Option<Arc<dyn torchsnap_gadget_services::host_api::views::ViewSessions>> {
        let slot = self.active_slot(gadget)?;
        slot.gadget.view_sessions()
    }

    /// Open the view `request.view` of `gadget`. Its messages go to `sink`.
    /// In memory: the gadget's lane runs the guest call.
    pub fn open_view(
        &self,
        gadget: &GadgetId,
        request: torchsnap_gadget_services::host_api::views::OpenView,
        sink: torchsnap_gadget_services::host_api::views::ViewSink,
    ) -> Result<
        torchsnap_gadget_services::host_api::views::SessionId,
        torchsnap_gadget_services::host_api::views::OpenRefused,
    > {
        use torchsnap_gadget_services::host_api::views::OpenRefused;
        let slot = self.active_slot(gadget).ok_or(OpenRefused::Closed)?;
        // A run that ends gives up its sessions before the views it listed,
        // so the sessions are asked for first.
        let sessions = slot.gadget.view_sessions().ok_or(OpenRefused::Closed)?;
        if !slot
            .gadget
            .views()
            .iter()
            .any(|view| view.name == request.view)
        {
            // A gadget describes its views while it starts.
            return Err(if slot.running.load(Ordering::SeqCst) {
                OpenRefused::NoSuchView(request.view)
            } else {
                OpenRefused::Closed
            });
        }
        sessions.open(request, sink)
    }

    /// Queue `event` for `gadget`'s session. Returns its `seq`, `None` when
    /// the session is not open.
    pub fn send_view(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        event: torchsnap_gadget_services::host_api::views::UiEvent,
        stamp: Option<UserStamp>,
    ) -> Option<u64> {
        self.sessions_of(gadget)?.send(session, event, stamp)
    }

    /// Run the action in `slot` of the stop at `path` of `gadget`'s session
    /// tree `version`, as the user asked at `stamp`. `false` when it was
    /// dropped: the session, the version or the action is gone. A run
    /// action of an item counts as a use of it for the view's frecency,
    /// written off the caller's thread.
    pub fn activate_view(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        version: u64,
        path: &str,
        slot: Slot,
        stamp: UserStamp,
    ) -> bool {
        let Some(sessions) = self.sessions_of(gadget) else {
            return false;
        };
        let Some(activated) = sessions.activate(session, version, path, slot, stamp) else {
            return false;
        };
        let views = self
            .slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget)
            .map(|slot| slot.gadget.views());
        let records = views
            .iter()
            .flat_map(|views| views.iter())
            .find(|view| view.name == activated.view)
            .is_some_and(|view| view.record_frecency);
        // By the view alone: the items of the clipboard history are named
        // by what was copied.
        torchsnap_base::record!(
            self.console.for_gadget(gadget.as_str()),
            Debug,
            "gadget.execute",
            view = activated.view.as_str(),
            slot = format!("{slot:?}");
            "Ran an item of the view {}", activated.view
        );
        if let Some(key) = view_frecency_key(&activated, slot, records) {
            let frecency = Arc::clone(&self.frecency);
            let entry = EntryRef::new(gadget.clone(), key);
            torchsnap_base::runtime::spawn_blocking(move || frecency.record(&entry));
        }
        true
    }

    /// The launcher painted `gadget`'s session tree `version`.
    pub fn report_view_painted(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        version: u64,
    ) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.report_painted(session, version);
        }
    }

    /// The launcher shows `excerpt` of `gadget`'s session's collection, as
    /// [`torchsnap_gadget_services::host_api::views::ViewSessions::want_excerpt`] takes it.
    pub fn want_view_excerpt(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        excerpt: torchsnap_gadget_services::host_api::views::CollectionExcerpt,
    ) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.want_excerpt(session, excerpt);
        }
    }

    /// Open link `index`, in reading order, of the markdown at `path` of
    /// `gadget`'s session tree `version`, as the user asked at `stamp`.
    /// What it opens, or why not.
    pub fn open_view_link(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        version: u64,
        path: &str,
        index: usize,
        stamp: UserStamp,
    ) -> Result<
        torchsnap_gadget_ui::link::ValidLink,
        torchsnap_gadget_services::host_api::views::LinkRefused,
    > {
        self.sessions_of(gadget)
            .ok_or(torchsnap_gadget_services::host_api::views::LinkRefused::NotOpen)?
            .open_link(session, version, path, index, stamp)
    }

    /// The user closed the overlay at `path` of `gadget`'s session tree
    /// `version` without one of its actions, at `stamp`. `true` when its
    /// dismiss command was queued.
    pub fn dismiss_view_overlay(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        version: u64,
        path: &str,
        stamp: UserStamp,
    ) -> bool {
        self.sessions_of(gadget)
            .and_then(|sessions| sessions.dismiss(session, version, path, stamp))
            .is_some()
    }

    /// End `gadget`'s session.
    pub fn close_view(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
    ) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.close(session);
        }
    }
}

/// The frecency key a view activation is recorded under, the view's name
/// and the item's key under the gadget's id, so a view item never shares
/// a key with one of the gadget's rows. Only a view that asks for it
/// records, only an item's action counts, and opening its settings
/// inspects the item rather than using it.
pub(crate) fn view_frecency_key(
    activated: &torchsnap_gadget_services::host_api::views::Activated,
    slot: Slot,
    records: bool,
) -> Option<ItemId> {
    if !records || slot == Slot::OpenSettings {
        return None;
    }
    let key = activated.item_key.as_ref()?;
    Some(ItemId::new(format!("view:{}:{key}", activated.view)))
}

#[cfg(test)]
#[path = "views_tests.rs"]
mod tests;
