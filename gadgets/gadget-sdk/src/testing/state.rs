// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the fakes remember.
//!
//! `cargo test` runs tests on parallel threads, so the state of the
//! fakes belongs to the thread of the test that uses it. A test starts
//! from a fresh state (`testing::fakes()` or `testing::start`) and sees
//! what it stored until the next fresh one on its thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::logging::{Field, Level};
use crate::torchsnap::host::frecency::FrecencyItem;
use crate::torchsnap::host::http_types::{HttpRequest, HttpResponse};
use crate::torchsnap::host::platform::{Arch, Os};
use crate::torchsnap::host::website_metadata::LookupResult;

/// One record a gadget wrote through the logging fake.
#[derive(Debug, Clone)]
pub struct LogRecord {
    pub level: Level,
    pub message: String,
    pub fields: Vec<Field>,
    pub duration: Option<u64>,
}

/// One call the opener fake recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    Url(String),
    Path(String),
    Reveal(String),
}

/// What the gadget's manifest grants. The host refuses a gadget that
/// imports a service its manifest does not grant, and holds each service
/// to the limits of its grant (schemes, origins, readable paths).
#[derive(Debug, Default, Clone)]
pub(crate) struct Permissions {
    pub opener: Option<OpenerGrant>,
    /// The origins of `[permissions.http]`.
    pub http: Option<Vec<String>>,
    /// The patterns of `[permissions.filesystem] read`.
    pub filesystem: Option<Vec<String>>,
    /// Whether any `[[permissions.command]]` rule exists.
    pub command: bool,
    pub clipboard: bool,
    pub settings: bool,
    pub frecency: bool,
    pub sql_storage: bool,
    pub website_metadata: bool,
    pub path_resolver: bool,
}

/// The limits of `[permissions.opener]`.
#[derive(Debug, Default, Clone)]
pub(crate) struct OpenerGrant {
    pub schemes: Vec<String>,
    pub open_path: bool,
    pub reveal_path: bool,
}

pub(crate) struct State {
    /// Set when a manifest is loaded. Without one, nothing is known
    /// about the gadget and no service is limited.
    pub permissions: Option<Permissions>,
    pub clipboard: Vec<String>,
    pub clipboard_fails: bool,
    pub opened: Vec<Opened>,
    pub opener_fails: bool,
    pub settings: HashMap<String, String>,
    pub frecency_enabled: bool,
    pub frecency_items: Vec<FrecencyItem>,
    pub files: HashMap<String, Vec<u8>>,
    pub assets: HashMap<String, Vec<u8>>,
    pub assets_read: Vec<String>,
    pub os: Os,
    pub arch: Arch,
    pub path_variables: HashMap<String, String>,
    pub http_responses: Vec<(String, HttpResponse)>,
    pub http_requests: Vec<HttpRequest>,
    pub website: HashMap<String, LookupResult>,
    pub logs: Vec<LogRecord>,
    pub min_level: Option<Level>,
    pub sql: Option<Rc<rusqlite::Connection>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            permissions: None,
            clipboard: Vec::new(),
            clipboard_fails: false,
            opened: Vec::new(),
            opener_fails: false,
            settings: HashMap::new(),
            frecency_enabled: true,
            frecency_items: Vec::new(),
            files: HashMap::new(),
            assets: HashMap::new(),
            assets_read: Vec::new(),
            os: Os::Macos,
            arch: Arch::Aarch64,
            path_variables: HashMap::new(),
            http_responses: Vec::new(),
            http_requests: Vec::new(),
            website: HashMap::new(),
            logs: Vec::new(),
            min_level: Some(Level::Trace),
            sql: None,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Run `f` on the state of this thread. `f` must not call another fake:
/// the state is borrowed for its whole run.
pub(crate) fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|state| f(&mut state.borrow_mut()))
}

/// Throw the state of this thread away.
pub(crate) fn reset() {
    STATE.with(|state| *state.borrow_mut() = State::default());
}
