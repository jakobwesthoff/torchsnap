// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeGadgets`: a scripted `GadgetsPort` that records its calls.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt as _, StreamExt as _};
use torchsnap_gadget_host::LoadFailure;
use torchsnap_gadget_manifest::{GadgetIcon, GadgetId};
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;

use gpui::{App, AppContext as _, Entity};

use torchsnap_platform::Platform;

use crate::app::app_state::{AppState, Models};
use crate::bridge::call::BlockingPool;
use crate::models::gadgets::GadgetsModel;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::ports::activation::UserActivation;
use crate::ports::launcher::{OpenRefused, OpenView, ViewHandle, ViewMessage, ViewSink};
use crate::test_support::views::{ViewRecorder, ViewSession};
use torchsnap_gadget_services::host_api::gadget_contract::{PrefixClaim, SettingsActionReply};
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatus, HostNoteKind, NotRunning};
use torchsnap_gadget_ui::Surface;

use crate::ports::gadgets::{GadgetDescription, GadgetsPort, StatsTree};
use crate::test_support::gate::Gate;
use crate::test_support::ids::gid;
use crate::test_support::settings::{FakeSettings, settings_model};

#[derive(Default)]
struct State {
    gadgets: Vec<GadgetDescription>,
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
    /// The number of the user's interaction each `settings_action` came with.
    action_stamps: Vec<u64>,
    status: BTreeMap<GadgetId, GadgetStatus>,
    subscribers: Vec<mpsc::UnboundedSender<BTreeMap<GadgetId, GadgetStatus>>>,
    /// Why the next `open_settings_view` is refused, when a test scripts it.
    settings_view_refusal: Option<OpenRefused>,
    /// Whether no gadget runs, as while one starts.
    not_running: bool,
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
    /// The sessions of the views the settings page opened, and their calls.
    views: ViewRecorder,
    state: Mutex<State>,
}

/// Makes the app's gadgets model read the list and the skipped gadgets
/// again, after a test changed what the fake lists.
pub fn reread_list(cx: &mut gpui::App) {
    let gadgets = crate::app::app_state::models(cx).gadgets;
    gadgets.update(cx, |model, cx| model.reread_list(cx));
}

/// A bundled gadget's description as `FakeGadgets` lists it.
pub fn bundled(id: &str, name: &str) -> GadgetDescription {
    GadgetDescription {
        id: gid(id),
        name: name.to_owned(),
        description: format!("{name} for tests"),
        icon: GadgetIcon::Hero("cube".to_owned()),
        version: "1.0.0".to_owned(),
        source: GadgetSourceKind::System,
        always_on: false,
        permissions: None,
        database_bytes: None,
        settings_page: None,
    }
}

/// A skipped gadget as `FakeGadgets::set_load_failures` takes it.
pub fn load_failure(name: &str, reason: &str) -> LoadFailure {
    LoadFailure::new(
        name.to_owned(),
        std::path::PathBuf::from(format!("/gadgets/{name}")),
        anyhow::anyhow!(reason.to_owned()),
    )
}

