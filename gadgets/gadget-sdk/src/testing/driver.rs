// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Drive a gadget the way the host does, against the fakes.
//!
//! The drivers call the same typed core the host's calls reach, so the
//! gadget's value is held, gated and answered the way it is in the
//! component. What the host would do with the answer afterwards is
//! checked here, because no host runs in a test: a test fails when the
//! gadget asks for an effect that the host drops at that entry point, and
//! when a message of the gadget does not survive the JSON the host carries
//! it in.
//!
//! Each driver ends the way a host call ends, with `runtime::end_of_call`,
//! so the gadget publishes its catalog to the fake at the same moments it
//! would to the host.

use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use torchsnap_gadget_ui_host::model;

use serde::{Serialize, de::DeserializeOwned};
use std::fmt;
use std::time::Duration;

use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::{Cmd, Effect, QueryResponse, Sub};
use torchsnap_gadget_ui_host::model::Caps;

use super::state::ClipboardCopy;
use super::state::{self, ChosenFile, StartedRequest};
use super::{Fakes, answer, manifest};
use crate::command::{CommandError, CommandResult};
use crate::dark_mode::DarkModeError;
use crate::filesystem::PickError;
use crate::http::{HttpError, HttpResponse};
use crate::images::{ImageError, OutputFormat, TransformedImage};
use crate::launchables::{Launchable, LaunchablesError};
use crate::runtime::{self, Dropped, Entry};
use crate::system_actions::SystemActionError;
use crate::views::GadgetViews;
use crate::website_metadata::{Metadata, WebsiteMetadataError};
use crate::{Gadget, GadgetEvent, StatsReply, data, executor};

/// A started gadget. The value itself stays in the SDK's cell, as it
/// does in the host; this is the handle a test passes to the drivers.
pub struct TestGadget<G: Gadget> {
    gadget: PhantomData<fn() -> G>,
    start_effects: Vec<Effect>,
}

impl<G: Gadget> TestGadget<G> {
    /// The effects the start and the tasks it began asked for, which the
    /// host reads with the first `update` after `start`: only
    /// `rerun_query`, `report_problem` and `clear_problem` survive
    /// there.
    pub fn start_effects(&self) -> &[Effect] {
        &self.start_effects
    }
}

// =========================================================
// Starting
// =========================================================

/// Start `G` on fresh fakes, seeded from the `manifest.toml` of the crate
/// under test (`CARGO_MANIFEST_DIR`, which cargo sets while it runs the
/// tests). A gadget that is held on this thread is stopped first.
pub fn start<G: Gadget + GadgetViews>() -> Result<TestGadget<G>, String> {
    start_with::<G>(|_| {})
}

/// [`start`], with `setup` run on the fresh fakes before the gadget
/// starts. It sees the manifest's settings already, so it can override
/// them.
pub fn start_with<G: Gadget + GadgetViews>(
    setup: impl FnOnce(&Fakes),
) -> Result<TestGadget<G>, String> {
    start_from_with::<G>(&crate_dir()?, setup)
}

/// [`start`] with the manifest of `manifest_dir`.
pub fn start_from<G: Gadget + GadgetViews>(manifest_dir: &Path) -> Result<TestGadget<G>, String> {
    start_from_with::<G>(manifest_dir, |_| {})
}

pub fn start_from_with<G: Gadget + GadgetViews>(
    manifest_dir: &Path,
    setup: impl FnOnce(&Fakes),
) -> Result<TestGadget<G>, String> {
    runtime::stop();
    let fakes = super::fakes();
    let manifest = manifest::load(manifest_dir)?;
    // The host loads a gadget with keys it does not read, or with a
    // database bound past its cap, and warns in the gadget's console, so
    // the test goes on and its output carries the same warning.
    for warning in manifest.iter().flat_map(|m| {
        m.unknown_key_warnings()
            .into_iter()
            .chain(m.max_size_warning())
    }) {
        eprintln!("{warning}");
    }
    check_prefixes::<G>(manifest.as_ref(), manifest_dir)?;
    for view in G::views() {
        torchsnap_gadget_manifest::validate_entry_id("view", &view.name)
            .map_err(|error| error.to_string())?;
    }
    let defined: Vec<String> = G::views().into_iter().map(|view| view.name).collect();
    check_view_items(manifest.as_ref(), &defined)?;
    state::with(|s| s.views = defined);
    setup(&fakes);
    let start_effects = start_and_drive::<G>()?;
    Ok(TestGadget {
        gadget: PhantomData,
        start_effects,
    })
}

