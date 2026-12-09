// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget lifecycle
//
// Starting a gadget, applying a change of its stored
// `enabled.<id>` setting, and retrying a failed start. The notes
// these steps keep (`EnableFailures`, `CrashNotes`, `ProblemNotes`)
// live in `gadget_status`.
// =========================================================

use std::sync::atomic::{AtomicBool, Ordering};

use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, GadgetMessage};
use torchsnap_gadget_services::host_api::gadget_status::{
    CrashNotes, EnableFailures, ProblemNotes,
};

/// Start `gadget` and keep its failure, if any. Returns whether
/// `enable()` failed.
///
/// A retry in flight is not a failure, so the earlier record goes
/// before `enable()` runs. A failure is recorded only while the
/// gadget is still meant to run: when the user turned it off during
/// `enable()`, `active` is already `false` and the gadget is simply
/// off.
pub(super) fn enable_gadget(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    failures: &EnableFailures,
) -> bool {
    let id = gadget.id();
    failures.clear(id);

    let Err(e) = gadget.enable() else {
        return false;
    };
    log::error!(gadget = id.as_str(); "gadget {id}: enable failed: {e:#}");
    if active
        .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        failures.record(id, shown_reason(&e));
    }
    true
}

/// What Settings show for a failed `enable()`: the gadget's own
/// message when the chain carries one, otherwise the whole chain, the
/// host context a native gadget's error is built from.
fn shown_reason(error: &anyhow::Error) -> String {
    match error.downcast_ref::<GadgetMessage>() {
        Some(message) => message.0.clone(),
        None => format!("{error:#}"),
    }
}

/// Start `gadget` and remember that it runs. `running` says that
/// `enable()` returned and no `disable()` or crash followed; `active`
/// only says the gadget is meant to run, and is already set before the
/// first start. A gadget switched off or crashed while `enable()` ran is
/// not running. Returns whether `enable()` failed.
pub(super) fn start_gadget(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    failures: &EnableFailures,
) -> bool {
    start_with(gadget, active, running, failures, || {})
}

/// [`start_gadget`] with a step that runs once `running` is set, for a
/// test to put a crash exactly there.
fn start_with(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    failures: &EnableFailures,
    after_enable: impl FnOnce(),
) -> bool {
    let failed = enable_gadget(gadget, active, failures);
    if failed {
        return true;
    }

    // `running` is set before `active` is read. A crash clears both, so a
    // crash after the store is seen by the read, and a crash before it has
    // cleared `active` already. Reading first would leave a window in
    // which the store puts `running` back after the crash cleared it.
    running.store(true, Ordering::SeqCst);
    after_enable();
    if !active.load(Ordering::SeqCst) {
        running.store(false, Ordering::SeqCst);
    }
    false
}

/// What the host holds about a gadget besides its enable failures, and
/// what a start or stop of the gadget brings up to date.
pub(super) struct StartRecords<'a> {
    /// Where a start frees the places the gadget's hung decodes held.
    pub(super) pool: &'a torchsnap_gadget_services::images::image_pool::ImagePool,
    pub(super) crashes: &'a CrashNotes,
    pub(super) problems: &'a ProblemNotes,
}

/// Apply a change of the stored `enabled.<id>` setting to the gadget:
/// turning it on starts a gadget that does not run, turning a running
/// gadget off stops it. A gadget that is off is not failed, whether or not
/// it started. Turning a crashed gadget on drops the note of its crash, and
/// a gadget that starts or stops starts over without the problems it
/// reported.
pub(super) fn apply_enabled_setting(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    failures: &EnableFailures,
    records: &StartRecords,
    new_enabled: bool,
) {
    let StartRecords {
        pool,
        crashes,
        problems,
    } = records;
    active.store(new_enabled, Ordering::SeqCst);
    if new_enabled {
        if !running.load(Ordering::SeqCst) {
            crashes.clear(gadget.id());
            problems.clear(gadget.id());
            // The pool first, so a note it brings up to date after the
            // start finds no hung decode in the gadget's places.
            pool.gadget_started(gadget.id());
            problems.clear_host_notes_on_start(gadget.id());
            start_gadget(gadget, active, running, failures);
        }
    } else {
        if running.swap(false, Ordering::SeqCst) {
            gadget.disable();
        }
        failures.clear(gadget.id());
        problems.clear(gadget.id());
    }
}

/// Whether Retry may start a gadget, given its stored `enabled.<id>`
/// value: only while the user has it turned on. Retry restarts a
/// failed gadget; it never overrides the switch.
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
pub(super) fn retry_with(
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

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
