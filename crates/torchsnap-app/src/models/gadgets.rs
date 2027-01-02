// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetsModel`: the gadget list over `GadgetsPort`, with each gadget's
//! enabled flag, why it does not run, how long its start has taken, and a
//! running retry.
//!
//! The enabled flag is `enabled.<id>` in `SettingsModel`, unset meaning
//! on, as the host reads it. The switch writes that key through
//! `SettingsModel::set_raw`; this model only re-renders its observers when
//! such a key changes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures::future;
use gpui::{App, AppContext as _, Context, Entity, RenderImage, Subscription, Task};
use torchsnap_base::settings::{GadgetKey, enabled_key, parse_gadget_key};
use torchsnap_gadget_host::LoadFailure;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::gadget_contract::PrefixClaim;
use torchsnap_gadget_services::images::image_pool::DecodeSource;

use crate::bridge::call::BlockingPool;
use crate::bridge::pump;
use crate::models::settings::{SettingChanged, SettingsModel};
use crate::ports::PortError;
use crate::ports::activation::UserActivation;
use crate::ports::gadgets::{GadgetDescription, GadgetsPort, NO_ANSWER, StatsTree};
use crate::services::decode_job::{DECODE_RETRY_DELAY, DECODE_TIMEOUT, Decoded, within};
use crate::services::gadget_icon;
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatus, HostNoteKind, NotRunning};

/// How long "Retrying..." shows at least, so a retry that returns at once
/// still reads as one instead of a flicker.
pub const MIN_RETRY_DISPLAY_DURATION: Duration = Duration::from_millis(600);

/// How long a start takes before Settings say that the gadget starts and
/// draw its switch as disabled.
pub const SLOW_START: Duration = Duration::from_secs(1);

/// How long a settings page message may take. The slowest known one is
/// a list download in the bangs gadget.
pub const MESSAGE_TIMEOUT: Duration = Duration::from_secs(10);

/// Where one icon file stands.
enum IconState {
    Loading,
    Ready(Arc<RenderImage>),
    /// Unreadable, refused, undecodable or hanging the decoder; not read
    /// again, unless the image pool had no room or kept the job waiting
    /// until the deadline, when it is asked for again after a while.
    Failed,
}

/// A start under way.
struct Start {
    /// Whether it has taken [`SLOW_START`].
    slow: bool,
    /// Sets `slow`. It goes with the start, so it cannot fire into the next
    /// one of the gadget.
    _timer: Task<()>,
}