/// Each view item of the settings page names a view the gadget defines.
/// The host finds out at the page's first open and shows the item as
/// broken, so the test says it earlier.
fn check_view_items(
    manifest: Option<&torchsnap_gadget_manifest::Manifest>,
    defined: &[String],
) -> Result<(), String> {
    let sections = manifest
        .and_then(|manifest| manifest.settings_page.as_ref())
        .into_iter()
        .flat_map(|page| &page.sections);
    for item in sections.flat_map(|section| &section.items) {
        if let torchsnap_gadget_manifest::page::Item::View { view, .. } = item
            && !defined.contains(view)
        {
            return Err(format!(
                "the settings page's view item names the view `{view}`, which the gadget does \
                 not define: list it in define_gadget!(.., views: [..])"
            ));
        }
    }
    Ok(())
}

/// Start the gadget and run the tasks its start began, as `enable` does,
/// and take what that asked of the host.
fn start_and_drive<G: Gadget>() -> Result<Vec<Effect>, String> {
    let dropped = runtime::start::<G>()?;
    fail_on_drops(&dropped);
    let driven = drive_until_idle::<G>(Entry::Unstamped);
    fail_on_drops(&driven.dropped);
    runtime::hold(driven.effects);
    runtime::end_of_call::<G>();
    check_subscriptions::<G>();
    let effects = runtime::take_held_effects();
    fail_on_unknown_views(&effects);
    Ok(effects)
}

/// Stop the gadget and start a new value of it on the same fakes, as the
/// host does when the user switches the gadget off and on.
pub fn restart<G: Gadget>(gadget: &mut TestGadget<G>) -> Result<(), String> {
    runtime::stop();
    state::with(|s| s.instance_publishes_from = s.published.len());
    gadget.start_effects = start_and_drive::<G>()?;
    Ok(())
}

fn crate_dir() -> Result<PathBuf, String> {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| {
            "CARGO_MANIFEST_DIR is not set; start the gadget with `start_from`".to_owned()
        })
}

/// A bundled gadget's prefixes in code, its search prefixes and its views'
/// together, are the ones `bundled.toml` lists for it, since the host
/// reserves those before the gadget runs. The list sits beside the
/// gadget's directory, as `gadgets/bundled.toml` does. A gadget it does
/// not name, or one without such a list or a manifest, has nothing to
/// compare. A manifest that still names prefixes the parse has refused.
fn check_prefixes<G: Gadget + GadgetViews>(
    manifest: Option<&torchsnap_gadget_manifest::Manifest>,
    manifest_dir: &Path,
) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct Bundled {
        gadgets: Vec<String>,
        #[serde(default)]
        prefixes: std::collections::BTreeMap<String, Vec<String>>,
    }

    let Some(manifest) = manifest else {
        return Ok(());
    };
    let id = manifest.gadget.id.as_str();
    let path = manifest_dir.join("../bundled.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let bundled: Bundled =
        toml::from_str(&text).map_err(|error| format!("parse {}: {error}", path.display()))?;
    if !bundled.gadgets.iter().any(|listed| listed == id) {
        return Ok(());
    }
    let mut listed = bundled.prefixes.get(id).cloned().unwrap_or_default();
    listed.sort();
    let mut declared: Vec<String> = G::PREFIXES
        .iter()
        .map(|p| (*p).to_owned())
        .chain(G::views().into_iter().filter_map(|view| view.prefix))
        .collect();
    declared.sort();
    if declared == listed {
        return Ok(());
    }
    Err(format!(
        "the gadget's PREFIXES and view prefixes {declared:?} differ from the prefixes {listed:?} that {} lists for `{id}`",
        path.display()
    ))
}

// =========================================================
// Calling
// =========================================================

/// `Gadget::query` for a query without a prefix.
pub fn query<G: Gadget>(
    gadget: &TestGadget<G>,
    query: &str,
) -> (QueryResponse<G::Msg>, Cmd<G::Msg>) {
    query_for::<G>(gadget, None, query)
}

/// `Gadget::query` for a query behind `prefix`.
pub fn query_with_prefix<G: Gadget>(
    gadget: &TestGadget<G>,
    prefix: &str,
    query: &str,
) -> (QueryResponse<G::Msg>, Cmd<G::Msg>) {
    query_for::<G>(gadget, Some(prefix), query)
}

