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
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use torchsnap_gadget_ui::wire::WireTree;
use torchsnap_gadget_ui_host::model::Diagnostic;

use crate::command::CommandOptions;
use crate::http::Request as HttpRequest;
use crate::logging::{Field, Level};
use crate::torchsnap::host::command::{CommandError, CommandResult};
use crate::torchsnap::host::frecency::FrecencyItem;
use crate::torchsnap::host::http::{HttpError, HttpResponse};
use crate::torchsnap::host::platform::{Arch, Os};
use crate::torchsnap::host::requests::StartError;
use crate::torchsnap::host::website_metadata::{LookupResult, WebsiteMetadataError};

/// One record a gadget wrote through the logging fake.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct LogRecord {
    pub level: Level,
    pub message: String,
    pub fields: Vec<Field>,
    pub duration: Option<u64>,
}

/// One repair the host's validator made to a tree a driver checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Repair {
    /// Which tree, as a failure names it: `the inline view of the answer
    /// to "2+2"`, `the catalog`, `the tree of the view calc`.
    pub tree: String,
    pub diagnostic: Diagnostic,
}

/// One call the opener fake recorded.
#[non_exhaustive]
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
    /// Whether the manifest declares `[storage.sql]`, the grant of the
    /// database.
    pub sql_storage: bool,
    pub website_metadata: bool,
    pub path_resolver: bool,
    /// Whether the host keeps an inline view the gadget answers with.
    pub inline_view: bool,
}

/// The limits of `[permissions.opener]`.
#[derive(Debug, Default, Clone)]
pub(crate) struct OpenerGrant {
    pub schemes: Vec<String>,
    pub open_path: bool,
    pub reveal_path: bool,
}

/// A request the gadget started through the `requests` fake.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum StartedRequest {
    Http(HttpRequest),
    Command {
        binary: String,
        options: CommandOptions,
    },
    Metadata(String),
    Sleep(u32),
}

/// The outcome the host holds for a finished request.
#[derive(Debug, Clone)]
pub(crate) enum Held {
    Http(Result<HttpResponse, HttpError>),
    Command(Result<CommandResult, CommandError>),
    Metadata(Result<LookupResult, WebsiteMetadataError>),
    Sleep,
}

/// What the `requests` fake remembers.
#[derive(Debug, Default)]
pub(crate) struct Requests {
    pub next_id: u64,
    /// Every request the gadget started, oldest first, with its id.
    pub started: Vec<(u64, StartedRequest)>,
    /// The ids the gadget cancelled, in order.
    pub cancelled: Vec<u64>,
    /// Outcomes the host holds until the gadget takes them.
    pub held: HashMap<u64, Held>,
    /// The ids the test finished; they are no longer pending.
    pub answered: HashSet<u64>,
    /// Who each request started for: the gadget scope or a session.
    pub owners: HashMap<u64, crate::executor::Owner>,
    /// The requests a stamped call started, which a stamp follows through
    /// their answer. A sleep never carries one.
    pub stamped: HashSet<u64>,
    /// The test's clock in milliseconds, which `elapse` advances.
    pub clock_ms: u64,
    /// When each sleep runs out on that clock.
    pub due: HashMap<u64, u64>,
}

pub(crate) struct State {
    pub requests: Requests,
    /// Set when a manifest is loaded. Without one, nothing is known
    /// about the gadget and no service is limited.
    pub permissions: Option<Permissions>,
    pub clipboard: Vec<String>,
    pub clipboard_fails: bool,
    /// Whether a view's tree may hold an inert slot without failing the
    /// test.
    pub allow_inert: bool,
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
    pub http_requests: Vec<HttpRequest>,
    pub website: HashMap<String, LookupResult>,
    pub logs: Vec<LogRecord>,
    pub min_level: Option<Level>,
    pub sql: Option<Rc<rusqlite::Connection>>,
    /// Every catalog the gadget published, oldest first, as the host
    /// lifts it.
    pub published: Vec<WireTree>,
    /// Where in `published` the running instance's publishes start. A
    /// restart builds a new instance on the host, which holds nothing of
    /// what the one before it was sent.
    pub instance_publishes_from: usize,
    /// Every `ui-host.notify` the gadget made, oldest first: the session
    /// it named, or none for all, and the message as the host gets it.
    pub notified: Vec<(Option<u64>, String)>,
    /// The id the last session `testing::open` opened got.
    pub next_session: u64,
    /// The call the harness runs now was caused by a user event, so the
    /// requests it starts carry the user's stamp.
    pub call_stamped: bool,
    /// The names of the views the started gadget lists.
    pub views: Vec<String>,
    /// Whether a tree the host repairs passes the drivers.
    pub allow_repairs: bool,
    /// Every repair the drivers saw, oldest first.
    pub repairs: Vec<Repair>,
    /// The starts the test made fail, oldest first: each refuses the next
    /// start of its kind.
    pub refusals: Vec<(super::RequestKind, StartError)>,
    /// The statements the test made fail, oldest first.
    pub sql_failures: Vec<crate::torchsnap::host::sql_storage::SqlError>,
    /// The failure of the next `connection()`, which the test asked for.
    pub connection_failure: Option<crate::torchsnap::host::sql_storage::SqlError>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            requests: Requests::default(),
            permissions: None,
            clipboard: Vec::new(),
            clipboard_fails: false,
            allow_inert: false,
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
            http_requests: Vec::new(),
            website: HashMap::new(),
            logs: Vec::new(),
            min_level: Some(Level::Trace),
            sql: None,
            published: Vec::new(),
            instance_publishes_from: 0,
            notified: Vec::new(),
            next_session: 0,
            call_stamped: false,
            views: Vec::new(),
            allow_repairs: false,
            repairs: Vec::new(),
            refusals: Vec::new(),
            sql_failures: Vec::new(),
            connection_failure: None,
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

/// Run `f` on the state of this thread unless the thread is ending and the
/// state is gone. A request future dropped by the end of a thread cancels
/// into it.
pub(crate) fn try_with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.try_with(|state| f(&mut state.borrow_mut())).ok()
}

/// Throw the state of this thread away.
pub(crate) fn reset() {
    // The tasks of the previous test wait on its requests; they go first.
    crate::executor::reset();
    crate::views::forget_sessions();
    STATE.with(|state| *state.borrow_mut() = State::default());
}