pub struct GadgetsModel {
    port: Arc<dyn GadgetsPort>,
    settings: Entity<SettingsModel>,
    gadgets: Vec<GadgetDescription>,
    /// What is wrong with each gadget, as the host last said it, with the
    /// error of a retry that failed before the host had anything to say.
    status: BTreeMap<GadgetId, GadgetStatus>,
    load_failures: Vec<LoadFailure>,
    /// The gadgets whose status says that they start.
    starts: HashMap<GadgetId, Start>,
    retrying: HashMap<GadgetId, Task<()>>,
    pool: BlockingPool,
    decode_pool: BlockingPool,
    icon_deadline: Duration,
    icon_retry_after: Duration,
    /// The gadgets whose icon file is being decoded, at one size. The file
    /// is the same at every size, so the others wait until it ends: bytes
    /// that hang the decoder then take one image pool thread and not one
    /// per size.
    icons_loading: HashSet<GadgetId>,
    /// The gadgets whose icon file hung the decoder: not decoded again, at
    /// any size.
    icons_hung: HashSet<GadgetId>,
    /// Decoded icon files by gadget and pixel size. A gadget list is
    /// short and fixed, so nothing is evicted.
    icons: HashMap<(GadgetId, u32), IconState>,
    _pump: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl GadgetsModel {
    pub fn new(
        port: Arc<dyn GadgetsPort>,
        settings: Entity<SettingsModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_pools(
            port,
            settings,
            BlockingPool::Core,
            BlockingPool::ImageDecode,
            cx,
        )
    }

    /// A model whose gadget calls and icon reads run on `pool`; tests pass
    /// the test executor.
    pub fn with_pool(
        port: Arc<dyn GadgetsPort>,
        settings: Entity<SettingsModel>,
        pool: BlockingPool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_pools(port, settings, pool, pool, cx)
    }

    /// A model whose gadget calls run on `pool` and whose icon reads run on
    /// `decode_pool`.
    pub fn with_pools(
        port: Arc<dyn GadgetsPort>,
        settings: Entity<SettingsModel>,
        pool: BlockingPool,
        decode_pool: BlockingPool,
        cx: &mut Context<Self>,
    ) -> Self {
        // Subscribing first is what keeps a change that lands during the
        // first read: it waits on the stream and the model takes it then.
        let _pump = pump::pump(port.status_changes(), cx.weak_entity(), cx, Self::apply);
        let _subscriptions = vec![cx.subscribe(&settings, |_, _, event: &SettingChanged, cx| {
            if matches!(parse_gadget_key(&event.key), Some((_, GadgetKey::Enabled))) {
                cx.notify();
            }
        })];
        let status = port.status();
        let mut model = Self {
            gadgets: port.list(),
            status: BTreeMap::new(),
            load_failures: port.load_failures(),
            port,
            settings,
            starts: HashMap::new(),
            retrying: HashMap::new(),
            pool,
            decode_pool,
            icon_deadline: DECODE_TIMEOUT,
            icon_retry_after: DECODE_RETRY_DELAY,
            icons_loading: HashSet::new(),
            icons_hung: HashSet::new(),
            icons: HashMap::new(),
            _pump,
            _subscriptions,
        };
        // A gadget may be starting already, as at launch.
        model.apply(status, cx);
        model
    }

    /// Sets the icon deadline and the wait before a retry.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_icon_timing(&mut self, deadline: Duration, retry_after: Duration) {
        self.icon_deadline = deadline;
        self.icon_retry_after = retry_after;
    }

    /// The port the settings views of gadgets open their sessions through.
    pub fn port(&self) -> &Arc<dyn GadgetsPort> {
        &self.port
    }

    /// The tree of the stats item `item` of the gadget's settings page.
    /// The gadget gets [`MESSAGE_TIMEOUT`] to answer. Dropping the task
    /// abandons the call; one no thread has taken yet never runs.
    pub fn stats(&self, id: &GadgetId, item: &str, cx: &App) -> Task<Result<StatsTree, PortError>> {
        let (id, item) = (id.clone(), item.to_owned());
        self.ask_gadget(cx, move |port| port.stats(&id, &item))
    }

    /// Runs the action item `item` of the gadget's settings page. The
    /// gadget gets [`MESSAGE_TIMEOUT`] to answer. Dropping the task
    /// cancels an action no thread has taken yet, so the page awaits it in a
    /// detached task. An action that still waits for a thread when the limit
    /// ends is cancelled too.
    pub fn settings_action(
        &self,
        id: &GadgetId,
        item: &str,
        activation: UserActivation,
        cx: &App,
    ) -> Task<Result<(), PortError>> {
        let (id, item) = (id.clone(), item.to_owned());
        self.ask_gadget(cx, move |port| port.settings_action(&id, &item, activation))
    }

