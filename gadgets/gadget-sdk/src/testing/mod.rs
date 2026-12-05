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
//! `website_metadata::lookup` or `time::sleep` leaves a request
//! pending. [`pending`] lists them, and [`answer_http`],
//! [`answer_command`], [`answer_metadata`] and [`elapse`] say how the
//! host answers: the task wakes, its message reaches `update`, and the
//! effects come back. [`tick`] fires a timer the gadget subscribed to.

use std::path::Path;

use torchsnap_gadget_ui::wire::WireTree;

use crate::command::{CommandError, CommandResult};
use crate::http::{HttpError, HttpResponse, Request as HttpRequest};
use crate::website_metadata::{Metadata, WebsiteMetadataError};

mod answer;
mod driver;
#[cfg(test)]
mod harness_tests;
pub(crate) mod host;
#[cfg(test)]
mod inline_tests;
mod manifest;
#[cfg(test)]
mod manifest_tests;
#[cfg(test)]
mod never_tests;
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
#[cfg(test)]
mod window_session_tests;

pub use answer::{Validated, content_text, dump, validate};
pub use driver::*;
pub use session::{TestSession, open};
use state::Held;
pub use state::{LogRecord, Opened, Repair, StartedRequest};
pub use torchsnap_gadget_ui_host::model::{Caps, Filter, ValidInline, ValidKind, validate_results};
pub use torchsnap_gadget_ui_host::{ValidateContent, ValidateInline, ValidateView};

/// The text of the error a fake returns for a call nobody faked.
pub(crate) fn not_faked(call: &str) -> String {
    format!("not faked in this test: {call}")
}

/// The fakes of this thread. A handle to read what the gadget did and
/// to set what the host answers.
#[derive(Debug, Clone, Copy)]
pub struct Fakes;

/// A fresh state for the fakes of this thread, and the handle to it.
pub fn fakes() -> Fakes {
    state::reset();
    Fakes
}

impl Fakes {
    /// The handle to the state this thread already has, without
    /// resetting it. A test that started a gadget uses it to set up
    /// what the host answers next and to read what the gadget did.
    pub fn current() -> Fakes {
        Fakes
    }

    /// Seed the fakes from the `manifest.toml` in `dir`: the `[settings]`
    /// defaults, the `[permissions]` and the `[storage.sql]` migrations,
    /// applied in order to the in-memory database. The manifest is read
    /// with the host's parse, so one the host refuses is an error with the
    /// host's text and seeds nothing. A directory without a manifest
    /// changes nothing.
    pub fn load_manifest(&self, dir: &Path) -> Result<(), String> {
        manifest::load(dir).map(|_| ())
    }

    // ---- clipboard ----------------------------------------

    /// The last text written to the clipboard.
    pub fn clipboard_text(&self) -> Option<String> {
        state::with(|s| s.clipboard.last().cloned())
    }

    /// Every text written to the clipboard, oldest first.
    pub fn clipboard_writes(&self) -> Vec<String> {
        state::with(|s| s.clipboard.clone())
    }

    /// Make clipboard writes fail (or work again).
    pub fn fail_clipboard(&self, fails: bool) {
        state::with(|s| s.clipboard_fails = fails);
    }

    /// Let a view's tree hold an inert slot (or fail the test again). An
    /// inert slot is an item the host cannot use, by a key that cleans to
    /// nothing or repeats, or an action over the payload cap; the user sees
    /// a placeholder row that does nothing, so a test fails on one unless
    /// it is about such an item.
    pub fn allow_inert_slots(&self, allowed: bool) {
        state::with(|s| s.allow_inert = allowed);
    }

    // ---- opener -------------------------------------------

    /// Every call the opener received, oldest first.
    pub fn opened(&self) -> Vec<Opened> {
        state::with(|s| s.opened.clone())
    }

    /// Make opener calls fail (or work again).
    pub fn fail_opener(&self, fails: bool) {
        state::with(|s| s.opener_fails = fails);
    }

    // ---- settings -----------------------------------------

    /// Store a setting as the host would hold it, a JSON value.
    pub fn set_setting(&self, key: &str, json: &str) {
        state::with(|s| s.settings.insert(key.to_owned(), json.to_owned()));
    }

    // ---- frecency -----------------------------------------

    /// Whether the host records frecency, and the items it would list. The
    /// test files each item under the id the host's store keeps it under:
    /// the key of a result-list item as it is, the key of a view item as
    /// `view:<view>:<key>`.
    pub fn set_frecency(&self, enabled: bool, items: Vec<crate::frecency::FrecencyItem>) {
        state::with(|s| {
            s.frecency_enabled = enabled;
            s.frecency_items = items.into_iter().map(Into::into).collect();
        });
    }

    // ---- filesystem and assets ----------------------------

    /// A file the gadget may read.
    pub fn put_file(&self, path: &str, bytes: &[u8]) {
        state::with(|s| s.files.insert(path.to_owned(), bytes.to_vec()));
    }

    /// A file of the gadget's own asset directory.
    pub fn put_asset(&self, path: &str, bytes: &[u8]) {
        state::with(|s| s.assets.insert(path.to_owned(), bytes.to_vec()));
    }

    /// The asset paths the gadget read, oldest first.
    pub fn assets_read(&self) -> Vec<String> {
        state::with(|s| s.assets_read.clone())
    }

    // ---- platform and path resolver -----------------------

    pub fn set_platform(&self, os: crate::platform::Os, arch: crate::platform::Arch) {
        state::with(|s| {
            s.os = os.into();
            s.arch = arch.into();
        });
    }

    /// What `${name}` resolves to in a path template.
    pub fn set_path_variable(&self, name: &str, value: &str) {
        state::with(|s| s.path_variables.insert(name.to_owned(), value.to_owned()));
    }

