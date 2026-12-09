// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ids built from literals for the fakes and the tests. A literal that
//! breaks the id rule fails the test that wrote it.

use torchsnap_gadget_runtime::manifest::{EntryRef, GadgetId, ItemId};

/// The gadget id `id`.
pub fn gid(id: &str) -> GadgetId {
    GadgetId::new(id).expect("the test's gadget id follows the id rule")
}

/// The entry `item` of the gadget `gadget`.
pub fn address(gadget: &str, item: &str) -> EntryRef {
    EntryRef::new(gid(gadget), ItemId::new(item))
}