    /// The answer of `call`, or an error once [`MESSAGE_TIMEOUT`] has passed.
    fn ask_gadget<T: Send + 'static>(
        &self,
        cx: &App,
        call: impl FnOnce(&dyn GadgetsPort) -> Result<T, PortError> + Send + 'static,
    ) -> Task<Result<T, PortError>> {
        let port = self.port.clone();
        let answer = self.pool.run_port(cx, NO_ANSWER, move || call(&*port));
        let timeout = cx.background_executor().timer(MESSAGE_TIMEOUT);
        cx.background_executor().spawn(async move {
            match future::select(std::pin::pin!(answer), timeout).await {
                future::Either::Left((answer, _)) => answer,
                future::Either::Right(_) => {
                    Err(PortError::new("The gadget did not answer in time"))
                }
            }
        })
    }

    /// The image file of the gadget's icon, decoded at `pixel_size`
    /// square, once it is ready.
    pub fn icon_image(
        &mut self,
        id: &GadgetId,
        pixel_size: u32,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let key = (id.clone(), pixel_size);
        match self.icons.get(&key) {
            Some(IconState::Ready(image)) => return Some(image.clone()),
            Some(IconState::Loading | IconState::Failed) => return None,
            None => {}
        }
        if self.icons_hung.contains(id) {
            self.icons.insert(key, IconState::Failed);
            return None;
        }
        if self.icons_loading.contains(id) {
            // Another size of the same file is on its way. Its end
            // notifies, and the view asks again.
            return None;
        }
        self.icons_loading.insert(id.clone());
        self.icons.insert(key.clone(), IconState::Loading);
        let port = self.port.clone();
        let gadget = id.clone();
        let source = DecodeSource::Gadget(gadget.clone());
        let job = self.decode_pool.run_decode(cx, source, move || {
            let bytes = port.icon_image(&gadget)?;
            gadget_icon::decode_image(&bytes, pixel_size).map(Arc::new)
        });
        let deadline = cx.background_executor().timer(self.icon_deadline);
        let retry_after = self.icon_retry_after;
        let decode_pool = self.decode_pool;
        cx.spawn(async move |this, cx| {
            let outcome = within(job, deadline).await;
            let unavailable = matches!(outcome, Decoded::Unavailable);
            let hung = matches!(outcome, Decoded::Overran);
            if unavailable || hung {
                // Icons queued behind hung decodes need not wait for the
                // next submit to get the turns the hung ones hold.
                decode_pool.check_overdue();
            }
            let gadget_id = key.0.clone();
            let image = match outcome {
                Decoded::Done(image) => image,
                Decoded::Failed(_) | Decoded::Unavailable | Decoded::Overran => None,
            };
            let failed_key = key.clone();
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                let state = image.map_or(IconState::Failed, IconState::Ready);
                this.icons.insert(key, state);
                this.icons_loading.remove(&gadget_id);
                if hung {
                    this.icons_hung.insert(gadget_id);
                }
                cx.notify();
            }));
            if unavailable {
                // The pool was full or slow, not the file bad: ask again
                // later, so a pool that recovers shows the icon.
                cx.background_executor().timer(retry_after).await;
                torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                    this.icons.remove(&failed_key);
                    cx.notify();
                }));
            }
        })
        .detach();
        None
    }

    pub fn gadgets(&self) -> &[GadgetDescription] {
        &self.gadgets
    }

    /// Whether the gadget is switched on. Unset counts as on, as in the
    /// host.
    pub fn is_enabled(&self, id: &GadgetId, cx: &App) -> bool {
        self.settings
            .read(cx)
            .get_raw(&enabled_key(id))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true)
    }

    /// Whether the user can't turn the gadget off.
    pub fn is_always_on(&self, id: &GadgetId) -> bool {
        self.gadgets
            .iter()
            .any(|gadget| gadget.id == *id && gadget.always_on)
    }

    /// Why the gadget failed to start, while it is switched on and failed.
    pub fn enable_failure(&self, id: &GadgetId) -> Option<&str> {
        self.status.get(id)?.start_failure().map(String::as_str)
    }

    /// The gadgets that are turned on and failed to start, as
    /// `(id, name)` in id order. A failure of a gadget the list does not
    /// know shows under its id.
    pub fn failed_gadgets(&self) -> Vec<(GadgetId, String)> {
        self.named(|status| status.start_failure().is_some())
    }

    /// Why the gadget was turned off after a crash, until it starts again or
    /// is turned off.
    pub fn crash(&self, id: &GadgetId) -> Option<&str> {
        self.status.get(id)?.crash().map(String::as_str)
    }

    /// What the running gadget `id` reported as wrong.
    pub fn problem(&self, id: &GadgetId) -> Option<&str> {
        self.status.get(id)?.problem.as_deref()
    }

    /// What the host says about the gadget `id`, in the order of the notes'
    /// kinds. Unlike a problem, these also show while the gadget is off.
    pub fn host_notes(&self, id: &GadgetId) -> Vec<&str> {
        self.status
            .get(id)
            .into_iter()
            .flat_map(|status| status.host_notes.values())
            .map(String::as_str)
            .collect()
    }

    /// The prefixes the running gadget `id` claims, each with the gadget
    /// that owns it instead when this one lost it.
    pub fn prefixes(&self, id: &GadgetId) -> Vec<PrefixClaim> {
        self.port.prefixes(id)
    }

    /// The gadgets that crashed and were turned off, as `(id, name)` in
    /// id order. A crash of a gadget the list does not know shows under
    /// its id.
    pub fn crashed_gadgets(&self) -> Vec<(GadgetId, String)> {
        self.named(|status| status.crash().is_some())
    }

    /// The gadgets the host cannot watch the clipboard for, as
    /// `(id, name)` in id order.
    pub fn gadgets_without_clipboard_watch(&self) -> Vec<(GadgetId, String)> {
        self.named(cannot_watch_the_clipboard)
    }

    /// The gadgets whose record `wanted` picks, as `(id, name)` in id
    /// order.
    fn named(&self, wanted: fn(&GadgetStatus) -> bool) -> Vec<(GadgetId, String)> {
        self.status
            .iter()
            .filter(|(_, status)| wanted(status))
            .map(|(id, _)| (id.clone(), self.name_of(id)))
            .collect()
    }

    /// The gadgets the loader skipped.
    pub fn load_failures(&self) -> &[LoadFailure] {
        &self.load_failures
    }

    /// Whether the host loaded the gadget `id`.
    pub fn is_loaded(&self, id: &GadgetId) -> bool {
        self.gadgets.iter().any(|gadget| gadget.id == *id)
    }

    /// The name of the gadget `id`, or its id when the list does not know
    /// it.
    pub fn name_of(&self, id: &GadgetId) -> String {
        self.gadgets
            .iter()
            .find(|gadget| gadget.id == *id)
            .map_or_else(|| id.to_string(), |gadget| gadget.name.clone())
    }

    /// The keys of every problem the launcher notice reports now, under
    /// which a dismissal is remembered.
    pub fn problem_keys(&self) -> Vec<String> {
        let failed = self
            .status
            .iter()
            .filter(|(_, status)| status.start_failure().is_some())
            .map(|(id, _)| start_failure_key(id));
        let crashed = self
            .status
            .iter()
            .filter(|(_, status)| status.crash().is_some())
            .map(|(id, _)| crash_key(id));
        let skipped = self.load_failures.iter().map(load_failure_key);
        let unwatched = self
            .status
            .iter()
            .filter(|(_, status)| cannot_watch_the_clipboard(status))
            .map(|(id, _)| clipboard_watch_key(id));
        failed
            .chain(crashed)
            .chain(skipped)
            .chain(unwatched)
            .collect()
    }

    /// Whether a start of the gadget `id` is under way.
    pub fn is_starting(&self, id: &GadgetId) -> bool {
        self.starts.contains_key(id)
    }

    /// Whether a start of the gadget `id` has been under way for
    /// [`SLOW_START`].
    pub fn starts_slowly(&self, id: &GadgetId) -> bool {
        self.starts.get(id).is_some_and(|start| start.slow)
    }

    pub fn is_retrying(&self, id: &GadgetId) -> bool {
        self.retrying.contains_key(id)
    }

    /// Starts the gadget again. "Retrying..." shows until the host
    /// answered and at least [`MIN_RETRY_DISPLAY_DURATION`] passed. A second retry
    /// of the same gadget meanwhile does nothing.
    pub fn retry_enable(&mut self, id: &GadgetId, cx: &mut Context<Self>) {
        if self.retrying.contains_key(id) {
            return;
        }
        let port = self.port.clone();
        let gadget = id.clone();
        let job = self.pool.run_port(cx, "a background task failed", move || {
            port.retry_enable(&gadget)
        });
        let gadget = id.clone();
        let task = cx.spawn(async move |this, cx| {
            let shown = cx.background_executor().timer(MIN_RETRY_DISPLAY_DURATION);
            let result = job.await;
            shown.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.retry_finished(gadget, result, cx)),
            );
        });
        self.retrying.insert(id.clone(), task);
        cx.notify();
    }

    fn retry_finished(
        &mut self,
        id: GadgetId,
        result: Result<(), PortError>,
        cx: &mut Context<Self>,
    ) {
        self.retrying.remove(&id);
        self.apply(self.port.status(), cx);
        let error = result.err().map(|error| error.message);
        // The host records why `enable()` failed; an error before that
        // (an unknown gadget, a failed job) is shown in its place.
        if let Some(error) = error {
            log::warn!(gadget:% = id, reason:% = error; "Could not start a gadget again: {error}");
            let status = self.status.entry(id).or_default();
            if status.start_failure().is_none() {
                status.not_running = Some(NotRunning::FailedToStart(error));
            }
        }
        cx.notify();
    }

    /// Takes the host's records, and follows the starts they tell of.
    fn apply(&mut self, status: BTreeMap<GadgetId, GadgetStatus>, cx: &mut Context<Self>) {
        self.status = status;
        let under_way = |status: &GadgetStatus| status.not_running == Some(NotRunning::Starting);
        self.starts
            .retain(|id, _| self.status.get(id).is_some_and(under_way));
        for (id, _) in self.status.iter().filter(|(_, status)| under_way(status)) {
            self.starts.entry(id.clone()).or_insert_with(|| Start {
                slow: false,
                _timer: turn_slow_in_time(id.clone(), cx),
            });
        }
        cx.notify();
    }

    /// Reads the gadgets and the skipped gadgets again. Both are fixed for
    /// the process, so only a test that scripts its port needs this.
    #[cfg(any(test, feature = "test-support"))]
    pub fn reread_list(&mut self, cx: &mut Context<Self>) {
        self.gadgets = self.port.list();
        self.load_failures = self.port.load_failures();
        cx.notify();
    }
}

