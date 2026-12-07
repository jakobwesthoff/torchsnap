// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeGadgets`: a scripted `GadgetsPort` that records its calls.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use torchsnap_ui_kit::Slot;

use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt as _, StreamExt as _};
use torchsnap_core::gadget_host::LoadFailure;
use torchsnap_core::gadget_source::source::GadgetSourceKind;
use torchsnap_core::wasm::manifest::GadgetId;

use gpui::{App, AppContext as _, Entity};

use torchsnap_platform::Platform;

use crate::app_state::{AppState, Models};
use crate::bridge::call::BlockingPool;
use crate::models::gadgets::GadgetsModel;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::ports::launcher::{OpenRefused, ViewMessage, ViewSession, ViewSink};
use crate::views::activation::UserActivation;
use torchsnap_core::gadgets::{PrefixClaim, SettingsActionReply};

use crate::ports::gadgets::{
    GadgetDescription, GadgetIconRef, GadgetsChange, GadgetsPort, PickedFile, StatsTree,
};
use crate::test_support::gate::Gate;
use crate::test_support::ids::gid;
use crate::test_support::settings::{FakeSettings, settings_model};

#[derive(Default)]
struct State {
    gadgets: Vec<GadgetDescription>,
    failures: BTreeMap<GadgetId, String>,
    crashes: BTreeMap<GadgetId, String>,
    problems: BTreeMap<GadgetId, String>,
    host_notes: BTreeMap<GadgetId, Vec<String>>,
    prefixes: BTreeMap<GadgetId, Vec<PrefixClaim>>,
    load_failures: Vec<LoadFailure>,
    /// What `retry_enable` answers per gadget; `Ok` when not scripted.
    retry_results: BTreeMap<String, Result<(), PortError>>,
    /// Failures that `retry_enable` of a gadget clears or sets.
    failures_after_retry: BTreeMap<String, Option<String>>,
    /// The icon files `icon_image` reads, by gadget id.
    icons: BTreeMap<String, Vec<u8>>,
    calls: Vec<String>,
    /// The names of the threads that ran `icon_image`, in call order.
    icon_read_threads: Vec<Option<String>>,
    /// Where `icon_image` waits before it answers, when a test holds the
    /// reads.
    icon_gate: Option<Arc<Gate>>,
    /// Where `icon_image` of one gadget waits, by gadget id, in place of
    /// `icon_gate`.
    icon_gates: BTreeMap<String, Arc<Gate>>,
    /// Whether `icon_image` panics, as a decoder bug would.
    icon_reads_panic: bool,
    /// What `stats` answers per `<id> <item>`, first scripted first.
    stats: BTreeMap<String, VecDeque<Reply<StatsTree>>>,
    /// What `settings_action` answers per `<id> <item>`, first scripted first.
    actions: BTreeMap<String, VecDeque<Reply<SettingsActionReply>>>,
    /// What `store_picked_file` answers per `<id> <key>`, first scripted
    /// first. Without one it answers a file named after the pick.
    picked_files: BTreeMap<String, VecDeque<Reply<PickedFile>>>,
    subscribers: Vec<mpsc::UnboundedSender<GadgetsChange>>,
    /// The settings view sessions that are open, with the sink each sends
    /// its messages to.
    settings_views: Vec<(ViewSession, String, ViewSink)>,
    /// Why the next `open_settings_view` is refused, when a test scripts it.
    settings_view_refusal: Option<OpenRefused>,
    next_session: u64,
    /// Whether `activate_settings_view` runs what it is asked: false drops
    /// it, as the host does for a version it no longer holds.
    drop_activations: bool,
}

/// What a scripted call answers: at once, or when the test sends it.
enum Reply<T> {
    Ready(Result<T, PortError>),
    Held(oneshot::Receiver<Result<T, PortError>>),
}

/// The answer of a scripted call, or `fallback` when none is left.
async fn answered<T>(reply: Option<Reply<T>>, fallback: T) -> Result<T, PortError> {
    match reply {
        None => Ok(fallback),
        Some(Reply::Ready(answer)) => answer,
        Some(Reply::Held(receiver)) => receiver
            .await
            .unwrap_or_else(|_| Err(PortError::new("the sender went away"))),
    }
}

#[derive(Default)]
pub struct FakeGadgets {
    state: Mutex<State>,
}

