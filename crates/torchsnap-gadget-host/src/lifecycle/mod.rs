// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether a gadget runs: its start, its switch, what follows a crash and
//! the quit of the app.

pub(crate) mod crash;
pub(crate) mod quit;
mod slot;
pub(crate) mod start_stop;

pub(crate) use slot::{
    BundledDevIds, GadgetSlot, SlotChange, SlotLinks, build_slot, find_dispatch_target,
};
