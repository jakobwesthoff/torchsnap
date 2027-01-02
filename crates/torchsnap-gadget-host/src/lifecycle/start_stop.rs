// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget lifecycle
//
// Starting a gadget, applying a change of its stored
// `enabled.<id>` setting, and retrying a gadget that does not run.
// What these steps have to say about a gadget lives in `gadget_status`.
// =========================================================

use crate::GadgetHost;
use std::sync::atomic::{AtomicBool, Ordering};
use torchsnap_base::settings::enabled_key;
use torchsnap_gadget_manifest::GadgetId;

use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, GadgetMessage};
use torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore;
use torchsnap_gadget_services::images::image_pool::ImagePool;

/// Start `gadget` and keep its failure, if any. Returns whether
/// `enable()` failed.
///
/// No record is written here: `enable()` writes the one Error of its
/// failure, where the cause is known.
///
/// A retry in flight is not a failure, so the earlier record goes
/// before `enable()` runs. A failure is recorded only while the
/// gadget is still meant to run. While `enable()` runs, only the crash
/// hook clears `active`, as a change of the user waits for the
/// `lifecycle` lock that the start holds.
pub(super) fn enable_gadget(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    status: &GadgetStatusStore,
) -> bool {
    let id = gadget.id();
    status.starting(id);

    let Err(e) = gadget.enable() else {
        return false;
    };
    if active
        .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        status.failed_to_start(id, shown_reason(&e));
    }
    true
}

/// What Settings show for a failed `enable()`: the gadget's own
/// message when the chain carries one, otherwise the whole chain.
fn shown_reason(error: &anyhow::Error) -> String {
    match error.downcast_ref::<GadgetMessage>() {
        Some(message) => message.0.clone(),
        None => format!("{error:#}"),
    }
}

/// Start `gadget` and remember that it runs. `running` says that
/// `enable()` returned and no `disable()` or crash followed; `active`
/// only says the gadget is meant to run, and is already set before the
/// first start. A gadget switched off, or turned off by a crash, while
/// `enable()` ran is not running. A crash the host restarts after leaves
/// `active` set, so `running` may come out set for an instance that is
/// gone; the slot's `restart_due` says so. Returns whether `enable()`
/// failed.
pub(crate) fn start_gadget(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    status: &GadgetStatusStore,
) -> bool {
    start_with(gadget, active, running, status, || {})
}

/// [`start_gadget`] with a step that runs once `running` is set, for a
/// test to put a crash exactly there.
fn start_with(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    status: &GadgetStatusStore,
    after_enable: impl FnOnce(),
) -> bool {
    let failed = enable_gadget(gadget, active, status);
    if failed {
        return true;
    }

    // `running` is set before `active` is read. A crash that turns the
    // gadget off clears both, so a crash after the store is seen by the
    // read, and a crash before it has cleared `active` already. Reading
    // first would leave a window in which the store puts `running` back
    // after the crash cleared it. A crash the host restarts after is left
    // to `GadgetSlot::restart_due`.
    running.store(true, Ordering::SeqCst);
    after_enable();
    if !active.load(Ordering::SeqCst) {
        running.store(false, Ordering::SeqCst);
    }
    false
}

/// [`start_gadget`] for a gadget that did not run: it starts without what
/// an earlier run left to say and with its places in the image pool free.
pub(crate) fn start_anew(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    status: &GadgetStatusStore,
    // Where a start frees the places the gadget's hung decodes held.
    pool: &ImagePool,
) -> bool {
    status.turned_on(gadget.id());
    // The pool first, so a note it brings up to date after the start finds
    // no hung decode in the gadget's places.
    pool.gadget_started(gadget.id());
    status.clear_host_notes_on_start(gadget.id());
    start_gadget(gadget, active, running, status)
}

/// Apply a change of the stored `enabled.<id>` setting to the gadget:
/// turning it on starts a gadget that does not run, turning a running
/// gadget off stops it. A gadget that is off is not failed, whether or not
/// it started. Turning a crashed gadget on drops the note of its crash, and
/// a gadget that starts or stops starts over without the problems it
/// reported.
pub(crate) fn apply_enabled_setting(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    status: &GadgetStatusStore,
    // Where a start frees the places the gadget's hung decodes held.
    pool: &ImagePool,
    new_enabled: bool,
) {
    active.store(new_enabled, Ordering::SeqCst);
    if new_enabled {
        if !running.load(Ordering::SeqCst) {
            start_anew(gadget, active, running, status, pool);
        }
    } else {
        if running.swap(false, Ordering::SeqCst) {
            gadget.disable();
        }
        status.turned_off(gadget.id());
    }
}

/// Whether Retry may start a gadget, given its stored `enabled.<id>`
/// value: only while the user has it turned on. Retry starts a gadget
/// that failed or crashed; it never overrides the switch.
fn retry_allowed(stored: Option<&serde_json::Value>) -> anyhow::Result<()> {
    match stored {
        Some(serde_json::Value::Bool(true)) => Ok(()),
        _ => anyhow::bail!("the gadget is turned off"),
    }
}

/// Retry a gadget's start: `stored` reads its `enabled.<id>` setting,
/// `dispatch` delivers a switch value the way a settings change does.
///
/// The stored setting is read again afterwards: when the user turned
/// the gadget off between the first read and the dispatch, the `true`
/// dispatched here would otherwise leave a gadget running whose switch
/// is off.
pub(crate) fn retry_with(
    stored: impl Fn() -> Option<serde_json::Value>,
    dispatch: impl Fn(bool),
) -> anyhow::Result<()> {
    retry_allowed(stored().as_ref())?;

    dispatch(true);

    if retry_allowed(stored().as_ref()).is_err() {
        dispatch(false);
    }
    Ok(())
}

impl GadgetHost {
    /// Start a gadget again that failed to start or that its crashes turned
    /// off, the way switching it on does (`retry_with`). Blocks while
    /// `enable()` runs, unless another change to the gadget is being
    /// delivered: then it returns at once, and that delivery starts the
    /// gadget once it is done.
    pub fn retry_enable(&self, gadget_id: &GadgetId) -> anyhow::Result<()> {
        if !self.slots.iter().any(|s| s.gadget.id() == gadget_id) {
            anyhow::bail!("unknown gadget source: {gadget_id}");
        }
        let key = enabled_key(gadget_id);
        retry_with(
            || self.store.get(&key),
            |on| self.apply_setting_change(&key, serde_json::Value::Bool(on)),
        )
    }
}

#[cfg(test)]
#[path = "start_stop_tests.rs"]
mod tests;