/// A native gadget's description as `FakeGadgets` lists it.
pub fn native(id: &str, name: &str) -> GadgetDescription {
    GadgetDescription {
        id: gid(id),
        name: name.to_owned(),
        description: format!("{name} for tests"),
        icon: GadgetIconRef::Iconify("heroicons:cube"),
        version: None,
        source: GadgetSourceKind::Builtin,
        permissions: None,
        database_bytes: None,
        settings_page: None,
    }
}

/// A skipped gadget as `FakeGadgets::set_load_failures` takes it.
pub fn load_failure(name: &str, reason: &str) -> LoadFailure {
    LoadFailure::new(
        name.to_owned(),
        Some(std::path::PathBuf::from(format!("/gadgets/{name}"))),
        anyhow::anyhow!(reason.to_owned()),
    )
}

/// A skipped gadget that came from `path`.
pub fn load_failure_at(name: &str, path: Option<&std::path::Path>, reason: &str) -> LoadFailure {
    LoadFailure::new(
        name.to_owned(),
        path.map(std::path::Path::to_owned),
        anyhow::anyhow!(reason.to_owned()),
    )
}

impl FakeGadgets {
    pub fn new(gadgets: Vec<GadgetDescription>) -> Arc<Self> {
        let fake = Self::default();
        fake.lock().gadgets = gadgets;
        Arc::new(fake)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A test that panicked while holding the lock has failed already.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }

    /// Replaces the gadgets `list` returns. Announce a `Resync` for the
    /// model to read them.
    pub fn set_gadgets(&self, gadgets: Vec<GadgetDescription>) {
        self.lock().gadgets = gadgets;
    }

    /// Sets the failures and announces the change, as the host's
    /// `GadgetStatusChanged` event does.
    pub fn set_failures(&self, failures: impl IntoIterator<Item = (&'static str, &'static str)>) {
        self.lock().failures = failures
            .into_iter()
            .map(|(id, reason)| (gid(id), reason.to_owned()))
            .collect();
        self.announce(GadgetsChange::StatusChanged);
    }

    /// Sets the search prefixes the gadget `id` claims, each with the
    /// gadget that owns it instead when it lost it, and announces the
    /// change.
    pub fn set_prefixes(&self, id: &str, claims: &[(&str, Option<&str>)]) {
        self.lock().prefixes.insert(
            gid(id),
            claims
                .iter()
                .map(|(prefix, lost_to)| PrefixClaim {
                    prefix: (*prefix).to_owned(),
                    lost_to: lost_to.map(gid),
                    view: None,
                    view_title: None,
                })
                .collect(),
        );
        self.announce(GadgetsChange::StatusChanged);
    }

    /// Adds the view prefixes the gadget `id` claims to its search
    /// prefixes: each with the view it opens and the gadget that owns it
    /// instead when it lost it. Announces the change.
    pub fn set_view_prefixes(&self, id: &str, claims: &[(&str, &str, Option<&str>)]) {
        let mut state = self.lock();
        let listed = state.prefixes.entry(gid(id)).or_default();
        listed.retain(|claim| claim.view.is_none());
        listed.extend(claims.iter().map(|(prefix, view, lost_to)| PrefixClaim {
            prefix: (*prefix).to_owned(),
            lost_to: lost_to.map(gid),
            view: Some((*view).to_owned()),
            view_title: None,
        }));
        drop(state);
        self.announce(GadgetsChange::StatusChanged);
    }

    /// Sets the problem notes and announces the change, as the host's
    /// `GadgetStatusChanged` event does.
    pub fn set_problems(&self, problems: impl IntoIterator<Item = (&'static str, &'static str)>) {
        self.lock().problems = problems
            .into_iter()
            .map(|(id, text)| (gid(id), text.to_owned()))
            .collect();
        self.announce(GadgetsChange::StatusChanged);
    }

    /// Sets the host's notes per gadget, texts in kind order, and
    /// announces the change.
    pub fn set_host_notes(
        &self,
        notes: impl IntoIterator<Item = (&'static str, Vec<&'static str>)>,
    ) {
        self.lock().host_notes = notes
            .into_iter()
            .map(|(id, texts)| (gid(id), texts.into_iter().map(str::to_owned).collect()))
            .collect();
        self.announce(GadgetsChange::StatusChanged);
    }

