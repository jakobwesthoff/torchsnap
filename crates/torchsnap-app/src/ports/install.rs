// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `InstallPort`, the install model's way into core's install queue and
//! the changes that wait for a restart.
//!
//! Installing, uninstalling and undoing take effect after a restart:
//! core's set of loaded gadgets is frozen after start. A model that
//! shows the result therefore reads `pending`, not the gadget list.

use std::collections::HashMap;

use futures::stream::BoxStream;
use torchsnap_core::gadget_install::InstallRequestView;
use torchsnap_core::gadget_install::PendingGadget;

use super::PortError;

/// What changed in core's install state. Each item carries the whole new
/// value, so a model that missed one still ends on the latest.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallChange {
    /// The install queue: every request in arrival order.
    Queue(Vec<InstallRequestView>),
    /// The changes that apply after a restart, keyed by gadget id.
    Pending(HashMap<String, PendingGadget>),
}

pub trait InstallPort: Send + Sync + 'static {
    /// The install queue now. Empty until core started it.
    fn queue(&self) -> Vec<InstallRequestView>;

    /// The changes that apply after a restart, keyed by gadget id.
    fn pending(&self) -> HashMap<String, PendingGadget>;

    /// The queue and the pending changes, each now and after every
    /// change. Callers subscribe before their first `queue` or `pending`
    /// call, so a change in between is on the stream.
    fn changes(&self) -> BoxStream<'static, InstallChange>;

    /// Removes a user gadget at the next start. Does file work: blocks.
    fn uninstall(&self, id: &str) -> Result<(), PortError>;

    /// Takes back the install, replace or uninstall of `id` made since
    /// start. Does file work: blocks.
    fn undo(&self, id: &str) -> Result<(), PortError>;
}
