// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Host trait impls — one file per WIT host import
//
// Each capability owns its state sub-struct, the
// `bindings::*::Host for GadgetState` impl, any helper
// free functions and type aliases used only by that
// capability, and the corresponding setters/clearers as
// extension methods on `WasmGadgetInstance`.
//
// Tests for each capability live in the same file as the
// implementation, gated `#[cfg(test)]`. Shared test
// helpers (test runtime constructor, fixture WASM
// constants) live in the parent runtime module.
// =========================================================

pub mod app_commands;
pub mod assets;
pub mod blobs;
pub mod catalog;
pub mod clipboard;
pub mod clipboard_watch;
pub mod command;
pub mod dark_mode;
pub mod frecency;
pub mod fs;
pub mod http;
pub mod images;
pub mod launchables;
pub mod logging;
pub mod opener;
pub mod paths;
pub mod platform;
pub mod requests;
pub mod settings;
pub mod sql;
pub mod system_actions;
pub mod ui_host;
pub mod website_metadata;

use std::fmt::Display;
use std::time::{Duration, Instant};

use torchsnap_base::blob::ReadBounds;
use torchsnap_base::console::Log;
use torchsnap_base::error::Chain;

use super::GadgetState;

/// How long work of the host may run when no call is running, which a
/// guest cannot reach.
const NO_CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// The record of a capability call that failed. The console shows no record's
/// target, so the text names the service, which is the target's last part.
/// `log` is a handle of the gadget's console, with the operation and threads
/// the record belongs to.
pub(super) fn write_cap_failure(log: &Log, target: &'static str, call: &str, error: &dyn Display) {
    let service = target.strip_prefix("gadget.cap.").unwrap_or(target);
    torchsnap_base::record!(
        log,
        Warn,
        target,
        service = service,
        call = call,
        reason = error.to_string();
        "Could not complete {service} {call}: {error}"
    );
}

impl GadgetState {
    /// The bounds of host work for the running call: it ends when the call
    /// does.
    pub(crate) fn call_bounds(&self) -> ReadBounds {
        ReadBounds {
            deadline: self
                .budget
                .deadline()
                .unwrap_or_else(|| Instant::now() + NO_CALL_TIMEOUT),
            abort: self.budget.abort_flag(),
        }
    }

    /// Refuses a call that does not answer a recent user interaction, which
    /// an open, a clipboard write, an app command and a system action need (ADR 169). The
    /// error is the reason the gadget reads.
    pub(crate) fn require_user_action(&self) -> Result<(), String> {
        let now = Instant::now();
        if self.call_stamp.is_some_and(|stamp| stamp.is_recent(now)) {
            Ok(())
        } else {
            Err("needs a user action".to_owned())
        }
    }

    /// Writes the host's record of a capability error that the gadget
    /// is about to receive. The WIT variant carries only the outer
    /// message, so the cause chain exists nowhere else. The record
    /// belongs to the gadget and to the operation that is calling it.
    pub(crate) fn log_cap_error(&self, target: &'static str, call: &str, error: &dyn Display) {
        write_cap_failure(&self.console.with_op(self.current_op), target, call, error);
    }

    /// Passes `result` on and records its error with its whole chain.
    pub(crate) fn logged<T, E: std::error::Error + 'static>(
        &self,
        target: &'static str,
        call: &str,
        result: Result<T, E>,
    ) -> Result<T, E> {
        if let Err(error) = &result {
            self.log_cap_error(target, call, &Chain(error));
        }
        result
    }
}

#[cfg(test)]
#[path = "test_support_tests.rs"]
pub(crate) mod test_support;