    /// Sets the crash notes and announces the change, as the host's
    /// `GadgetStatusChanged` event does.
    pub fn set_crashes(&self, crashes: impl IntoIterator<Item = (&'static str, &'static str)>) {
        self.lock().crashes = crashes
            .into_iter()
            .map(|(id, cause)| (gid(id), cause.to_owned()))
            .collect();
        self.announce(GadgetsChange::StatusChanged);
    }

    /// The gadgets `load_failures` reports. Announce a `Resync` for a
    /// model that is already running to read them.
    pub fn set_load_failures(&self, failures: Vec<LoadFailure>) {
        self.lock().load_failures = failures;
    }

    /// Makes every `icon_image` wait at `gate` before it answers.
    pub fn hold_icon_reads(&self, gate: Arc<Gate>) {
        self.lock().icon_gate = Some(gate);
    }

    /// Makes every `icon_image` of `id` wait at `gate` before it answers.
    pub fn hold_icon_reads_of(&self, id: &str, gate: Arc<Gate>) {
        self.lock().icon_gates.insert(id.to_owned(), gate);
    }

    /// Makes every `icon_image` panic after it recorded the call.
    pub fn panic_on_icon_reads(&self) {
        self.lock().icon_reads_panic = true;
    }

    /// The names of the threads that ran `icon_image`, in call order.
    pub fn icon_read_threads(&self) -> Vec<Option<String>> {
        self.lock().icon_read_threads.clone()
    }

    /// The icon file `icon_image` answers for `id`.
    pub fn script_icon(&self, id: &str, bytes: Vec<u8>) {
        self.lock().icons.insert(id.to_owned(), bytes);
    }

    /// What the next `retry_enable` of `id` answers, and the failure it
    /// leaves (`None` clears it).
    pub fn script_retry(&self, id: &str, result: Result<(), PortError>, failure: Option<&str>) {
        let mut state = self.lock();
        state.retry_results.insert(id.to_owned(), result);
        state
            .failures_after_retry
            .insert(id.to_owned(), failure.map(str::to_owned));
    }

    /// What the next `stats` of `item` of `id` answers; later ones answer
    /// no rows.
    pub fn script_stats(&self, id: &str, item: &str, answer: Result<StatsTree, PortError>) {
        self.lock()
            .stats
            .entry(format!("{id} {item}"))
            .or_default()
            .push_back(Reply::Ready(answer));
    }

    /// The next `stats` of `item` of `id` waits for the returned sender.
    pub fn hold_stats(
        &self,
        id: &str,
        item: &str,
    ) -> oneshot::Sender<Result<StatsTree, PortError>> {
        let (sender, receiver) = oneshot::channel();
        self.lock()
            .stats
            .entry(format!("{id} {item}"))
            .or_default()
            .push_back(Reply::Held(receiver));
        sender
    }

    /// What the next `store_picked_file` of `key` of `id` answers.
    pub fn script_picked_file(&self, id: &str, key: &str, answer: Result<PickedFile, PortError>) {
        self.lock()
            .picked_files
            .entry(format!("{id} {key}"))
            .or_default()
            .push_back(Reply::Ready(answer));
    }

    /// What the next `settings_action` of `item` of `id` answers; later
    /// ones answer no message.
    pub fn script_action(
        &self,
        id: &str,
        item: &str,
        answer: Result<SettingsActionReply, PortError>,
    ) {
        self.lock()
            .actions
            .entry(format!("{id} {item}"))
            .or_default()
            .push_back(Reply::Ready(answer));
    }

    /// The next `settings_action` of `item` of `id` waits for the returned
    /// sender.
    pub fn hold_action(
        &self,
        id: &str,
        item: &str,
    ) -> oneshot::Sender<Result<SettingsActionReply, PortError>> {
        let (sender, receiver) = oneshot::channel();
        self.lock()
            .actions
            .entry(format!("{id} {item}"))
            .or_default()
            .push_back(Reply::Held(receiver));
        sender
    }

    pub fn announce(&self, change: GadgetsChange) {
        let subscribers = self.lock().subscribers.clone();
        for subscriber in subscribers {
            torchsnap_core::best_effort::discard(
                subscriber.unbounded_send(change),
                "the receiver may be gone",
            );
        }
    }

