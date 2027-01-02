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
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use torchsnap_gadget_manifest::permissions::{
    AppCommand, LaunchableKind as ManifestKind, SystemAction as ManifestAction,
};
use torchsnap_gadget_ui::wire::TreeJson;

use torchsnap_gadget_ui::clipboard::CopyQueue;
use torchsnap_gadget_ui::limits::MAX_FILE_LIST_BYTES;

use crate::clipboard::{ClipFormat, WriteMarks};
use crate::command::CommandOptions;
use crate::dark_mode::DarkModeError;
use crate::http::Request as HttpRequest;
use crate::images::ImageFormat;
use crate::images::{ImageError, ImageInfo, ImageSize, OutputFormat};
use crate::launchables::{Launchable, LaunchableKind, LaunchablesError};
use crate::logging::{Field, Level};
use crate::system_actions::{SystemAction, SystemActionError};
use crate::torchsnap::host::command::{CommandError, CommandResult};
use crate::torchsnap::host::filesystem::PickError;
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

/// One write the clipboard fake recorded.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardWrite {
    /// Each format with its bytes, as they were at the write.
    pub contents: Vec<(ClipFormat, Vec<u8>)>,
    pub marks: WriteMarks,
}

/// What the user copies, for [`copy`](super::copy): the content in each
/// format the app offers, and the marks of the copy.
#[derive(Debug, Clone, Default)]
pub struct ClipboardCopy {
    pub text: Option<String>,
    pub html: Option<String>,
    pub rtf: Option<String>,
    /// Absolute paths.
    pub files: Vec<String>,
    /// A picture: its format and its bytes.
    pub image: Option<(ImageFormat, Vec<u8>)>,
    /// Written by Torchsnap or a gadget with the mark of that name.
    pub own_write: bool,
    /// An app marked it as secret.
    pub concealed: bool,
    pub transient: bool,
    pub auto_generated: bool,
    pub source_app: Option<String>,
}

/// A copy that waits for the gadget: its formats with their bytes, and its
/// marks.
#[derive(Debug)]
pub(crate) struct WaitingCopy {
    pub contents: Vec<(ClipFormat, Vec<u8>)>,
    pub transient: bool,
    pub auto_generated: bool,
    pub source_app: Option<String>,
}

/// One command the app commands fake ran.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommandCall {
    Quit,
    OpenSettings,
    CheckForUpdates,
    OpenDeveloperTools,
}

/// One call the opener fake recorded.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    Url(String),
    Path(String),
    Reveal(String),
    /// An open of the `launchables` interface.
    Launchable {
        kind: LaunchableKind,
        id: String,
    },
}

/// What the gadget's manifest grants. The host refuses a gadget that
/// imports a service its manifest does not grant, and holds each service
/// to the limits of its grant (schemes, origins, readable paths).
#[derive(Debug, Default, Clone)]
pub(crate) struct Permissions {
    pub opener: Option<OpenerGrant>,
    /// The commands of `[permissions] app-commands`.
    pub app_commands: BTreeSet<AppCommand>,
    /// The actions of `[permissions] system-actions`.
    pub system_actions: BTreeSet<ManifestAction>,
    pub dark_mode: bool,
    /// The kinds of `[permissions] launchables`.
    pub launchables: BTreeSet<ManifestKind>,
    /// The origins of `[permissions.http]`.
    pub http: Option<Vec<String>>,
    /// The patterns of `[permissions.filesystem] read`.
    pub filesystem: Option<Vec<String>>,
    /// Whether `[permissions.filesystem]` sets `pick`.
    pub pick: bool,
    /// Whether any `[[permissions.command]]` rule exists.
    pub command: bool,
    pub clipboard: bool,
    pub clipboard_watch: bool,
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
    /// A file pick, with the extensions the gadget asked for.
    Pick(Vec<String>),
    SystemAction(SystemAction),
    /// Turning dark mode on (`true`) or off.
    SetDarkMode(bool),
    /// A list of one kind of launchable.
    ListLaunchables(LaunchableKind),
    /// A picture written as `output`, within `fit_within`.
    Transform {
        output: OutputFormat,
        fit_within: Option<ImageSize>,
    },
}