fn query_for<G: Gadget>(
    _gadget: &TestGadget<G>,
    prefix: Option<&str>,
    query: &str,
) -> (QueryResponse<G::Msg>, Cmd<G::Msg>) {
    let mut request = crate::QueryRequest::new(query);
    request.matched_prefix = prefix.map(str::to_owned);
    let done = runtime::query::<G>(&request)
        .unwrap_or_else(|why| panic!("the query did not reach the gadget: {why}"));
    fail_on_drops(&done.dropped);
    for row in done.value.rows() {
        for (slot, action) in row.item.actions().iter() {
            assert_survives(&action.command, || {
                format!("the {slot:?} action of the row `{}`", row.item.key())
            });
        }
    }
    // The host drops an inline view the manifest does not grant before it
    // validates the answer, and keeps the rows. Without a loaded manifest
    // the fakes limit nothing.
    if done.value.inline.is_some() {
        let granted = state::with(|s| s.permissions.as_ref().is_none_or(|p| p.inline_view));
        assert!(
            granted,
            "the host drops the inline view of the answer to {query:?}: the gadget has no \
             `inline-view` permission; grant it with `inline-view = true` under `[permissions]` \
             in manifest.toml"
        );
    }
    // The host validates every answer: a tree it refuses fails the test,
    // naming the rule.
    if let Err(refusal) = answer::checked_trees(&done.value) {
        panic!(
            "the host refuses the answer to {query:?} ({:?}): {refusal}",
            refusal.kind
        );
    }
    // The tasks the query started run to their first wait. Their effects
    // have no reply to ride on, so the host reads them with the next
    // `update`; the test sees them here.
    let driven = drive_until_idle::<G>(Entry::Unstamped);
    fail_on_drops(&driven.dropped);
    runtime::end_of_call::<G>();
    (done.value, checked(Cmd::from_effects(driven.effects)))
}

/// Deliver `event` and return what the host would act on.
pub fn update<G: Gadget>(_gadget: &mut TestGadget<G>, event: GadgetEvent<G::Msg>) -> Cmd<G::Msg> {
    let entry = match &event {
        GadgetEvent::Msg(message) => {
            assert_survives(message, || "the message of the action".to_owned());
            Entry::Result
        }
        GadgetEvent::Shortcut(_) => Entry::Shortcut,
        GadgetEvent::SettingChanged { .. } => Entry::Setting,
        GadgetEvent::SettingsAction(_) => Entry::SettingsAction,
        GadgetEvent::ClipboardChanged => Entry::ClipboardChange,
    };
    let done = runtime::dispatch::<G>(entry, event)
        .unwrap_or_else(|why| panic!("the event did not reach the gadget: {why}"));
    fail_on_drops(&done.dropped);
    // The host drops an extension it does not know, so the test sees what
    // the host would act on.
    let value = without_unknown_extensions(done.value);
    if matches!(entry, Entry::Result | Entry::SettingsAction) {
        fail_on_a_message_beside_effects(&value.effects());
    }
    for effect in &value.effects() {
        assert!(
            runtime::honoured(entry, effect),
            "the host drops the {} effect of a {}",
            effect.name(),
            entry.name()
        );
    }
    // A task that a user event started inherits its stamp, so its message
    // may dismiss the launcher or show a line. A task a setting change
    // started has none to inherit.
    let tasks_entry = match entry {
        Entry::Result | Entry::Shortcut | Entry::SettingsAction => Entry::Task,
        _ => Entry::Unstamped,
    };
    let driven = drive::<G>(tasks_entry);
    checked(Cmd::batch([value, driven]))
}

/// The user copies something: `update` runs if the gadget hears of it.
///
/// In the app, a write of the gadget without the mark `own_write` comes back
/// to it as a copy. The fakes do not play that: play it with this function.
pub fn copy<G: Gadget>(gadget: &mut TestGadget<G>, copy: ClipboardCopy) -> Cmd<G::Msg> {
    copies(gadget, vec![copy])
}

/// Several copies made while the gadget was busy: all wait when the first
/// event arrives, and the host settles them together after the last.
///
/// The gadget hears of a copy with [`Sub::clipboard`] among its
/// subscriptions.
pub fn copies<G: Gadget>(gadget: &mut TestGadget<G>, copies: Vec<ClipboardCopy>) -> Cmd<G::Msg> {
    if !subscriptions(gadget).contains(&Sub::Clipboard) {
        return Cmd::none();
    }
    if state::with(|s| s.clipboard_watch_fails) {
        return Cmd::none();
    }
    let arrived: Vec<u64> = copies
        .into_iter()
        .filter_map(super::host::clipboard_watch::arrive)
        .collect();
    let answers: Vec<_> = arrived
        .iter()
        .map(|_| update(gadget, GadgetEvent::ClipboardChanged))
        .collect();
    if let Some(&through) = arrived.last() {
        state::with(|s| s.copies.settle(&(), through));
    }
    Cmd::batch(answers)
}

/// Run the tasks that are ready and return the effects their messages
/// asked for, judged as `entry`. Ends the call the way the host's does.
fn drive<G: Gadget>(entry: Entry) -> Cmd<G::Msg> {
    let driven = drive_until_idle::<G>(entry);
    fail_on_drops(&driven.dropped);
    runtime::end_of_call::<G>();
    check_subscriptions::<G>();
    checked(Cmd::from_effects(driven.effects))
}

