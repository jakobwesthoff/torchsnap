// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Host services
//
// Everything the core needs from the program that embeds it and
// cannot do itself, in two traits: `SystemServices` for the operating
// system and `ShellServices` for the app around the core. A capability
// gets the one it calls, so the one that writes the clipboard cannot
// quit the app. `torchsnap-app` implements both over
// `torchsnap-platform` and its window registry.
// =========================================================

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::entry_icon::EntryIcon;
use crate::host_api::clipboard::{ClipContent, OnChange, WatchHandle, WriteMarks};
use crate::host_api::shortcuts::Shortcut;
use crate::host_api::user_stamp::UserStamp;
use torchsnap_base::error::{Cause, Chain, SharedError};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::permissions::LaunchableKind;
use torchsnap_gadget_manifest::permissions::SystemAction;

/// What a host service could not do. The variant says which service
/// failed, for a caller that branches on it, and the source is what the
/// host reported.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("open the URL")]
    OpenUrl(#[source] Cause),
    #[error("open the path")]
    OpenPath(#[source] Cause),
    #[error("reveal the path")]
    RevealPath(#[source] Cause),
    #[error("write to the clipboard")]
    Clipboard(#[source] Cause),
    #[error("watch the clipboard")]
    ClipboardWatch(#[source] Cause),
    #[error("ask for a file")]
    PickFile(#[source] Cause),
    #[error("run the system action")]
    SystemAction(#[source] Cause),
    #[error("change dark mode")]
    DarkMode(#[source] Cause),
    #[error("list or open the launchables")]
    Launchables(#[source] Cause),
    /// The host could not carry out a shortcut registration. The
    /// outcome is unknown: the host may or may not have applied the
    /// registrations.
    #[error("register the shortcuts")]
    Shortcuts(#[source] Cause),
}

impl HostError {
    /// The host's cause without the variant around it, for an error that
    /// words the step itself.
    pub fn into_cause(self) -> Cause {
        match self {
            Self::OpenUrl(source)
            | Self::OpenPath(source)
            | Self::RevealPath(source)
            | Self::Clipboard(source)
            | Self::ClipboardWatch(source)
            | Self::PickFile(source)
            | Self::SystemAction(source)
            | Self::DarkMode(source)
            | Self::Launchables(source)
            | Self::Shortcuts(source) => source,
        }
    }

    /// What the host reported, its causes on one line and without the
    /// variant's own words. Gadgets see this text, so it stays what the
    /// host's message was before the error had a type.
    pub fn reported(&self) -> String {
        match std::error::Error::source(self) {
            Some(cause) => Chain(cause).to_string(),
            None => self.to_string(),
        }
    }
}

/// What the file panel answered: the chosen path, `None` for a cancel, or
/// why no panel could be shown.
pub type PickedPath = Result<Option<PathBuf>, HostError>;

/// One shortcut to register with the OS.
pub struct ShortcutRegistration {
    /// Where the combo is stored. The host reports a refusal by this
    /// key.
    pub settings_key: String,
    pub shortcut: Shortcut,
    /// What a key-down of the shortcut does. The binary that registers
    /// the shortcut calls it on its own thread of choice.
    pub on_press: Arc<dyn Fn() + Send + Sync>,
}

/// How long an open waits for the system: until `deadline`, or until
/// `cancel` is set, whichever comes first. The default waits as long as
/// the open takes. A gadget's open gets the ceiling of its call and the
/// call's abort flag.
#[derive(Clone, Debug, Default)]
pub struct OpenLimit {
    pub deadline: Option<Instant>,
    pub cancel: Option<Arc<AtomicBool>>,
}

/// How long an open that Torchsnap makes for itself, from one of its
/// windows, waits for the system, so that an open that does not
/// return holds its thread no longer than this. The cut ends only the
/// wait: what the system already started may still open.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

impl OpenLimit {
    /// No limit: the open waits as long as the system takes.
    pub fn none() -> Self {
        Self::default()
    }
}

/// One application or settings pane as the host hands it to a gadget: the
/// `launchable` record of the host interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostLaunchable {
    /// A hash that names it within its kind.
    pub id: String,
    pub name: String,
    pub keywords: Vec<String>,
    pub path: Option<String>,
    /// The reference of its icon, see [`SystemServices::launchable_icon`].
    pub icon: String,
}

/// What the host asks of the operating system. No call needs a window or
/// the main thread.
pub trait SystemServices: Send + Sync + 'static {
    // -------------------------------------------------------
    // Opening things and the clipboard
    // -------------------------------------------------------

    /// The opens wait for the system until `limit` is reached, then stop
    /// waiting and fail.
    fn open_url(&self, url: &str, limit: &OpenLimit) -> Result<(), HostError>;
    fn open_path(&self, path: &str, limit: &OpenLimit) -> Result<(), HostError>;
    fn reveal_path(&self, path: &str, limit: &OpenLimit) -> Result<(), HostError>;

    /// Puts `contents` on the clipboard as one copy, with `marks` beside
    /// them.
    fn write_clipboard(
        &self,
        contents: Vec<ClipContent>,
        marks: &WriteMarks,
    ) -> Result<(), HostError>;

    /// Calls `on_change` for each change of the clipboard until the handle
    /// is dropped. The drop waits for a callback that runs, see
    /// [`WatchHandle`].
    fn watch_clipboard(&self, on_change: OnChange) -> Result<WatchHandle, HostError>;

    // -------------------------------------------------------
    // Actions of the computer
    // -------------------------------------------------------

    /// The actions this computer offers, in the order of
    /// [`SystemAction::ALL`].
    fn system_actions(&self) -> Vec<SystemAction>;

    /// Starts `action` and answers once the system took it on, or with what
    /// it reported. The system may wait for the user's consent, and nothing
    /// ends an action that started: a receiver dropped early leaves it
    /// running. The work runs on a thread that quit does not wait for.
    fn start_system_action(
        &self,
        action: SystemAction,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>>;

    /// Whether the computer's dark mode is on, `None` where it has none or
    /// where it cannot be read. Asks the system, so it can take as long as a
    /// short command.
    fn dark_mode(&self) -> Option<bool>;

    /// Turns dark mode on or off and answers as
    /// [`Self::start_system_action`] does.
    fn start_set_dark_mode(
        &self,
        enabled: bool,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>>;

    // -------------------------------------------------------
    // Applications and settings panes
    // -------------------------------------------------------

    /// Lists everything of `kind` and answers on the returned channel
    /// before the icons are drawn. `icon_drawn` is called for each picture
    /// that takes the place of a glyph afterwards, from whatever thread
    /// draws it.
    fn start_list_launchables(
        &self,
        kind: LaunchableKind,
        icon_drawn: Box<dyn Fn() + Send>,
    ) -> tokio::sync::oneshot::Receiver<Result<Vec<HostLaunchable>, HostError>>;

    /// Opens the launchable `id` of `kind`, waiting as an open does. An id
    /// the last list of the kind did not hand out fails.
    fn open_launchable(
        &self,
        kind: LaunchableKind,
        id: &str,
        limit: &OpenLimit,
    ) -> Result<(), HostError>;

    /// What draws the icon behind `reference`: a glyph until the picture is
    /// drawn, and `None` for a reference no list handed out.
    fn launchable_icon(&self, reference: &str) -> Option<EntryIcon>;
}

/// What the host asks of the app around it: its windows, the launcher, the
/// global shortcuts and the user's interactions.
pub trait ShellServices: Send + Sync + 'static {
    // -------------------------------------------------------
    // Windows and the launcher
    // -------------------------------------------------------

    /// Opens the system's file panel for one file and answers with the
    /// path the user chose, or `None` when the user cancelled. `prompt` is
    /// the caption of the panel's confirm button. The panel lists all
    /// files and cannot be closed from here: a receiver dropped before the
    /// user answers leaves the panel on screen and its answer is
    /// discarded.
    fn pick_file(&self, prompt: &str) -> tokio::sync::oneshot::Receiver<PickedPath>;

    fn quit(&self);

    /// Show Settings, at the section of `gadget_id` when given.
    fn show_settings(&self, gadget_id: Option<&GadgetId>);

    fn show_devtools(&self);

    /// Check for a new version of Torchsnap and show the update window
    /// with the answer.
    fn check_for_updates(&self);

    /// The launcher's global shortcut was pressed.
    fn on_launcher_shortcut(&self);

    /// Show the launcher on the view `request` names of a gadget, with the
    /// request's argument and query.
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &GadgetId,
        request: crate::host_api::commands::types::ViewRequest,
    );

    // -------------------------------------------------------
    // Global shortcuts
    // -------------------------------------------------------

    /// Make exactly `registrations` the registered global shortcuts:
    /// drop the earlier ones, register these one by one. Returns the
    /// settings key and the error for each shortcut the OS refused, so
    /// that one refused combo costs only itself.
    ///
    /// `Err` means the host could not carry the request out, for example
    /// because the thread that registers did not answer in time. The
    /// outcome is unknown: the host may or may not have applied the
    /// registrations.
    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> Result<BTreeMap<String, SharedError>, HostError>;

    // -------------------------------------------------------
    // User interaction
    // -------------------------------------------------------

    /// The user interaction a press of a gadget's global shortcut is. The
    /// host numbers every interaction with the launcher, and the press
    /// counts as one. The stamp rides on the call the gadget runs for the
    /// press and on the requests it starts, so a request that finishes
    /// within [`UserStamp::TTL`] may still dismiss the launcher. `None`
    /// when the host keeps no count.
    fn interaction_stamp(&self) -> Option<UserStamp>;

    /// Effects a gadget's background call asked for and the core let
    /// through: `dismiss`, `show-message`. `stamp` is the interaction the
    /// call descends from, `None` once it is older than
    /// [`UserStamp::TTL`] or when there never was one. The host acts
    /// on an effect only while the launcher is on screen, and on a
    /// `dismiss` only while no later interaction happened. May be called
    /// from any thread.
    fn apply_gadget_effects(
        &self,
        gadget_id: &GadgetId,
        stamp: Option<UserStamp>,
        effects: Vec<torchsnap_gadget_ui::Effect>,
    );
}

#[cfg(test)]
#[path = "host_error_tests.rs"]
mod error_tests;

// =========================================================
// Test double
// =========================================================

#[cfg(any(test, feature = "test-support"))]
#[path = "host_testing.rs"]
pub mod testing;