/// The outcome the host holds for a finished request.
#[derive(Debug, Clone)]
pub(crate) enum Held {
    Http(Result<HttpResponse, HttpError>),
    Command(Result<CommandResult, CommandError>),
    Metadata(Result<LookupResult, WebsiteMetadataError>),
    Sleep,
    Pick(Result<Option<ChosenFile>, PickError>),
    SystemAction(Result<(), SystemActionError>),
    SetDarkMode(Result<(), DarkModeError>),
    Launchables(Result<Vec<Launchable>, LaunchablesError>),
    /// The bytes and the size of the new picture.
    Transform(Result<(Vec<u8>, ImageSize), ImageError>),
}

/// What a test set `images::info` to answer, by the bytes of the picture.
pub(crate) type ImageInfos = HashMap<Vec<u8>, Result<ImageInfo, ImageError>>;

/// A file the test lets the user choose in the file panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenFile {
    /// The name of the file, which the host checks against the extensions
    /// the gadget asked for.
    pub name: String,
    /// What the file holds.
    pub bytes: Vec<u8>,
    /// The modification time of the file, as Unix milliseconds.
    pub modified_unix_ms: i64,
}

impl ChosenFile {
    /// A file with a modification time of 0.
    pub fn new(name: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            bytes: bytes.into(),
            modified_unix_ms: 0,
        }
    }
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
    /// their answer. A sleep, a file pick and a list of launchables never
    /// carry one.
    pub stamped: HashSet<u64>,
    /// The test's clock in milliseconds, which `elapse` advances.
    pub clock_ms: u64,
    /// When each sleep runs out on that clock.
    pub due: HashMap<u64, u64>,
    /// What the monotonic clock reads beyond `clock_ms`: the time a test
    /// moved it by and the steps its readings took.
    pub monotonic_extra: std::time::Duration,
    /// How far each reading of the monotonic clock moves it.
    pub monotonic_step: std::time::Duration,
}

