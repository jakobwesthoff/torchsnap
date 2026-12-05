// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Where a gadget's start can be held or cut
//
// A start passes through a few windows that decide whether a cut of
// the gadget (the user turns it off) ends it cleanly: before the
// instance exists, while the database migrates, while the component
// is instantiated under the instance lock, after the guest's `start`
// and after the last guest call of the start. The bridge tells a
// `StartProbe` when it reaches each of them. The app runs with
// `Unobserved`; a test installs a probe that blocks or cuts there.
// =========================================================

use std::sync::Arc;

use crate::bridge::WasmGadgetBridge;
use crate::runtime::requests::RequestTable;

/// Told where a gadget's start and its searches have got to. Every
/// method runs on the thread that does the work, at the point its name
/// gives, and may block it.
pub(crate) trait StartProbe: Send + Sync {
    /// `enable()` checked the gadget's API and has not built an instance.
    fn before_instance(&self, _bridge: &WasmGadgetBridge) {}

    /// The start looked at its abort flag and is about to open the
    /// database, whose migrations run next.
    fn before_database(&self, _bridge: &WasmGadgetBridge) {}

    /// `ensure_instance` holds the instance lock and has not
    /// instantiated the component.
    fn instantiating(&self) {}

    /// An instance was built and `requests` is its request table.
    fn instance_built(&self, _requests: &Arc<RequestTable>) {}

    /// The guest's `start` returned.
    fn after_guest_start(&self, _bridge: &WasmGadgetBridge) {}

    /// The start made its last guest call and opened the lane.
    fn after_start(&self, _bridge: &WasmGadgetBridge) {}

    /// A search of an instance compared its order with the newest one
    /// and has not yet waited for the store.
    fn search_registered(&self) {}
}

/// Nobody watches.
pub(crate) struct Unobserved;

impl StartProbe for Unobserved {}
