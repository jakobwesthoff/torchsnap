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
//! The state of the fakes belongs to the thread of the test. A fresh
//! state starts with [`fakes`], and lasts until the next one on that
//! thread. A fake that has no sensible native answer (`command`,
//! `http` without a canned response, `website-metadata` without a
//! result for the domain) returns its service's error that says the
//! call is not faked, never a panic.

use std::path::Path;

use crate::torchsnap::host::frecency::FrecencyItem;
use crate::torchsnap::host::http_types::{HttpRequest, HttpResponse};
use crate::torchsnap::host::platform::{Arch, Os};
use crate::torchsnap::host::website_metadata::LookupResult;

mod driver;
pub(crate) mod host;
mod manifest;
mod state;
#[cfg(test)]
mod tests;

pub use driver::*;
pub use state::{LogRecord, Opened};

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
    /// defaults and the `[storage.sql]` migrations, applied in order to
    /// the in-memory database. A directory without a manifest changes
    /// nothing.
    pub fn load_manifest(&self, dir: &Path) -> Result<(), String> {
        manifest::load(dir)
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

    /// Whether the host records frecency, and the items it would list.
    pub fn set_frecency(&self, enabled: bool, items: Vec<FrecencyItem>) {
        state::with(|s| {
            s.frecency_enabled = enabled;
            s.frecency_items = items;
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

    pub fn set_platform(&self, os: Os, arch: Arch) {
        state::with(|s| {
            s.os = os;
            s.arch = arch;
        });
    }

    /// What `${name}` resolves to in a path template.
    pub fn set_path_variable(&self, name: &str, value: &str) {
        state::with(|s| s.path_variables.insert(name.to_owned(), value.to_owned()));
    }

    // ---- http ---------------------------------------------

    /// Answer a request whose URL starts with `url_prefix` with
    /// `response`. An answer registered for the exact URL wins over a
    /// prefix answer, and among prefix answers the first one wins.
    pub fn respond_http(&self, url_prefix: &str, response: HttpResponse) {
        state::with(|s| s.http_responses.push((url_prefix.to_owned(), response)));
    }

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
    pub fn set_website(&self, domain: &str, result: LookupResult) {
        state::with(|s| s.website.insert(domain.to_owned(), result));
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
}

/// The last text the gadget wrote to the clipboard fake.
pub fn clipboard_text() -> Option<String> {
    Fakes::current().clipboard_text()
}