/// A skipped gadget that came from `path`.
pub fn load_failure_at(name: &str, path: &std::path::Path, reason: &str) -> LoadFailure {
    LoadFailure::new(
        name.to_owned(),
        path.to_owned(),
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

    /// Replaces the gadgets `list` returns. A model that is already
    /// running reads them with `reread_list`.
    pub fn set_gadgets(&self, gadgets: Vec<GadgetDescription>) {
        self.lock().gadgets = gadgets;
    }

    /// Sets the failures and announces the change, as the host does.
    pub fn set_failures(&self, failures: impl IntoIterator<Item = (&'static str, &'static str)>) {
        self.set_status(|status| {
            if status.start_failure().is_some() {
                status.not_running = None;
            }
        });
        for (id, reason) in failures {
            self.lock().status.entry(gid(id)).or_default().not_running =
                Some(NotRunning::FailedToStart(reason.to_owned()));
        }
        self.announce();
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
        self.announce();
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
        self.announce();
    }

    /// Sets the problem notes and announces the change, as the host does.
    pub fn set_problems(&self, problems: impl IntoIterator<Item = (&'static str, &'static str)>) {
        self.set_status(|status| status.problem = None);
        for (id, text) in problems {
            self.lock().status.entry(gid(id)).or_default().problem = Some(text.to_owned());
        }
        self.announce();
    }

    /// Sets the host's notes per gadget, texts in kind order, and
    /// announces the change.
    pub fn set_host_notes(
        &self,
        notes: impl IntoIterator<Item = (&'static str, Vec<&'static str>)>,
    ) {
        self.set_status(|status| status.host_notes.clear());
        for (id, texts) in notes {
            let kinds = [
                HostNoteKind::Pictures,
                HostNoteKind::SqlWorker,
                HostNoteKind::SlowCall,
                HostNoteKind::ClipboardWatch,
            ];
            assert!(texts.len() <= kinds.len(), "a gadget has one note a kind");
            self.lock().status.entry(gid(id)).or_default().host_notes = kinds
                .into_iter()
                .zip(texts.into_iter().map(str::to_owned))
                .collect();
        }
        self.announce();
    }

    /// Puts the note that the host cannot watch the clipboard on each of
    /// `ids` and on no other gadget, and announces the change.
    pub fn set_unwatched(&self, ids: impl IntoIterator<Item = &'static str>) {
        self.set_status(|status| {
            status.host_notes.remove(&HostNoteKind::ClipboardWatch);
        });
        for id in ids {
            self.lock()
                .status
                .entry(gid(id))
                .or_default()
                .host_notes
                .insert(
                    HostNoteKind::ClipboardWatch,
                    "Torchsnap cannot watch the clipboard: no clipboard service".to_owned(),
                );
        }
        self.announce();
    }

    /// Sets the crash notes and announces the change, as the host does.
    pub fn set_crashes(&self, crashes: impl IntoIterator<Item = (&'static str, &'static str)>) {
        self.set_status(|status| {
            if status.crash().is_some() {
                status.not_running = None;
            }
        });
        for (id, cause) in crashes {
            self.lock().status.entry(gid(id)).or_default().not_running =
                Some(NotRunning::Crashed(cause.to_owned()));
        }
        self.announce();
    }

    /// Sets the gadgets whose start is under way and announces the change,
    /// as the host does.
    pub fn set_starting(&self, ids: impl IntoIterator<Item = &'static str>) {
        self.set_status(|status| {
            if status.not_running == Some(NotRunning::Starting) {
                status.not_running = None;
            }
        });
        for id in ids {
            self.lock().status.entry(gid(id)).or_default().not_running = Some(NotRunning::Starting);
        }
        self.announce();
    }

    /// The gadgets `load_failures` reports. A model that is already
    /// running reads them with `reread_list`.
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

    /// The number of the user's interaction each `settings_action` came
    /// with, in the order of the calls.
    pub fn action_stamps(&self) -> Vec<u64> {
        self.lock().action_stamps.clone()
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

    pub fn announce(&self) {
        let (subscribers, status) = {
            let state = self.lock();
            (state.subscribers.clone(), state.status.clone())
        };
        for subscriber in subscribers {
            torchsnap_base::best_effort::discard(
                subscriber.unbounded_send(status.clone()),
                "the receiver may be gone",
            );
        }
    }

    /// Applies `change` to every record.
    fn set_status(&self, change: impl Fn(&mut GadgetStatus)) {
        let mut state = self.lock();
        state.status.values_mut().for_each(change);
        state
            .status
            .retain(|_, status| *status != GadgetStatus::default());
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
    let fake = FakeGadgets::new(ids.iter().map(|id| bundled(id, id)).collect());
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
    /// The record of the settings view sessions.
    pub fn views(&self) -> &ViewRecorder {
        &self.views
    }

    /// What the page of an open settings view would be sent: `message` to
    /// the session of `view`. Panics when none is open.
    pub fn send_to_settings_view(&self, view: &str, message: ViewMessage) {
        let session = self
            .settings_view_session(view)
            .unwrap_or_else(|| panic!("no open settings view {view}"));
        self.views.deliver(session.id, message);
    }

    /// The session of the open settings view `view`.
    pub fn settings_view_session(&self, view: &str) -> Option<ViewSession> {
        self.views
            .open_sessions()
            .into_iter()
            .find(|(_, name)| name == view)
            .map(|(session, _)| session)
    }

    /// How many settings views are open.
    pub fn open_settings_views(&self) -> usize {
        self.views.open_sessions().len()
    }

    /// Refuses the next `open_settings_view`.
    pub fn refuse_settings_view(&self, refusal: OpenRefused) {
        self.lock().settings_view_refusal = Some(refusal);
    }

    /// Refuses every `open_settings_view` as `Closed` and fails every
    /// `stats`, as the host does for a gadget that does not run.
    pub fn stop_gadgets(&self) {
        self.lock().not_running = true;
    }

    /// The gadgets run again, announced as the host does after a start.
    pub fn run_gadgets(&self) {
        self.lock().not_running = false;
        self.announce();
    }

    /// Makes every `activate` of a settings view answer `false`.
    pub fn drop_settings_activations(&self) {
        self.views.drop_activations();
    }
}

impl GadgetsPort for FakeGadgets {
    fn list(&self) -> Vec<GadgetDescription> {
        let mut state = self.lock();
        state.calls.push("list".to_owned());
        state.gadgets.clone()
    }

    fn status(&self) -> BTreeMap<GadgetId, GadgetStatus> {
        let mut state = self.lock();
        state.calls.push("status".to_owned());
        state.status.clone()
    }

    fn status_changes(&self) -> BoxStream<'static, BTreeMap<GadgetId, GadgetStatus>> {
        let (sender, receiver) = mpsc::unbounded();
        self.lock().subscribers.push(sender);
        receiver.boxed()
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
                Some(reason) => {
                    state.status.entry(id.clone()).or_default().not_running =
                        Some(NotRunning::FailedToStart(reason));
                }
                None => {
                    if let Some(status) = state.status.get_mut(id) {
                        status.not_running = None;
                    }
                }
            };
        }
        let result = state.retry_results.remove(id.as_str()).unwrap_or(Ok(()));
        drop(state);
        // The host announces what a start changes, the cleared failure of
        // its beginning included.
        self.announce();
        result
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
        let reply = if state.not_running {
            Some(Reply::Ready(Err(PortError::new(
                "The gadget did not answer",
            ))))
        } else {
            state
                .stats
                .get_mut(&format!("{id} {item}"))
                .and_then(VecDeque::pop_front)
        };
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
        activation: UserActivation,
    ) -> BoxFuture<'static, Result<SettingsActionReply, PortError>> {
        let mut state = self.lock();
        state.calls.push(format!("settings_action {id} {item}"));
        state.action_stamps.push(activation.stamp().value);
        let reply = state
            .actions
            .get_mut(&format!("{id} {item}"))
            .and_then(VecDeque::pop_front);
        answered(reply, SettingsActionReply::default()).boxed()
    }

    fn open_settings_view(
        &self,
        id: &GadgetId,
        view: &str,
        sink: ViewSink,
    ) -> Result<Box<dyn ViewHandle>, OpenRefused> {
        let mut state = self.lock();
        state.calls.push(format!("open_settings_view {id} {view}"));
        if let Some(refusal) = state.settings_view_refusal.take() {
            return Err(refusal);
        }
        if state.not_running {
            return Err(OpenRefused::Closed);
        }
        drop(state);
        let request = OpenView {
            view: view.to_owned(),
            surface: Surface::Settings,
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        };
        Ok(self.views.open(id, request, sink))
    }
}