    /// How many subscribers still listen.
    pub fn listening(&self) -> usize {
        self.lock()
            .subscribers
            .iter()
            .filter(|subscriber| !subscriber.is_closed())
            .count()
    }
}

/// A gadgets model over `fake`, its retries on GPUI's test executor, for
/// tests of views that read gadgets.
pub fn gadgets_model(
    fake: Arc<FakeGadgets>,
    settings: Entity<SettingsModel>,
    cx: &mut App,
) -> Entity<GadgetsModel> {
    let port: Arc<dyn GadgetsPort> = fake;
    cx.new(|cx| GadgetsModel::with_pool(port, settings, BlockingPool::TEST_EXECUTOR, cx))
}

/// Installs the app state with models over fakes whose gadget list is
/// `ids`, for windows that read the process-wide models. Returns the fake
/// to script further changes.
pub fn install_models(ids: &[&str], cx: &mut App) -> Arc<FakeGadgets> {
    let fake = FakeGadgets::new(ids.iter().map(|id| native(id, id)).collect());
    let settings = settings_model(FakeSettings::new([]), cx);
    let gadgets = gadgets_model(fake.clone(), settings.clone(), cx);
    let launcher_session = cx.new(|_| LauncherSession::default());
    let mut state = AppState::new(Platform::unsupported());
    state.models = Some(Models {
        settings,
        gadgets,
        launcher_session,
    });
    cx.set_global(state);
    fake
}

impl FakeGadgets {
    /// What the page of an open settings view would be sent: `message` to
    /// the session of `view`. Panics when none is open.
    pub fn send_to_settings_view(&self, view: &str, message: ViewMessage) {
        let state = self.lock();
        let (_, _, sink) = state
            .settings_views
            .iter()
            .find(|(_, name, _)| name == view)
            .unwrap_or_else(|| panic!("no open settings view {view}"));
        sink(message);
    }

    /// The session of the open settings view `view`.
    pub fn settings_view_session(&self, view: &str) -> Option<ViewSession> {
        self.lock()
            .settings_views
            .iter()
            .find(|(_, name, _)| name == view)
            .map(|(session, _, _)| session.clone())
    }

    /// How many settings views are open.
    pub fn open_settings_views(&self) -> usize {
        self.lock().settings_views.len()
    }

    /// Refuses the next `open_settings_view`.
    pub fn refuse_settings_view(&self, refusal: OpenRefused) {
        self.lock().settings_view_refusal = Some(refusal);
    }

    /// Makes `activate_settings_view` answer `false`.
    pub fn drop_settings_activations(&self) {
        self.lock().drop_activations = true;
    }
}

impl GadgetsPort for FakeGadgets {
    fn list(&self) -> Vec<GadgetDescription> {
        let mut state = self.lock();
        state.calls.push("list".to_owned());
        state.gadgets.clone()
    }