/// The host reads the gadget's subscriptions with each answer, and drops the
/// one to the clipboard of a gadget without the permission.
fn check_subscriptions<G: Gadget>() {
    let listens = runtime::subscriptions::<G>().is_ok_and(|list| list.contains(&Sub::Clipboard));
    let granted = state::with(|s| s.permissions.as_ref().is_none_or(|p| p.clipboard_watch));
    assert!(
        !listens || granted,
        "the host drops the subscription to the clipboard: the manifest lacks \
         `clipboard-watch = true` under [permissions]"
    );
}

/// How many calls the host would make for one wake before a test calls the
/// gadget a runaway.
pub(super) const MAX_WAKES: usize = 100;

/// Run what is ready, and again while the gadget asks to be called again
/// (its tasks are still ready after one call's round bound), as the host
/// does with a call that carries no event.
pub(super) fn drive_until_idle<G: Gadget>(entry: Entry) -> runtime::Driven {
    let mut all = runtime::Driven::default();
    for _ in 0..MAX_WAKES {
        let driven = runtime::drive_as::<G>(entry);
        all.effects.extend(driven.effects);
        all.dropped.extend(driven.dropped);
        if !driven.more {
            return all;
        }
    }
    panic!("the gadget keeps waking itself: its tasks were still ready after {MAX_WAKES} calls")
}

// =========================================================
// Requests, time and timers
//
// A task that awaits a request leaves it pending. The test says how the
// host answers it, and the answer reaches the gadget the way a
// `completed` event does: the task wakes, its message reaches `update`,
// and the effects of that come back.
// =========================================================

/// What a started request is.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    Http,
    Command,
    Metadata,
    Sleep,
    Pick,
    SystemAction,
    /// A change of the dark mode.
    DarkMode,
    /// A list of launchables.
    Launchables,
    /// A transformation of a picture.
    Transform,
}

impl fmt::Display for RequestKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RequestKind::Http => "http",
            RequestKind::Command => "command",
            RequestKind::Metadata => "website-metadata",
            RequestKind::Sleep => "sleep",
            RequestKind::Pick => "pick-file",
            RequestKind::SystemAction => "system-action",
            RequestKind::DarkMode => "dark-mode",
            RequestKind::Launchables => "launchables",
            RequestKind::Transform => "transform",
        })
    }
}

/// A request the gadget started that nothing answered or cancelled yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRequest {
    pub id: u64,
    pub kind: RequestKind,
    /// The URL, the binary, the domain, the time of a sleep, `on` or `off`
    /// for dark mode, or the output of a transformation such as
    /// `webp-lossy`.
    pub target: String,
    /// The session whose task started it, `None` for the gadget scope.
    pub session: Option<u64>,
}

impl fmt::Display for PendingRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.kind, self.target)
    }
}

/// The requests the gadget scope waits on, oldest first. The requests of a
/// view's session are listed by the session.
pub fn pending() -> Vec<PendingRequest> {
    pending_of(None)
}

/// The requests of `session`, or of the gadget scope for `None`, that
/// nothing answered or cancelled, oldest first.
pub(super) fn pending_of(session: Option<u64>) -> Vec<PendingRequest> {
    let wanted = match session {
        Some(session) => crate::executor::Owner::Session(session),
        None => crate::executor::Owner::Gadget,
    };
    state::with(|s| {
        s.requests
            .started
            .iter()
            .filter(|(id, _)| {
                !s.requests.answered.contains(id)
                    && !s.requests.cancelled.contains(id)
                    && s.requests
                        .owners
                        .get(id)
                        .copied()
                        .unwrap_or(crate::executor::Owner::Gadget)
                        == wanted
            })
            .map(|(id, request)| {
                let (kind, target) = match request {
                    StartedRequest::Http(request) => (RequestKind::Http, request.url.clone()),
                    StartedRequest::Command { binary, .. } => {
                        (RequestKind::Command, binary.clone())
                    }
                    StartedRequest::Metadata(domain) => (RequestKind::Metadata, domain.clone()),
                    StartedRequest::Sleep(ms) => (RequestKind::Sleep, format!("{ms} ms")),
                    StartedRequest::Pick(extensions) => (RequestKind::Pick, extensions.join(", ")),
                    StartedRequest::SystemAction(action) => {
                        (RequestKind::SystemAction, action.name().to_owned())
                    }
                    StartedRequest::SetDarkMode(enabled) => (
                        RequestKind::DarkMode,
                        if *enabled { "on" } else { "off" }.to_owned(),
                    ),
                    StartedRequest::ListLaunchables(kind) => {
                        (RequestKind::Launchables, kind.name().to_owned())
                    }
                    StartedRequest::Transform { output, .. } => {
                        (RequestKind::Transform, output_name(*output).to_owned())
                    }
                };
                PendingRequest {
                    id: *id,
                    kind,
                    target,
                    session,
                }
            })
            .collect()
    })
}

