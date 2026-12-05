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
use torchsnap_core::gadget_host::LoadFailure;
use torchsnap_core::wasm::source::GadgetSourceKind;

use gpui::{App, AppContext as _, Entity};

use torchsnap_platform::Platform;

use crate::app_state::{AppState, Models};
use crate::bridge::call::BlockingPool;
use crate::models::gadgets::GadgetsModel;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::ports::gadgets::{GadgetDescription, GadgetIconRef, GadgetsChange, GadgetsPort};
use crate::test_support::gate::Gate;
use crate::test_support::settings::{FakeSettings, settings_model};

#[derive(Default)]
struct State {
    gadgets: Vec<GadgetDescription>,
    failures: BTreeMap<String, String>,
    crashes: BTreeMap<String, String>,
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
    /// Whether `icon_image` panics, as a decoder bug would.
    icon_reads_panic: bool,
    /// What `message` answers per `<id> <method>`, first scripted first.
    messages: BTreeMap<String, VecDeque<Reply>>,
    subscribers: Vec<mpsc::UnboundedSender<GadgetsChange>>,
}

/// What a scripted message answers: at once, or when the test sends it.
enum Reply {
    Ready(Result<String, PortError>),
    Held(oneshot::Receiver<Result<String, PortError>>),
}

#[derive(Default)]
pub struct FakeGadgets {
    state: Mutex<State>,
}

/// A native gadget's description as `FakeGadgets` lists it.
pub fn native(id: &str, name: &str) -> GadgetDescription {
    GadgetDescription {
        id: id.to_owned(),
        name: name.to_owned(),
        description: format!("{name} for tests"),
        icon: GadgetIconRef::Iconify("heroicons:cube"),
        version: None,
        source: GadgetSourceKind::Builtin,
        permissions: None,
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
    /// `GadgetEnableFailuresChanged` event does.
    pub fn set_failures(&self, failures: impl IntoIterator<Item = (&'static str, &'static str)>) {
        self.lock().failures = failures
            .into_iter()
            .map(|(id, reason)| (id.to_owned(), reason.to_owned()))
            .collect();
        self.announce(GadgetsChange::EnableFailuresChanged);
    }

    /// Sets the crash notes and announces the change, as the host's
    /// `GadgetEnableFailuresChanged` event does.
    pub fn set_crashes(&self, crashes: impl IntoIterator<Item = (&'static str, &'static str)>) {
        self.lock().crashes = crashes
            .into_iter()
            .map(|(id, cause)| (id.to_owned(), cause.to_owned()))
            .collect();
        self.announce(GadgetsChange::EnableFailuresChanged);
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

    /// What the next `message` of `method` to `id` answers; later ones
    /// answer `null`.
    pub fn script_message(&self, id: &str, method: &str, answer: Result<&str, PortError>) {
        let reply = Reply::Ready(answer.map(str::to_owned));
        self.lock()
            .messages
            .entry(format!("{id} {method}"))
            .or_default()
            .push_back(reply);
    }

    /// The next `message` of `method` to `id` waits for the returned
    /// sender.
    pub fn hold_message(
        &self,
        id: &str,
        method: &str,
    ) -> oneshot::Sender<Result<String, PortError>> {
        let (sender, receiver) = oneshot::channel();
        self.lock()
            .messages
            .entry(format!("{id} {method}"))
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
    cx.new(|cx| GadgetsModel::with_pool(port, settings, BlockingPool::TestExecutor, cx))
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

    fn enable_failures(&self) -> BTreeMap<String, String> {
        let mut state = self.lock();
        state.calls.push("enable_failures".to_owned());
        state.failures.clone()
    }

    fn crashes(&self) -> BTreeMap<String, String> {
        self.lock().crashes.clone()
    }

    fn load_failures(&self) -> Vec<LoadFailure> {
        let mut state = self.lock();
        state.calls.push("load_failures".to_owned());
        state.load_failures.clone()
    }

    fn retry_enable(&self, id: &str) -> Result<(), PortError> {
        let mut state = self.lock();
        state.calls.push(format!("retry_enable {id}"));
        if let Some(failure) = state.failures_after_retry.remove(id) {
            match failure {
                Some(reason) => state.failures.insert(id.to_owned(), reason),
                None => state.failures.remove(id),
            };
        }
        state.retry_results.remove(id).unwrap_or(Ok(()))
    }

    fn icon_image(&self, id: &str) -> Option<Vec<u8>> {
        let (icon, gate, panics) = {
            let mut state = self.lock();
            state.calls.push(format!("icon_image {id}"));
            state
                .icon_read_threads
                .push(std::thread::current().name().map(str::to_owned));
            (
                state.icons.get(id).cloned(),
                state.icon_gate.clone(),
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

    fn message(
        &self,
        id: &str,
        method: &str,
        payload: String,
    ) -> BoxFuture<'static, Result<String, PortError>> {
        let mut state = self.lock();
        state.calls.push(format!("message {id} {method} {payload}"));
        let reply = state
            .messages
            .get_mut(&format!("{id} {method}"))
            .and_then(VecDeque::pop_front);
        async move {
            match reply {
                None => Ok("null".to_owned()),
                Some(Reply::Ready(answer)) => answer,
                Some(Reply::Held(receiver)) => receiver
                    .await
                    .unwrap_or_else(|_| Err(PortError::new("the sender went away"))),
            }
        }
        .boxed()
    }
}