    // ---- http ---------------------------------------------

    /// The requests the gadget sent, whole, oldest first.
    pub fn http_requests(&self) -> Vec<HttpRequest> {
        state::with(|s| s.http_requests.clone())
    }

    /// The URLs of the requests the gadget sent, oldest first.
    pub fn http_urls(&self) -> Vec<String> {
        state::with(|s| s.http_requests.iter().map(|r| r.url.clone()).collect())
    }

    // ---- website metadata ---------------------------------

    /// What the host knows about `domain`.
    pub fn set_website(&self, domain: &str, result: Metadata) {
        state::with(|s| s.website.insert(domain.to_owned(), result.into()));
    }

    // ---- sql ------------------------------------------------

    /// Make the next `connection()` of the gadget fail with `error`, as the
    /// host does when it has no open database for the gadget. The handle
    /// comes back all the same, and every call on it fails with `error`.
    pub fn fail_connection(&self, error: crate::sql_storage::SqlError) {
        state::with(|s| s.connection_failure = Some(error.into()));
    }

    /// Make the next statement of the gadget fail with `error`, as the host
    /// does for what a test cannot make SQLite do (`busy`, `full`). One call
    /// fails one `execute`, `query` or `vacuum`.
    pub fn fail_next_sql(&self, error: crate::sql_storage::SqlError) {
        state::with(|s| s.sql_failures.push(error.into()));
    }

    // ---- requests -----------------------------------------

    /// Make the next start of `kind` fail with `error`. One call refuses
    /// one start, and a refused start starts nothing. The host gives these
    /// at run time (`busy`, `not-in-call`, `other`, `invalid-argument`), so
    /// a gadget's handling of each is testable.
    pub fn refuse_next_start(&self, kind: RequestKind, error: crate::StartError) {
        let error = error.into();
        state::with(|s| s.refusals.push((kind, error)));
    }

    /// Every request the gadget started, oldest first, with the id the
    /// host minted.
    pub fn started_requests(&self) -> Vec<(u64, StartedRequest)> {
        state::with(|s| s.requests.started.clone())
    }

    /// The ids the gadget cancelled, in order.
    pub fn cancelled_requests(&self) -> Vec<u64> {
        state::with(|s| s.requests.cancelled.clone())
    }

    /// The host finished request `id` with `outcome`. The gadget reads it
    /// with `http.take` once the `completed` event for `id` reaches it.
    /// A body longer than the request's limit reaches the gadget as the
    /// error the host gives for it.
    pub fn finish_http(&self, id: u64, outcome: Result<HttpResponse, HttpError>) {
        let outcome = outcome
            .map(Into::into)
            .map_err(Into::into)
            .and_then(|response| host::http::within_body_limit(id, response));
        self.hold(id, Held::Http(outcome));
    }

    pub fn finish_command(&self, id: u64, outcome: Result<CommandResult, CommandError>) {
        self.hold(
            id,
            Held::Command(outcome.map(Into::into).map_err(Into::into)),
        );
    }

    pub fn finish_metadata(&self, id: u64, outcome: Result<Metadata, WebsiteMetadataError>) {
        self.hold(
            id,
            Held::Metadata(outcome.map(Into::into).map_err(Into::into)),
        );
    }

    /// The timer of request `id` ran out.
    pub fn finish_sleep(&self, id: u64) {
        self.hold(id, Held::Sleep);
    }

    fn hold(&self, id: u64, outcome: Held) {
        state::with(|s| {
            s.requests.answered.insert(id);
            s.requests.held.insert(id, outcome)
        });
    }

    // ---- logging ------------------------------------------

    /// The lowest level the host takes, or `None` for no records at all.
    pub fn set_log_level(&self, min: Option<crate::logging::Level>) {
        state::with(|s| s.min_level = min);
    }

    /// Take the records the gadget wrote so far.
    pub fn take_logs(&self) -> Vec<LogRecord> {
        state::with(|s| std::mem::take(&mut s.logs))
    }

    // ---- catalog ------------------------------------------

    /// Every catalog the gadget published, oldest first, as the host
    /// lifts it.
    pub fn published_catalogs(&self) -> Vec<WireTree> {
        state::with(|s| s.published.clone())
    }

    // ---- views ----------------------------------------------

    /// Every `notify` the gadget sent, oldest first: the session it named
    /// (none for every session) and the message as the host carries it.
    pub fn notified(&self) -> Vec<(Option<u64>, String)> {
        state::with(|s| s.notified.clone())
    }

    // ---- repairs --------------------------------------------

    /// Let the drivers pass a tree the host repairs (or fail the test
    /// again). A repair is anything the host's validator reports about a
    /// tree it accepts and shows: data it cuts or drops, a node or property
    /// it ignores, a value it clamps, content taller than its frame. The
    /// user sees the repaired tree, so a test fails on a repair unless it
    /// is about one. It lasts until the next fresh state (`testing::start`,
    /// `testing::fakes()`), so a test sets it after `testing::start`.
    pub fn allow_repairs(&self, allowed: bool) {
        state::with(|s| s.allow_repairs = allowed);
    }

    /// Every repair the drivers saw on these fakes, oldest first, also in
    /// a test that allows them: the first 16 of each tree, as the host
    /// keeps them.
    pub fn repairs(&self) -> Vec<Repair> {
        state::with(|s| s.repairs.clone())
    }
}

/// The last text the gadget wrote to the clipboard fake.
pub fn clipboard_text() -> Option<String> {
    Fakes::current().clipboard_text()
}

/// Every repair the drivers saw on the fakes of this thread, oldest first.
pub fn repairs() -> Vec<Repair> {
    Fakes::current().repairs()
}
