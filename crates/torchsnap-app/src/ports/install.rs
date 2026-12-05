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
use std::path::{Path, PathBuf};
use torchsnap_core::wasm::manifest::GadgetId;

use futures::stream::BoxStream;
use torchsnap_install::InstallOrigin;
use torchsnap_install::InstallRequestId;
use torchsnap_install::InstallRequestView;
use torchsnap_install::PendingGadget;

use super::PortError;

/// What changed in core's install state. Each item carries the whole new
/// value, so a model that missed one still ends on the latest.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallChange {
    /// The install queue: every request in arrival order.
    Queue(Vec<InstallRequestView>),
    /// The changes that apply after a restart, keyed by gadget id.
    Pending(HashMap<GadgetId, PendingGadget>),
}

pub trait InstallPort: Send + Sync + 'static {
    /// The install queue now. Empty until core started it.
    fn queue(&self) -> Vec<InstallRequestView>;

    /// The changes that apply after a restart, keyed by gadget id.
    fn pending(&self) -> HashMap<GadgetId, PendingGadget>;

    /// The queue and the pending changes, each now and after every
    /// change. Callers subscribe before their first `queue` or `pending`
    /// call, so a change in between is on the stream.
    fn changes(&self) -> BoxStream<'static, InstallChange>;

    /// Removes a user gadget at the next start. Does file work: blocks.
    fn uninstall(&self, id: &GadgetId) -> Result<(), PortError>;

    /// The id of the gadget whose archive `path` is, when `path` is
    /// exactly `<gadgets directory>/<id>.torchsnap` with a valid id: the
    /// archives of failed loads that `uninstall_unloaded` may remove.
    /// Looks at the path only, so a view may ask while it draws.
    fn unloaded_gadget_id(&self, path: &Path) -> Option<GadgetId>;

    /// Removes the gadget whose archive at `path` did not load, at the
    /// next start. Refused when a loaded gadget has the id or a change
    /// for it waits. Does file work: blocks.
    fn uninstall_unloaded(&self, path: &Path) -> Result<(), PortError>;

    /// Takes back the install, replace or uninstall of `id` made since
    /// start. Does file work: blocks.
    fn undo(&self, id: &GadgetId) -> Result<(), PortError>;

    /// Queues the archives at `paths`, absolute, and starts staging
    /// them. A path that is no `.torchsnap` file is ignored; the same
    /// file queued twice shows one review. Does file work: blocks.
    fn submit(&self, paths: &[PathBuf], origin: InstallOrigin);

    /// Installs the ready request `id`. The result of the install shows
    /// in `pending`; a refusal also leaves the request failed in the
    /// queue, with the reason. Does file work: blocks.
    fn confirm(&self, id: &InstallRequestId) -> Result<(), PortError>;

    /// Drops the request `id` without installing it. Does file work:
    /// blocks.
    fn dismiss(&self, id: &InstallRequestId) -> Result<(), PortError>;

    /// Leaves the marker that reopens Settings on the Gadgets page, then
    /// starts the app again once this process has exited. The caller
    /// quits after an `Ok`. Starts a process: blocks.
    fn restart_to_apply(&self) -> Result<(), PortError>;
}