/// Marks the start of `id` as slow once [`SLOW_START`] has passed.
fn turn_slow_in_time(id: GadgetId, cx: &mut Context<GadgetsModel>) -> Task<()> {
    let time = cx.background_executor().timer(SLOW_START);
    cx.spawn(async move |this, cx| {
        time.await;
        torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
            if let Some(start) = this.starts.get_mut(&id) {
                start.slow = true;
                cx.notify();
            }
        }));
    })
}

fn cannot_watch_the_clipboard(status: &GadgetStatus) -> bool {
    status
        .host_notes
        .contains_key(&HostNoteKind::ClipboardWatch)
}

/// The key of a failed start in the dismissed problems.
pub fn start_failure_key(id: &GadgetId) -> String {
    id.to_string()
}

/// The key of a crash in the dismissed problems.
pub fn crash_key(id: &GadgetId) -> String {
    format!("crash:{id}")
}

/// The key of a clipboard the host cannot watch in the dismissed problems.
pub fn clipboard_watch_key(id: &GadgetId) -> String {
    format!("clipboard-watch:{id}")
}

/// The key of a gadget the loader skipped in the dismissed problems. Such a
/// gadget has no id, so its path stands in.
pub fn load_failure_key(failure: &LoadFailure) -> String {
    format!("load:{}", failure.path.display())
}

