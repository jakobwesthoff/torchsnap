// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Publishing the gadget's catalog.
//!
//! A gadget declares its catalog with [`Gadget::catalog`]; the host keeps
//! the list it was last sent and matches it against every query itself.
//! The SDK asks the gadget at the end of every call that could have
//! changed its value, and publishes only a list that differs from the one
//! it sent last, so a call that changed nothing costs no host call.

use std::cell::{Cell, RefCell};

use torchsnap_gadget_ui::model;
use torchsnap_gadget_ui::wire::TreeJson;

use crate::catalog_import;
use crate::{Gadget, data, runtime};

thread_local! {
    /// The tree the host holds, or `None` when this instance published
    /// nothing yet.
    static PUBLISHED: RefCell<Option<TreeJson>> = const { RefCell::new(None) };
    /// Set by every call that leased the gadget's value mutably.
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    /// Why the host refused the last catalog, so a refusal that repeats is
    /// not written again. `None` when it took that catalog.
    static REFUSAL: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The gadget's value may have changed, so its catalog may have too.
pub(crate) fn mark_dirty() {
    DIRTY.with(|dirty| dirty.set(true));
}

/// A new instance on the host holds no catalog yet.
pub(crate) fn forget_published() {
    PUBLISHED.with(|published| *published.borrow_mut() = None);
    REFUSAL.with(|refusal| *refusal.borrow_mut() = None);
}

/// The tree of a catalog without an entry, which clears what the host holds.
fn empty_catalog() -> TreeJson {
    model::encode_catalog::<()>(&[], |_| Ok(String::new())).tree
}

/// Publish the catalog if the call that ends now may have changed it and
/// it differs from the list the host holds.
pub(crate) fn sync<G: Gadget>() {
    if !DIRTY.with(|dirty| dirty.replace(false)) {
        return;
    }
    // A call that cannot reach the gadget has written its own warn.
    let Ok(entries) = runtime::catalog::<G>() else {
        return;
    };
    let host_holds_none = PUBLISHED.with(|published| {
        published
            .borrow()
            .as_ref()
            .is_none_or(|tree| *tree == empty_catalog())
    });
    if entries.is_empty() && host_holds_none {
        return;
    }
    let encoded = model::encode_catalog(&entries, data::encode);
    for dropped in &encoded.dropped {
        crate::warn!(
            key = dropped.key.as_str();
            "Dropped the catalog entry `{}`: {}", dropped.key, dropped.error
        );
    }
    if encoded.cut > 0 {
        crate::warn!(
            cut = u64::try_from(encoded.cut).unwrap_or(u64::MAX);
            "Left out {} entries of the catalog: they are past the host's limit of {}",
            encoded.cut,
            torchsnap_gadget_ui::limits::MAX_CATALOG_ENTRIES
        );
    }
    let unchanged = PUBLISHED.with(|published| published.borrow().as_ref() == Some(&encoded.tree));
    if unchanged {
        return;
    }
    let outcome = catalog_import::publish(&crate::tree::to_wit(encoded.tree.clone()));
    // A catalog the host refused leaves its previous list in place, so what
    // the SDK holds as published stays what the host holds: the refused
    // list differs from it and goes out again after the next call that may
    // have changed it, and a later empty list still replaces the old one.
    if outcome.accepted {
        PUBLISHED.with(|published| *published.borrow_mut() = Some(encoded.tree));
    }
    let refusal = (!outcome.accepted).then(|| {
        outcome
            .reason
            .unwrap_or_else(|| "no reason given".to_owned())
    });
    let last_refusal = REFUSAL.with(|last| last.replace(refusal.clone()));
    if let Some(reason) = refusal
        && last_refusal.as_ref() != Some(&reason)
    {
        crate::warn!(
            "Could not publish the catalog, so the host keeps the entries it had: {reason}"
        );
    }
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;