/// The name of an output in the WIT, by which a test picks a transformation.
fn output_name(output: OutputFormat) -> &'static str {
    match output {
        OutputFormat::Png => "png",
        OutputFormat::Tiff => "tiff",
        OutputFormat::WebpLossless => "webp-lossless",
        OutputFormat::WebpLossy(_) => "webp-lossy",
        OutputFormat::Jpeg(_) => "jpeg",
    }
}

/// Which pending request of one kind a test means: its position among
/// the pending requests of that kind (oldest is 0), or its URL, binary or
/// domain.
pub trait RequestPick: fmt::Debug {
    fn pick(&self, of_kind: &[PendingRequest]) -> Option<u64>;
}

impl RequestPick for usize {
    fn pick(&self, of_kind: &[PendingRequest]) -> Option<u64> {
        of_kind.get(*self).map(|request| request.id)
    }
}

impl RequestPick for &str {
    fn pick(&self, of_kind: &[PendingRequest]) -> Option<u64> {
        of_kind
            .iter()
            .find(|request| request.target == *self)
            .map(|request| request.id)
    }
}

/// The pending request `pick` names among the gadget's own and, when
/// `session` is given, those of that view session, or a failed test that
/// lists them.
fn pick_pending_of(session: Option<u64>, kind: RequestKind, pick: &dyn RequestPick) -> u64 {
    let all = pending_of(session);
    let of_kind: Vec<PendingRequest> = all
        .iter()
        .filter(|request| request.kind == kind)
        .cloned()
        .collect();
    pick.pick(&of_kind).unwrap_or_else(|| {
        let list: Vec<String> = all.iter().map(ToString::to_string).collect();
        panic!(
            "no pending {kind} request matches {pick:?}; the gadget waits on: [{}]",
            list.join(", ")
        )
    })
}

/// A `200` response with `body`.
pub fn http_ok(body: impl Into<Vec<u8>>) -> Result<HttpResponse, HttpError> {
    Ok(HttpResponse::new(200, body))
}

/// Tell the gadget that the host finished request `id`, and run what that
/// wakes. The message of the task is judged as one the host tied to a user
/// event: the answers the test gives assume that the request inherited a
/// stamp that is still live, which only an action, not a sleep or a timer,
/// can give it.
fn deliver<G: Gadget>(id: u64) -> Cmd<G::Msg> {
    deliver_as::<G>(id, Entry::Task)
}

/// [`deliver`], judging the messages as `entry`.
pub(super) fn deliver_as<G: Gadget>(id: u64, entry: Entry) -> Cmd<G::Msg> {
    executor::deliver(id);
    drive::<G>(entry)
}

/// What the driver of the gadget and the session of a view do alike: the
/// host answers a request, and time passes. The two differ in whose
/// requests they answer and in how a finished request reaches the code
/// under test; the rest is here once.
pub(super) trait Driven {
    /// What the driven code answers with.
    type Msg;

    /// The session whose requests the driver answers beside the gadget's,
    /// or `None` for the gadget's own driver.
    fn session(&self) -> Option<u64>;

    /// The host finished request `id`: tell the code under test, with the
    /// stamp the request inherited, if it did.
    fn answered(&mut self, id: u64) -> Cmd<Self::Msg>;

    /// The sleep `id` ran out, the user answered the file panel `id`, or
    /// the host listed the launchables of request `id`: run the task it
    /// woke. None of these carries a stamp, as the host judges it.
    fn woken(&mut self, id: u64) -> Cmd<Self::Msg>;

    /// The host answers the HTTP request `pick` names with `outcome`.
    fn answer_http(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<HttpResponse, HttpError>,
    ) -> Cmd<Self::Msg> {
        let id = pick_pending_of(self.session(), RequestKind::Http, &pick);
        Fakes::current().finish_http(id, outcome);
        self.answered(id)
    }

    /// The host answers the command request `pick` names with `outcome`.
    fn answer_command(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<CommandResult, CommandError>,
    ) -> Cmd<Self::Msg> {
        let id = pick_pending_of(self.session(), RequestKind::Command, &pick);
        Fakes::current().finish_command(id, outcome);
        self.answered(id)
    }

    /// The host answers the website-metadata request `pick` names.
    fn answer_metadata(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<Metadata, WebsiteMetadataError>,
    ) -> Cmd<Self::Msg> {
        let id = pick_pending_of(self.session(), RequestKind::Metadata, &pick);
        Fakes::current().finish_metadata(id, outcome);
        self.answered(id)
    }