    fn changes(&self) -> BoxStream<'static, GadgetsChange> {
        let (sender, receiver) = mpsc::unbounded();
        self.lock().subscribers.push(sender);
        receiver.boxed()
    }

    fn enable_failures(&self) -> BTreeMap<GadgetId, String> {
        let mut state = self.lock();
        state.calls.push("enable_failures".to_owned());
        state.failures.clone()
    }

    fn crashes(&self) -> BTreeMap<GadgetId, String> {
        self.lock().crashes.clone()
    }

    fn problems(&self) -> BTreeMap<GadgetId, String> {
        self.lock().problems.clone()
    }

    fn host_notes(&self) -> BTreeMap<GadgetId, Vec<String>> {
        self.lock().host_notes.clone()
    }

    fn prefixes(&self, id: &GadgetId) -> Vec<PrefixClaim> {
        self.lock().prefixes.get(id).cloned().unwrap_or_default()
    }

    fn load_failures(&self) -> Vec<LoadFailure> {
        let mut state = self.lock();
        state.calls.push("load_failures".to_owned());
        state.load_failures.clone()
    }

    fn retry_enable(&self, id: &GadgetId) -> Result<(), PortError> {
        let mut state = self.lock();
        state.calls.push(format!("retry_enable {id}"));
        if let Some(failure) = state.failures_after_retry.remove(id.as_str()) {
            match failure {
                Some(reason) => state.failures.insert(id.clone(), reason),
                None => state.failures.remove(id),
            };
        }
        state.retry_results.remove(id.as_str()).unwrap_or(Ok(()))
    }

    fn icon_image(&self, id: &GadgetId) -> Option<Vec<u8>> {
        let (icon, gate, panics) = {
            let mut state = self.lock();
            state.calls.push(format!("icon_image {id}"));
            state
                .icon_read_threads
                .push(std::thread::current().name().map(str::to_owned));
            (
                state.icons.get(id.as_str()).cloned(),
                state
                    .icon_gates
                    .get(id.as_str())
                    .or(state.icon_gate.as_ref())
                    .cloned(),
                state.icon_reads_panic,
            )
        };
        if panics {
            panic!("the icon read fails");
        }
        // Waits outside the lock, so the test can still use the fake.
        if let Some(gate) = gate {
            gate.pass();
        }
        icon
    }

    fn stats(&self, id: &GadgetId, item: &str) -> BoxFuture<'static, Result<StatsTree, PortError>> {
        let mut state = self.lock();
        state.calls.push(format!("stats {id} {item}"));
        let reply = state
            .stats
            .get_mut(&format!("{id} {item}"))
            .and_then(VecDeque::pop_front);
        answered(
            reply,
            StatsTree::from(torchsnap_ui_kit::primitives::DivProps::default()),
        )
        .boxed()
    }

    fn settings_action(
        &self,
        id: &GadgetId,
        item: &str,
    ) -> BoxFuture<'static, Result<SettingsActionReply, PortError>> {
        let mut state = self.lock();
        state.calls.push(format!("settings_action {id} {item}"));
        let reply = state
            .actions
            .get_mut(&format!("{id} {item}"))
            .and_then(VecDeque::pop_front);
        answered(reply, SettingsActionReply::default()).boxed()
    }

    fn store_picked_file(
        &self,
        id: &GadgetId,
        key: &str,
        from: std::path::PathBuf,
    ) -> BoxFuture<'static, Result<PickedFile, PortError>> {
        let mut state = self.lock();
        state
            .calls
            .push(format!("store_picked_file {id} {key} {}", from.display()));
        let reply = state
            .picked_files
            .get_mut(&format!("{id} {key}"))
            .and_then(VecDeque::pop_front);
        let named = PickedFile {
            name: from
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: 0,
            picked_at: 1,
        };
        answered(reply, named).boxed()
    }

    fn remove_picked_file(
        &self,
        id: &GadgetId,
        key: &str,
    ) -> BoxFuture<'static, Result<(), PortError>> {
        self.lock()
            .calls
            .push(format!("remove_picked_file {id} {key}"));
        async { Ok(()) }.boxed()
    }

    fn open_settings_view(
        &self,
        id: &GadgetId,
        view: &str,
        sink: ViewSink,
    ) -> Result<ViewSession, OpenRefused> {
        let mut state = self.lock();
        state.calls.push(format!("open_settings_view {id} {view}"));
        if let Some(refusal) = state.settings_view_refusal.take() {
            return Err(refusal);
        }
        state.next_session += 1;
        let session = ViewSession {
            gadget: id.clone(),
            id: state.next_session,
        };
        state
            .settings_views
            .push((session.clone(), view.to_owned(), sink));
        Ok(session)
    }

    fn activate_settings_view(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: Slot,
        _activation: UserActivation,
    ) -> bool {
        let mut state = self.lock();
        state.calls.push(format!(
            "activate_settings_view {} {version} {path} {slot:?}",
            session.id
        ));
        !state.drop_activations
    }

    fn report_settings_view_painted(&self, session: &ViewSession, version: u64) {
        self.lock()
            .calls
            .push(format!("settings_view_painted {} {version}", session.id));
    }

    fn open_settings_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        index: usize,
        _activation: UserActivation,
    ) -> bool {
        self.lock().calls.push(format!(
            "open_settings_view_link {} {version} {path} {index}",
            session.id
        ));
        true
    }

    fn close_settings_view(&self, session: &ViewSession) {
        let mut state = self.lock();
        state
            .calls
            .push(format!("close_settings_view {}", session.id));
        state
            .settings_views
            .retain(|(open, _, _)| open.id != session.id);
    }
}