/// What the launcher notice and the Gadgets page say about a gadget the
/// loader skipped.
pub fn load_failure_text(failure: &LoadFailure) -> String {
    format!("{} could not be loaded: {}", failure.name, failure.reason())
}

/// What the launcher notice says about one gadget that crashed.
pub fn crash_notice_text(name: &str) -> String {
    format!("{name} crashed")
}

/// What Settings say under a gadget's switch, and on its page, after
/// it crashed. The cause is technical and stays in the log file and the
/// developer console.
pub fn crash_banner_text(name: &str) -> String {
    format!("{name} crashed. Details in the log file.")
}

/// What Settings say under a gadget's switch when the gadget reported a
/// problem while it runs.
pub fn problem_banner_text(text: &str) -> String {
    format!("The gadget reported a problem: {text}")
}

/// What Settings say next to a prefix another gadget owns.
pub fn prefix_conflict_text(owner: &str) -> String {
    format!("{owner} owns this prefix, so this gadget is not asked for it")
}

/// Builds the model over `port`.
pub fn new(
    port: Arc<dyn GadgetsPort>,
    settings: Entity<SettingsModel>,
    cx: &mut App,
) -> Entity<GadgetsModel> {
    cx.new(|cx| GadgetsModel::new(port, settings, cx))
}

#[cfg(test)]
#[path = "gadgets_tests.rs"]
mod tests;