    /// The user answers the file panel `pick` names: a chosen file, `None`
    /// for a cancel, or the host's failure. What follows has no stamp.
    fn answer_pick(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<Option<ChosenFile>, PickError>,
    ) -> Cmd<Self::Msg> {
        let id = pick_pending_of(self.session(), RequestKind::Pick, &pick);
        Fakes::current().finish_pick(id, outcome);
        self.woken(id)
    }

    /// The system took on the action `pick` names, or reported a failure.
    fn answer_system_action(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<(), SystemActionError>,
    ) -> Cmd<Self::Msg> {
        let id = pick_pending_of(self.session(), RequestKind::SystemAction, &pick);
        Fakes::current().finish_system_action(id, outcome);
        self.answered(id)
    }

    /// The system made the dark mode change `pick` names, or reported a
    /// failure.
    fn answer_dark_mode(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<(), DarkModeError>,
    ) -> Cmd<Self::Msg> {
        let id = pick_pending_of(self.session(), RequestKind::DarkMode, &pick);
        Fakes::current().finish_dark_mode(id, outcome);
        self.answered(id)
    }

    /// The host listed what `pick` asked for, or reported a failure.
    fn answer_launchables(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<Vec<Launchable>, LaunchablesError>,
    ) -> Cmd<Self::Msg> {
        let id = pick_pending_of(self.session(), RequestKind::Launchables, &pick);
        Fakes::current().finish_launchables(id, outcome);
        self.woken(id)
    }

    /// The host wrote the picture `pick` names, or reported a failure.
    fn answer_transform(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<TransformedImage, ImageError>,
    ) -> Cmd<Self::Msg> {
        let id = pick_pending_of(self.session(), RequestKind::Transform, &pick);
        Fakes::current().finish_transform(id, outcome);
        self.answered(id)
    }

    /// Let `duration` pass on the test's clock: every sleep that runs out
    /// within it finishes, earliest first, and its task runs.
    fn elapse(&mut self, duration: Duration) -> Cmd<Self::Msg> {
        let advanced = duration.as_millis().min(u128::from(u64::MAX)) as u64;
        let target = state::with(|s| s.requests.clock_ms.saturating_add(advanced));
        let mut effects = Vec::new();
        // Time moves from sleep to sleep, so a sleep that a woken task starts
        // runs out within the duration when it fits, as it does in the host.
        while let Some((due, id)) = earliest_sleep_due_by(target, self.session()) {
            state::with(|s| s.requests.clock_ms = s.requests.clock_ms.max(due));
            Fakes::current().finish_sleep(id);
            effects.push(self.woken(id));
        }
        state::with(|s| s.requests.clock_ms = target);
        Cmd::batch(effects)
    }
}

impl<G: Gadget> Driven for TestGadget<G> {
    type Msg = G::Msg;

    fn session(&self) -> Option<u64> {
        None
    }

    fn answered(&mut self, id: u64) -> Cmd<G::Msg> {
        deliver::<G>(id)
    }

    fn woken(&mut self, id: u64) -> Cmd<G::Msg> {
        deliver_as::<G>(id, Entry::Unstamped)
    }
}

/// The host answers the HTTP request `pick` names with `outcome`.
pub fn answer_http<G: Gadget>(
    gadget: &mut TestGadget<G>,
    pick: impl RequestPick,
    outcome: Result<HttpResponse, HttpError>,
) -> Cmd<G::Msg> {
    Driven::answer_http(gadget, pick, outcome)
}

/// The host answers the command request `pick` names with `outcome`.
pub fn answer_command<G: Gadget>(
    gadget: &mut TestGadget<G>,
    pick: impl RequestPick,
    outcome: Result<CommandResult, CommandError>,
) -> Cmd<G::Msg> {
    Driven::answer_command(gadget, pick, outcome)
}

/// The host answers the website-metadata request `pick` names.
pub fn answer_metadata<G: Gadget>(
    gadget: &mut TestGadget<G>,
    pick: impl RequestPick,
    outcome: Result<Metadata, WebsiteMetadataError>,
) -> Cmd<G::Msg> {
    Driven::answer_metadata(gadget, pick, outcome)
}

/// The user answers the file panel `pick` names: they chose a file,
/// cancelled (`Ok(None)`), or the host failed the pick. As in the host, the
/// answer no longer counts as following a user action, so a `dismiss` or a
/// `show-message` after it fails the test.
pub fn answer_pick<G: Gadget>(
    gadget: &mut TestGadget<G>,
    pick: impl RequestPick,
    outcome: Result<Option<ChosenFile>, PickError>,
) -> Cmd<G::Msg> {
    Driven::answer_pick(gadget, pick, outcome)
}

/// The system took on the action `pick` names, or reported a failure.
pub fn answer_system_action<G: Gadget>(
    gadget: &mut TestGadget<G>,
    pick: impl RequestPick,
    outcome: Result<(), SystemActionError>,
) -> Cmd<G::Msg> {
    Driven::answer_system_action(gadget, pick, outcome)
}

