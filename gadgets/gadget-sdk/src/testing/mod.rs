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

use std::path::Path;

use torchsnap_gadget_ui::wire::TreeJson;

use crate::clipboard::ClipFormat;
use crate::command::{CommandError, CommandResult};
use crate::filesystem::PickError;
use crate::http::{HttpError, HttpResponse, Request as HttpRequest};
use crate::website_metadata::{Metadata, WebsiteMetadataError};

mod answer;
#[cfg(test)]
mod blob_tests;
mod driver;
#[cfg(test)]
mod excerpt_session_tests;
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
pub use jobs::run_job;
pub use session::{TestSession, open};
use state::Held;
pub use state::{
    AppCommandCall, ChosenFile, ClipboardCopy, ClipboardWrite, LogRecord, Opened, StartedRequest,
};
pub use torchsnap_gadget_ui_host::model::{Caps, validate_results};
pub use torchsnap_gadget_ui_host::{FromWire, Root, index};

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

    /// The text of the last write to the clipboard, or `None` if that
    /// write had none.
    pub fn clipboard_text(&self) -> Option<String> {
        state::with(|s| {
            s.clipboard
                .last()?
                .contents
                .iter()
                .find(|(format, _)| *format == ClipFormat::Text)
                .and_then(|(_, bytes)| String::from_utf8(bytes.clone()).ok())
        })
    }

    /// Every write to the clipboard, oldest first.
    pub fn clipboard_writes(&self) -> Vec<ClipboardWrite> {
        state::with(|s| s.clipboard.clone())
    }

    /// Make clipboard writes fail (or work again).
    pub fn fail_clipboard(&self, fails: bool) {
        state::with(|s| s.clipboard_fails = fails);
    }

    /// Make the watch of the clipboard fail to start (or work again): the
    /// gadget runs on and hears of no copy.
    pub fn fail_clipboard_watch(&self, fails: bool) {
        state::with(|s| s.clipboard_watch_fails = fails);
    }

    #[cfg(test)]
    pub(crate) fn set_file_list_bound(&self, bytes: u64) {
        state::with(|s| s.file_list_bound = bytes);
    }

    // ---- app commands -------------------------------------

    /// Every command that ran, oldest first.
    pub fn app_commands(&self) -> Vec<AppCommandCall> {
        state::with(|s| s.app_commands.clone())
    }

    /// Make app command calls fail (or work again).
    pub fn fail_app_commands(&self, fails: bool) {
        state::with(|s| s.app_commands_fail = fails);
    }

    // ---- system actions -----------------------------------

    /// What the computer offers, which is every action until a test says
    /// otherwise.
    pub fn set_system_actions(&self, actions: &[crate::system_actions::SystemAction]) {
        state::with(|s| s.system_actions = actions.to_vec());
    }

    // ---- dark mode ----------------------------------------

    /// What `dark_mode::get` answers, `Some(false)` until a test says
    /// otherwise. A finished change does not alter it.
    pub fn set_dark_mode(&self, enabled: Option<bool>) {
        state::with(|s| s.dark_mode = enabled);
    }

    // ---- opener -------------------------------------------

    /// Everything the gadget opened, through `opener` or
    /// `launchables::open`, oldest first.
    pub fn opened(&self) -> Vec<Opened> {
        state::with(|s| s.opened.clone())
    }

    /// Make opener calls and `launchables::open` fail (or work again).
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

    /// A file the gadget may read, with the modification time `modified_unix_ms`
    /// that its metadata and its readers report.
    pub fn put_file_modified(&self, path: &str, bytes: &[u8], modified_unix_ms: i64) {
        state::with(|s| {
            s.files.insert(path.to_owned(), bytes.to_vec());
            s.file_times.insert(path.to_owned(), modified_unix_ms);
        });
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

    /// What `time::local_now` reads: the host's time and its offset from
    /// UTC. It stays where the test put it.
    pub fn set_local_now(&self, unix_seconds: i64, utc_offset_seconds: i32) {
        state::with(|s| {
            s.local_now = crate::time::LocalTime {
                unix_seconds,
                utc_offset_seconds,
            };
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

    /// How many rows each `execute-batch` host call carried, oldest first:
    /// a batch the SDK split into several calls shows as several numbers.
    pub fn sql_batch_calls(&self) -> Vec<usize> {
        state::with(|s| s.sql_batch_calls.clone())
    }

    /// How many bytes each `append` of a blob writer carried, oldest first:
    /// a write the SDK split into several calls shows as several numbers,
    /// and small writes it collected show as one.
    pub fn sql_blob_appends(&self) -> Vec<usize> {
        state::with(|s| s.sql_blob_appends.clone())
    }

    /// Make the next statement of the gadget fail with `error`, as the host
    /// does for what a test cannot make SQLite do (`busy`, `full`). One call
    /// fails one `execute`, `query` or `vacuum`, or a blob call. A blob
    /// writer collects a small write, so the failure then meets the next
    /// call that reaches the host.
    pub fn fail_next_sql(&self, error: crate::sql_storage::SqlError) {
        self.fail_sql_after(0, error);
    }

    /// Bound what one query returns to `bytes`, so that a test of a result
    /// that is too large needs few rows. The host allows
    /// [`limits::MAX_SQL_RESULT_BYTES`](crate::limits::MAX_SQL_RESULT_BYTES).
    pub fn limit_sql_results(&self, bytes: usize) {
        state::with(|s| s.sql_result_bytes = bytes);
    }

    /// Let the next `passes` statements of the gadget through, then make
    /// the one after fail with `error`. A job's chunk opens its
    /// transaction with a statement of its own, so a test that wants a
    /// statement inside the chunk to fail skips that one.
    pub fn fail_sql_after(&self, passes: usize, error: crate::sql_storage::SqlError) {
        state::with(|s| {
            s.sql_failures.extend(std::iter::repeat_n(None, passes));
            s.sql_failures.push(Some(error.into()));
        });
    }

    // ---- time -----------------------------------------------

    /// Move the monotonic clock of [`crate::time::Instant`] on by
    /// `duration`.
    pub fn advance_clock(&self, duration: std::time::Duration) {
        state::with(|s| s.requests.monotonic_extra += duration);
    }

    /// Make each reading of the monotonic clock move it on by `step`, so a
    /// step of a job that checks its budget in a loop uses up its slice
    /// after a known number of checks. `Duration::ZERO` stops the clock
    /// between readings again.
    pub fn clock_step(&self, step: std::time::Duration) {
        state::with(|s| s.requests.monotonic_step = step);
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

    /// The system took on the action of request `id`, or reported a
    /// failure.
    pub fn finish_system_action(
        &self,
        id: u64,
        outcome: Result<(), crate::system_actions::SystemActionError>,
    ) {
        self.hold(id, Held::SystemAction(outcome));
    }

    /// The host listed what request `id` asked for, or reported a failure.
    pub fn finish_launchables(
        &self,
        id: u64,
        outcome: Result<Vec<crate::launchables::Launchable>, crate::launchables::LaunchablesError>,
    ) {
        self.hold(id, Held::Launchables(outcome));
    }

    /// The host wrote the picture of request `id`, or reported a failure.
    pub fn finish_transform(
        &self,
        id: u64,
        outcome: Result<crate::images::TransformedImage, crate::images::ImageError>,
    ) {
        let outcome = outcome.map(|transformed| {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut transformed.content.reader(), &mut bytes)
                .expect("the content of the test's blob can be read");
            (bytes, transformed.size)
        });
        self.hold(id, Held::Transform(outcome));
    }

    /// What [`images::info`](crate::images::info) answers for a picture with
    /// these bytes. The fake decodes nothing, so without this the answer is
    /// [`ImageError::UnsupportedFormat`](crate::images::ImageError), which is
    /// what Torchsnap says about bytes that are no picture.
    pub fn set_image_info(
        &self,
        picture: impl Into<Vec<u8>>,
        info: Result<crate::images::ImageInfo, crate::images::ImageError>,
    ) {
        let picture = picture.into();
        state::with(|s| s.image_infos.insert(picture, info));
    }

    /// The system made the dark mode change of request `id`, or reported a
    /// failure.
    pub fn finish_dark_mode(&self, id: u64, outcome: Result<(), crate::dark_mode::DarkModeError>) {
        self.hold(id, Held::SetDarkMode(outcome));
    }

    pub fn finish_metadata(&self, id: u64, outcome: Result<Metadata, WebsiteMetadataError>) {
        self.hold(
            id,
            Held::Metadata(outcome.map(Into::into).map_err(Into::into)),
        );
    }

    /// The user answered the file panel of request `id`: they chose a file,
    /// cancelled (`Ok(None)`), or the host failed the pick. A file whose
    /// last extension is none of those the gadget asked for reaches it as
    /// the host's `wrong-extension` refusal. The panel is closed from here
    /// on, so the gadget may ask again.
    pub fn finish_pick(&self, id: u64, outcome: Result<Option<ChosenFile>, PickError>) {
        let outcome = outcome.map_err(Into::into).and_then(|chosen| match chosen {
            Some(chosen) => host::filesystem::checked_pick(id, chosen).map(Some),
            None => Ok(None),
        });
        state::with(|s| s.pick_panel_open = false);
        self.hold(id, Held::Pick(outcome));
    }

    /// The user closed the file panel of a pick the gadget gave up
    /// waiting for. The host cannot close it itself, so a new pick is
    /// refused as busy until this.
    pub fn close_pick_panel(&self) {
        state::with(|s| s.pick_panel_open = false);
    }

    /// Whether a file panel of the gadget is on screen.
    pub fn pick_panel_is_open(&self) -> bool {
        state::with(|s| s.pick_panel_open)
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

    /// The messages of the records of `level`, oldest first. It takes the
    /// records as [`Fakes::take_logs`] does, those of other levels included,
    /// so they are gone for a later call.
    pub fn take_messages(&self, level: crate::logging::Level) -> Vec<String> {
        self.take_logs()
            .into_iter()
            .filter(|record| record.level == level)
            .map(|record| record.message)
            .collect()
    }

    // ---- catalog ------------------------------------------

    /// Every catalog the gadget published, oldest first, as the host
    /// lifts it.
    pub fn published_catalogs(&self) -> Vec<TreeJson> {
        state::with(|s| s.published.clone())
    }

    // ---- views ----------------------------------------------

    /// Every `notify` the gadget sent, oldest first: the session it named
    /// (none for every session) and the message as the host carries it.
    pub fn notified(&self) -> Vec<(Option<u64>, String)> {
        state::with(|s| s.notified.clone())
    }
}

/// The text of the gadget's last write to the clipboard fake.
pub fn clipboard_text() -> Option<String> {
    Fakes::current().clipboard_text()
}
