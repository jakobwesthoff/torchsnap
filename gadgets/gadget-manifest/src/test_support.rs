// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ids built from literals, for tests. A literal that breaks the id rule
//! fails the test that wrote it.

use crate::{EntryRef, GadgetId, ItemId};

/// The gadget id `id`.
pub fn gid(id: &str) -> GadgetId {
    GadgetId::new(id).expect("the test's gadget id follows the id rule")
}

/// The entry `item` of the gadget `gadget`.
pub fn entry(gadget: &str, item: &str) -> EntryRef {
    EntryRef::new(gid(gadget), ItemId::new(item))
}