/// The system made the dark mode change `pick` names (`"on"`, `"off"` or its
/// position), or reported a failure.
pub fn answer_dark_mode<G: Gadget>(
    gadget: &mut TestGadget<G>,
    pick: impl RequestPick,
    outcome: Result<(), DarkModeError>,
) -> Cmd<G::Msg> {
    Driven::answer_dark_mode(gadget, pick, outcome)
}

/// The host listed what `pick` (`"application"`, `"settings-pane"` or its
/// position) asked for, or reported a failure. As in the host, the list
/// does not count as following a user action, so a `dismiss` or a
/// `show-message` after it fails the test.
pub fn answer_launchables<G: Gadget>(
    gadget: &mut TestGadget<G>,
    pick: impl RequestPick,
    outcome: Result<Vec<Launchable>, LaunchablesError>,
) -> Cmd<G::Msg> {
    Driven::answer_launchables(gadget, pick, outcome)
}

/// The host wrote the picture `pick` (the output, such as `"webp-lossy"`,
/// or its position) names, or reported a failure.
pub fn answer_transform<G: Gadget>(
    gadget: &mut TestGadget<G>,
    pick: impl RequestPick,
    outcome: Result<TransformedImage, ImageError>,
) -> Cmd<G::Msg> {
    Driven::answer_transform(gadget, pick, outcome)
}

/// Let `duration` pass on the test's clock: every sleep that runs out
/// within it finishes, earliest first, and its task runs.
pub fn elapse<G: Gadget>(gadget: &mut TestGadget<G>, duration: Duration) -> Cmd<G::Msg> {
    Driven::elapse(gadget, duration)
}

/// The pending sleep of the gadget scope or of `session` that runs out
/// first, when that is at or before `target` on the test's clock.
fn earliest_sleep_due_by(target: u64, session: Option<u64>) -> Option<(u64, u64)> {
    let mut sleeps = pending_of(None);
    if session.is_some() {
        sleeps.extend(pending_of(session));
    }
    sleeps
        .into_iter()
        .filter(|request| request.kind == RequestKind::Sleep)
        .filter_map(|request| {
            state::with(|s| s.requests.due.get(&request.id).copied())
                .filter(|due| *due <= target)
                .map(|due| (due, request.id))
        })
        .min()
}

/// The subscriptions of the gadget now.
pub fn subscriptions<G: Gadget>(_gadget: &TestGadget<G>) -> Vec<Sub<G::Msg>> {
    runtime::subscriptions::<G>()
        .unwrap_or_else(|why| panic!("the subscriptions did not reach the gadget: {why}"))
}