pub(crate) struct State {
    pub requests: Requests,
    /// Set when a manifest is loaded. Without one, nothing is known
    /// about the gadget and no service is limited.
    pub permissions: Option<Permissions>,
    pub clipboard: Vec<ClipboardWrite>,
    pub clipboard_fails: bool,
    /// The most bytes one query of the fake database returns.
    pub sql_result_bytes: usize,
    /// The host's own queue, with the gadget as its one subscriber.
    pub copies: CopyQueue<(), Rc<WaitingCopy>>,
    pub clipboard_watch_fails: bool,
    /// The host's bound on a list of files, which a test of the SDK lowers.
    pub file_list_bound: u64,
    pub opened: Vec<Opened>,
    pub opener_fails: bool,
    pub app_commands: Vec<AppCommandCall>,
    pub app_commands_fail: bool,
    /// What the computer offers, every action unless a test says otherwise.
    pub system_actions: Vec<SystemAction>,
    /// What the computer says of its dark mode, off unless a test says
    /// otherwise.
    pub dark_mode: Option<bool>,
    pub settings: HashMap<String, String>,
    pub frecency_enabled: bool,
    pub frecency_items: Vec<FrecencyItem>,
    pub files: HashMap<String, Vec<u8>>,
    /// The modification times a test gave its files, as Unix milliseconds.
    pub file_times: HashMap<String, i64>,
    /// How many readers the gadget holds open.
    pub open_readers: usize,
    /// Whether the gadget's file panel is open: from the start of a pick
    /// until the test answers it, whether or not the gadget still waits.
    pub pick_panel_open: bool,
    pub assets: HashMap<String, Vec<u8>>,
    pub assets_read: Vec<String>,
    pub os: Os,
    pub arch: Arch,
    /// What `local-now` answers: the Unix epoch in UTC until a test sets it.
    pub local_now: crate::time::LocalTime,
    pub path_variables: HashMap<String, String>,
    pub http_requests: Vec<HttpRequest>,
    pub website: HashMap<String, LookupResult>,
    pub logs: Vec<LogRecord>,
    /// The blob keys of pictures that were warned about.
    pub warned_blobs: std::collections::BTreeSet<String>,
    pub min_level: Option<Level>,
    pub sql: Option<Rc<RefCell<rusqlite::Connection>>>,
    /// Every catalog the gadget published, oldest first, as the host
    /// lifts it.
    pub published: Vec<TreeJson>,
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
    /// The starts the test made fail, oldest first: each refuses the next
    /// start of its kind.
    pub refusals: Vec<(super::RequestKind, StartError)>,
    pub image_infos: ImageInfos,
    /// What the next statements do, oldest first: `Some` fails the
    /// statement, `None` lets it pass.
    pub sql_failures: Vec<Option<crate::torchsnap::host::sql_storage::SqlError>>,
    /// The failure of the next `connection()`, which the test asked for.
    pub connection_failure: Option<crate::torchsnap::host::sql_storage::SqlError>,
    /// The transaction the gadget holds as a resource, 0 for none.
    pub sql_transaction: u64,
    /// Set when SQLite rolled back the gadget's transaction after one of
    /// its statements failed, until the gadget ends the transaction: the
    /// one `sql_transaction` names, or one it began with a statement when
    /// that is 0.
    pub sql_rolled_back: bool,
    /// The last number handed to a transaction.
    pub sql_last_transaction: u64,
    /// How many rows each `execute-batch` call carried, oldest first.
    pub sql_batch_calls: Vec<usize>,
    /// How many queries SQLite failed, each of which the host logs as a
    /// warning.
    #[cfg(test)]
    pub sql_failed_queries: usize,
    /// The blob writer that is open, of which there is at most one.
    pub sql_blob_writer: Option<u64>,
    /// The id of the last blob writer.
    pub sql_last_blob_writer: u64,
    /// The bytes of each `append` to a blob writer.
    pub sql_blob_appends: Vec<usize>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            requests: Requests::default(),
            permissions: None,
            clipboard: Vec::new(),
            clipboard_fails: false,
            sql_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
            copies: CopyQueue::default(),
            clipboard_watch_fails: false,
            file_list_bound: MAX_FILE_LIST_BYTES,
            opened: Vec::new(),
            opener_fails: false,
            app_commands: Vec::new(),
            app_commands_fail: false,
            settings: HashMap::new(),
            frecency_enabled: true,
            frecency_items: Vec::new(),
            files: HashMap::new(),
            file_times: HashMap::new(),
            open_readers: 0,
            pick_panel_open: false,
            assets: HashMap::new(),
            assets_read: Vec::new(),
            os: Os::Macos,
            arch: Arch::Aarch64,
            local_now: crate::time::LocalTime {
                unix_seconds: 0,
                utc_offset_seconds: 0,
            },
            path_variables: HashMap::new(),
            http_requests: Vec::new(),
            website: HashMap::new(),
            logs: Vec::new(),
            warned_blobs: Default::default(),
            min_level: Some(Level::Trace),
            sql: None,
            published: Vec::new(),
            instance_publishes_from: 0,
            notified: Vec::new(),
            next_session: 0,
            call_stamped: false,
            system_actions: vec![
                SystemAction::LockScreen,
                SystemAction::Sleep,
                SystemAction::Restart,
                SystemAction::ShutDown,
                SystemAction::LogOut,
                SystemAction::EmptyTrash,
                SystemAction::StartScreenSaver,
                SystemAction::EjectDisc,
            ],
            dark_mode: Some(false),
            views: Vec::new(),
            refusals: Vec::new(),
            image_infos: ImageInfos::new(),
            sql_failures: Vec::new(),
            connection_failure: None,
            sql_transaction: 0,
            sql_rolled_back: false,
            sql_last_transaction: 0,
            sql_batch_calls: Vec::new(),
            sql_blob_writer: None,
            sql_last_blob_writer: 0,
            sql_blob_appends: Vec::new(),
            #[cfg(test)]
            sql_failed_queries: 0,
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
