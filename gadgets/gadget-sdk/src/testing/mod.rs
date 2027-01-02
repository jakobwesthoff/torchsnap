// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Test a gadget on the host target.
//!
//! A WIT import is an `unreachable!()` stub off wasm, so a gadget that
//! calls the host cannot run in `cargo test`. With the `testing`
//! feature on, the SDK answers every host service from native fakes
//! instead. The gadget turns the feature on in its own
//! `[dev-dependencies]`:
//!
//! ```toml
//! [dev-dependencies]
//! torchsnap-gadget-sdk = { path = "../gadget-sdk", features = ["testing"] }
//! ```
//!
//! [`start`] reads the gadget's `manifest.toml` with the host's own
//! parse (`torchsnap-gadget-manifest`): a manifest the host refuses fails
//! the start with the host's text, and the fakes hold the grants as the
//! host would.
//!
//! The state of the fakes belongs to the thread of the test. A fresh
//! state starts with [`fakes`], and lasts until the next one on that
//! thread. A fake that has no sensible native answer, such as a
//! blocking `website-metadata` lookup for a domain the test set no
//! result for, returns its service's error that says the call is not
//! faked, never a panic.
//!
//! A task that awaits `http::fetch`, `command::run(..).output()`,
//! `website_metadata::lookup`, `system_actions::run`, `dark_mode::set`, `launchables::list`, `images::transform` or `time::sleep`
//! leaves a request pending. [`pending`] lists them, and the `answer_*`
//! functions, such as [`answer_command`], and [`elapse`] say how the
//! host answers: the task wakes, its message reaches `update`, and the
//! effects come back. [`tick`] fires a timer the gadget subscribed to.

mod answer;
#[cfg(test)]
mod blob_tests;
mod driver;
#[cfg(test)]
mod excerpt_session_tests;
mod fakes;
#[cfg(test)]
mod harness_tests;
pub(crate) mod host;
#[cfg(test)]
mod inline_tests;
mod jobs;
mod manifest;
#[cfg(test)]
mod manifest_tests;
#[cfg(test)]
mod never_tests;
#[cfg(test)]
mod pick_tests;
mod pictures;
mod session;
#[cfg(test)]
mod session_task_tests;
#[cfg(test)]
mod session_tests;
mod state;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod view_name_tests;

pub use answer::{Validated, dump, facts_of, texts, validate};
pub use driver::*;
pub use fakes::{Fakes, clipboard_text, fakes};
pub use jobs::run_job;
pub use session::{TestSession, open};
pub use state::{
    AppCommandCall, ChosenFile, ClipboardCopy, ClipboardWrite, LogRecord, Opened, StartedRequest,
};
pub use torchsnap_gadget_ui_host::model::{Caps, validate_results};
pub use torchsnap_gadget_ui_host::{FromWire, Root, index};

/// The text of the error a fake returns for a call nobody faked.
pub(crate) fn not_faked(call: &str) -> String {
    format!("not faked in this test: {call}")
}