/// The timer `key` fires: its message reaches `update`.
pub fn tick<G: Gadget>(_gadget: &mut TestGadget<G>, key: &str) -> Cmd<G::Msg> {
    let message = runtime::tick_message::<G>(key)
        .unwrap_or_else(|why| panic!("the tick did not reach the gadget: {why}"))
        .unwrap_or_else(|| {
            let keys: Vec<String> = runtime::subscriptions::<G>()
                .map(|sub| {
                    sub.into_iter()
                        .filter_map(|entry| match entry {
                            torchsnap_gadget_ui::Sub::Every(timer) => Some(timer.key().to_owned()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            panic!("no timer `{key}` is subscribed; the timers are: {keys:?}")
        });
    let done = runtime::dispatch::<G>(Entry::Tick, GadgetEvent::Msg(message))
        .unwrap_or_else(|why| panic!("the tick did not reach the gadget: {why}"));
    fail_on_drops(&done.dropped);
    checked(Cmd::batch([done.value, drive::<G>(Entry::Unstamped)]))
}

pub fn stats<G: Gadget>(_gadget: &TestGadget<G>, item: &str) -> Result<StatsReply, String> {
    runtime::stats::<G>(&crate::StatsRequest::new(item))
}

/// Look at, or change, the gadget's value. A changed catalog is published
/// at the end of the next driver call, as it would be after the next call
/// of the host.
pub fn with_gadget<G: Gadget, R>(_gadget: &mut TestGadget<G>, f: impl FnOnce(&mut G) -> R) -> R {
    runtime::with_gadget::<G, R>(f)
        .unwrap_or_else(|why| panic!("the gadget could not be reached: {why}"))
}

/// The gadget's catalog, as the host holds it.
///
/// A change made through [`with_gadget`] is published
/// first, as the next host call would. The test fails when the list the
/// gadget declares now is not the one its running instance published
/// last, nothing since a [`restart`] meaning an empty list (its catalog
/// reads state outside its value, which the host does not see change),
/// when the host would refuse the published tree, and when an
/// action's message does not survive its JSON.
pub fn catalog<G: Gadget>(_gadget: &TestGadget<G>) -> Vec<ui::Item<G::Msg>> {
    runtime::end_of_call::<G>();
    let entries = runtime::catalog::<G>()
        .unwrap_or_else(|why| panic!("the catalog call did not reach the gadget: {why}"));
    for entry in &entries {
        for (slot, action) in entry.actions().iter() {
            assert_survives(&action.command, || {
                format!("the {slot:?} action of the catalog entry `{}`", entry.key())
            });
        }
    }

    let declared = model::encode_catalog(&entries, data::encode);
    if let Some(dropped) = declared.dropped.first() {
        panic!(
            "the catalog entry `{}` does not reach the host: {}",
            dropped.key, dropped.error
        );
    }
    let held = state::with(|s| s.published[s.instance_publishes_from..].last().cloned());
    match &held {
        Some(tree) => assert!(
            *tree == declared.tree,
            "the catalog changed since it was last published: it reads state the host does not \
             see change; keep that state in the gadget's value and change it in `update`"
        ),
        None => assert!(
            entries.is_empty(),
            "the catalog was never published: it reads state the host does not see change"
        ),
    }

    if let Some(tree) = &held
        && let Err(refusal) = model::validate_catalog(tree, &Caps::CATALOG)
    {
        panic!(
            "the host refuses the catalog ({:?}), its previous entries stay: {refusal}",
            refusal.kind
        );
    }
    entries
}

/// How many times the gadget published its catalog on these fakes, the
/// publish of its start included.
pub fn published<G: Gadget>(_gadget: &TestGadget<G>) -> usize {
    state::with(|s| s.published.len())
}

// =========================================================
// What the host would object to
// =========================================================

/// The host opens only a view the gadget lists; an `open-view` that names
/// another one shows the user that the view is not available.
pub(super) fn fail_on_unknown_views(effects: &[Effect]) {
    let listed = state::with(|s| s.views.clone());
    for effect in effects {
        if let Effect::OpenView(request) = effect {
            assert!(
                listed.contains(&request.view),
                "the gadget asked to open the view `{}`, which the gadget does not define: list it \
                 in define_gadget!(.., views: [..])",
                request.view
            );
        }
    }
}

/// `cmd` without its extensions: the host knows none. Each one is a warn
/// record, like the host's.
fn without_unknown_extensions<M>(cmd: Cmd<M>) -> Cmd<M> {
    cmd.retain_effects(|effect| {
        let Effect::Extension { kind, .. } = effect else {
            return true;
        };
        crate::warn!(
            extension = kind.as_str();
            "The host drops the effect of the extension `{kind}`: this host does not know it"
        );
        false
    })
}

/// `cmd`, once the extensions the host drops are gone and its `open-view`
/// effects named views the gadget lists.
fn checked<M>(cmd: Cmd<M>) -> Cmd<M> {
    let cmd = without_unknown_extensions(cmd);
    fail_on_unknown_views(&cmd.effects());
    cmd
}

pub(super) fn fail_on_drops(dropped: &[Dropped]) {
    if let Some(Dropped { effect, entry }) = dropped.first() {
        panic!(
            "the gadget asked for the `{effect}` effect at the {} entry point, which has no \
             meaning there",
            entry.name()
        );
    }
}

/// The host shows the `show_message` of a result action, and the settings
/// page that of a settings action, as the action's failure, and a failed
/// action carries no other effect. A message next
/// to another effect loses that effect on the host, so the test fails
/// instead of passing on an effect the user never gets.
fn fail_on_a_message_beside_effects(effects: &[torchsnap_gadget_ui::Effect]) {
    use torchsnap_gadget_ui::Effect;
    let has_message = effects
        .iter()
        .any(|effect| matches!(effect, Effect::ShowMessage(_)));
    if !has_message {
        return;
    }
    let others: Vec<&str> = effects
        .iter()
        .filter(|effect| !matches!(effect, Effect::ShowMessage(_)))
        .map(Effect::name)
        .collect();
    assert!(
        others.is_empty(),
        "the action returned a show_message next to the {} effect: the host shows the message \
         as the action's failure and drops every other effect, so return the message alone",
        others.join(", ")
    );
}

/// The host carries a message as JSON from a row to the action that runs
/// it. One that does not encode, or does not decode again, fails there
/// and not in the test, so the driver checks it here.
fn assert_survives<M: Serialize + DeserializeOwned>(message: &M, what: impl FnOnce() -> String) {
    let survives = data::encode(message).and_then(|text| {
        let back: M = data::decode(&text)?;
        if data::encode(&back)? == text {
            Ok(())
        } else {
            Err("it decodes to another value".to_owned())
        }
    });
    if let Err(error) = survives {
        panic!("{} does not survive its JSON: {error}", what());
    }
}
