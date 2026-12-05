// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetsModel`: the gadget list over `GadgetsPort`, with each gadget's
//! enabled flag, why it failed to start, and a running retry.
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
use torchsnap_core::gadget_host::LoadFailure;
use torchsnap_core::gadgets::{PrefixClaim, SettingsActionReply, StatLine};
use torchsnap_core::runtime::DecodeSource;

use crate::bridge::call::BlockingPool;
use crate::bridge::pump;
use crate::models::decode_job::{DECODE_DEADLINE, DECODE_RETRY_AFTER, Decoded, within};
use crate::models::settings::{SettingChanged, SettingsModel};
use crate::ports::PortError;
use crate::ports::gadgets::{GadgetDescription, GadgetsChange, GadgetsPort};
use crate::shared::gadget_icon;

/// How long "Retrying..." shows at least, so a retry that returns at once
/// still reads as one instead of a flicker.
pub const MIN_RETRY_DISPLAY: Duration = Duration::from_millis(600);

/// How long a settings page message may take. The slowest known one is
/// a list download in the bangs gadget.
pub const MESSAGE_TIMEOUT: Duration = Duration::from_secs(10);

/// The answer of `call`, or an error once [`MESSAGE_TIMEOUT`] has passed.
fn within_the_timeout<T: Send + 'static>(
    call: future::BoxFuture<'static, Result<T, PortError>>,
    cx: &App,
) -> Task<Result<T, PortError>> {
    let timeout = cx.background_executor().timer(MESSAGE_TIMEOUT);
    cx.background_executor().spawn(async move {
        match future::select(call, timeout).await {
            future::Either::Left((answer, _)) => answer,
            future::Either::Right(_) => Err(PortError::new("The gadget did not answer in time")),
        }
    })
}

/// Where one icon file stands.
enum IconState {
    Loading,
    Ready(Arc<RenderImage>),
    /// Unreadable, refused, undecodable or hanging the decoder; not read
    /// again, unless the image pool had no room or kept the job waiting
    /// until the deadline, when it is asked for again after a while.
    Failed,
}

pub struct GadgetsModel {
    port: Arc<dyn GadgetsPort>,
    settings: Entity<SettingsModel>,
    gadgets: Vec<GadgetDescription>,
    failures: BTreeMap<String, String>,
    crashes: BTreeMap<String, String>,
    problems: BTreeMap<String, String>,
    host_notes: BTreeMap<String, Vec<String>>,
    load_failures: Vec<LoadFailure>,
    retrying: HashMap<String, Task<()>>,
    pool: BlockingPool,
    decode_pool: BlockingPool,
    icon_deadline: Duration,
    icon_retry_after: Duration,
    /// The gadgets whose icon file is being decoded, at one size. The file
    /// is the same at every size, so the others wait until it ends: bytes
    /// that hang the decoder then take one image pool thread and not one
    /// per size.
    icons_loading: HashSet<String>,
    /// The gadgets whose icon file hung the decoder: not decoded again, at
    /// any size.
    icons_hung: HashSet<String>,
    /// Decoded icon files by gadget and pixel size. A gadget list is
    /// short and fixed, so nothing is evicted.
    icons: HashMap<(String, u32), IconState>,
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

    /// A model whose retries and icon reads run on `pool`; tests pass
    /// the test executor.
    pub fn with_pool(
        port: Arc<dyn GadgetsPort>,
        settings: Entity<SettingsModel>,
        pool: BlockingPool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_pools(port, settings, pool, pool, cx)
    }

    /// A model whose retries run on `pool` and whose icon reads run on
    /// `decode_pool`.
    pub fn with_pools(
        port: Arc<dyn GadgetsPort>,
        settings: Entity<SettingsModel>,
        pool: BlockingPool,
        decode_pool: BlockingPool,
        cx: &mut Context<Self>,
    ) -> Self {
        let _pump = pump::pump(port.changes(), cx.weak_entity(), cx, Self::apply);
        let _subscriptions = vec![cx.subscribe(&settings, |_, _, event: &SettingChanged, cx| {
            if event.key.starts_with("enabled.") {
                cx.notify();
            }
        })];
        Self {
            gadgets: port.list(),
            failures: port.enable_failures(),
            crashes: port.crashes(),
            problems: port.problems(),
            host_notes: port.host_notes(),
            load_failures: port.load_failures(),
            port,
            settings,
            retrying: HashMap::new(),
            pool,
            decode_pool,
            icon_deadline: DECODE_DEADLINE,
            icon_retry_after: DECODE_RETRY_AFTER,
            icons_loading: HashSet::new(),
            icons_hung: HashSet::new(),
            icons: HashMap::new(),
            _pump,
            _subscriptions,
        }
    }

    /// Sets the icon deadline and the wait before a retry.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_icon_timing(&mut self, deadline: Duration, retry_after: Duration) {
        self.icon_deadline = deadline;
        self.icon_retry_after = retry_after;
    }

    /// The rows of the stats item `item` of the gadget's settings page.
    /// The gadget gets [`MESSAGE_TIMEOUT`] to answer. Dropping the task
    /// abandons the call.
    pub fn stats(&self, id: &str, item: &str, cx: &App) -> Task<Result<Vec<StatLine>, PortError>> {
        within_the_timeout(self.port.stats(id, item), cx)
    }

    /// Runs the action item `item` of the gadget's settings page. The
    /// gadget gets [`MESSAGE_TIMEOUT`] to answer. Dropping the task
    /// abandons the call.
    pub fn settings_action(
        &self,
        id: &str,
        item: &str,
        cx: &App,
    ) -> Task<Result<SettingsActionReply, PortError>> {
        within_the_timeout(self.port.settings_action(id, item), cx)
    }

    /// The image file of the gadget's icon, decoded at `pixel_size`
    /// square, once it is ready.
    pub fn icon_image(
        &mut self,
        id: &str,
        pixel_size: u32,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let key = (id.to_owned(), pixel_size);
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
        self.icons_loading.insert(id.to_owned());
        self.icons.insert(key.clone(), IconState::Loading);
        let port = self.port.clone();
        let gadget = id.to_owned();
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
    pub fn is_enabled(&self, id: &str, cx: &App) -> bool {
        self.settings
            .read(cx)
            .get_raw(&enabled_key(id))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true)
    }

    /// Why the gadget failed to start, while it is switched on and failed.
    pub fn enable_failure(&self, id: &str) -> Option<&str> {
        self.failures.get(id).map(String::as_str)
    }

    /// The gadgets that are turned on and failed to start, as
    /// `(id, name)` in id order. A failure of a gadget the list does not
    /// know shows under its id.
    pub fn failed_gadgets(&self) -> Vec<(String, String)> {
        self.failures
            .keys()
            .map(|id| {
                let name = self
                    .gadgets
                    .iter()
                    .find(|gadget| &gadget.id == id)
                    .map_or(id, |gadget| &gadget.name);
                (id.clone(), name.clone())
            })
            .collect()
    }

    /// Why the gadget was turned off after a crash, until it is turned on
    /// again.
    pub fn crash(&self, id: &str) -> Option<&str> {
        self.crashes.get(id).map(String::as_str)
    }

    /// What the running gadget `id` reported as wrong.
    pub fn problem(&self, id: &str) -> Option<&str> {
        self.problems.get(id).map(String::as_str)
    }

    /// What the host says about the gadget `id`, in the order of the notes'
    /// kinds. Unlike a problem, these also show while the gadget is off.
    pub fn host_notes(&self, id: &str) -> &[String] {
        self.host_notes.get(id).map_or(&[], Vec::as_slice)
    }

    /// The prefixes the running gadget `id` claims, each with the gadget
    /// that owns it instead when this one lost it.
    pub fn prefixes(&self, id: &str) -> Vec<PrefixClaim> {
        self.port.prefixes(id)
    }

    /// The gadgets that crashed and were turned off, as `(id, name)` in
    /// id order. A crash of a gadget the list does not know shows under
    /// its id.
    pub fn crashed_gadgets(&self) -> Vec<(String, String)> {
        self.crashes
            .keys()
            .map(|id| {
                let name = self
                    .gadgets
                    .iter()
                    .find(|gadget| &gadget.id == id)
                    .map_or(id, |gadget| &gadget.name);
                (id.clone(), name.clone())
            })
            .collect()
    }

    /// The gadgets the loader skipped.
    pub fn load_failures(&self) -> &[LoadFailure] {
        &self.load_failures
    }

    pub fn is_retrying(&self, id: &str) -> bool {
        self.retrying.contains_key(id)
    }

    /// Starts the gadget again. "Retrying..." shows until the host
    /// answered and at least [`MIN_RETRY_DISPLAY`] passed. A second retry
    /// of the same gadget meanwhile does nothing.
    pub fn retry_enable(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.retrying.contains_key(id) {
            return;
        }
        let port = self.port.clone();
        let gadget = id.to_owned();
        let job = self.pool.run(cx, move || port.retry_enable(&gadget));
        let gadget = id.to_owned();
        let task = cx.spawn(async move |this, cx| {
            let shown = cx.background_executor().timer(MIN_RETRY_DISPLAY);
            let result = job.await;
            shown.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.retry_finished(gadget, result, cx)),
            );
        });
        self.retrying.insert(id.to_owned(), task);
        cx.notify();
    }

    fn retry_finished(
        &mut self,
        id: String,
        result: Result<Result<(), PortError>, crate::bridge::main_thread::BridgeError>,
        cx: &mut Context<Self>,
    ) {
        self.retrying.remove(&id);
        self.failures = self.port.enable_failures();
        let error = match result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error.message),
            Err(error) => Some(error.to_string()),
        };
        // The host records why `enable()` failed; an error before that
        // (an unknown gadget, a failed job) is shown in its place.
        if let Some(error) = error {
            log::warn!("retrying gadget {id} failed: {error}");
            self.failures.entry(id).or_insert(error);
        }
        cx.notify();
    }

    fn apply(&mut self, change: GadgetsChange, cx: &mut Context<Self>) {
        if change == GadgetsChange::Resync {
            self.gadgets = self.port.list();
            self.load_failures = self.port.load_failures();
        }
        self.failures = self.port.enable_failures();
        self.crashes = self.port.crashes();
        self.problems = self.port.problems();
        self.host_notes = self.port.host_notes();
        cx.notify();
    }
}

/// What the launcher notice and the Gadgets page say about a gadget the
/// loader skipped.
pub fn load_failure_text(failure: &LoadFailure) -> String {
    format!("{} could not be loaded: {}", failure.name, failure.reason())
}

/// What the launcher notice says about one gadget that crashed.
pub fn crash_notice_text(name: &str) -> String {
    format!("{name} crashed and was turned off")
}

/// What the launcher notice says about several gadgets that crashed.
pub fn crash_notice_plural_text(count: usize) -> String {
    format!("{count} gadgets crashed and were turned off")
}

/// What Settings say under a gadget's switch, and on its page, after
/// it crashed. The cause is technical and stays in the log file and the
/// developer console.
pub fn crash_banner_text(name: &str) -> String {
    format!("{name} crashed and was turned off. Details in the log file.")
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

fn enabled_key(id: &str) -> String {
    format!("enabled.{id}")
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
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::TestAppContext;
    use serde_json::json;
    use torchsnap_core::error::SharedError;
    use torchsnap_core::gadgets::{SettingsActionReply, StatLine};

    use super::*;
    use crate::ports::settings::SettingsPort;
    use crate::test_support::gadgets::{FakeGadgets, load_failure, native};
    use crate::test_support::settings::FakeSettings;

    struct Rig {
        gadgets: Arc<FakeGadgets>,
        settings: Entity<SettingsModel>,
        model: Entity<GadgetsModel>,
        notified: Rc<Cell<usize>>,
        _observer: Subscription,
    }

    fn rig(settings: &[(&'static str, serde_json::Value)], cx: &mut TestAppContext) -> Rig {
        let gadgets = FakeGadgets::new(vec![
            native("clipboard-manager", "Clipboard"),
            native("app-launcher", "App Launcher"),
        ]);
        let store: Arc<dyn SettingsPort> = FakeSettings::new(settings.iter().cloned());
        let port: Arc<dyn GadgetsPort> = gadgets.clone();
        let notified = Rc::new(Cell::new(0));
        let counter = notified.clone();
        cx.update(|cx| {
            let settings =
                cx.new(|cx| SettingsModel::with_pool(store, BlockingPool::TestExecutor, cx));
            let model = cx.new(|cx| {
                GadgetsModel::with_pool(port, settings.clone(), BlockingPool::TestExecutor, cx)
            });
            let _observer = cx.observe(&model, move |_, _| counter.set(counter.get() + 1));
            Rig {
                gadgets,
                settings,
                model,
                notified,
                _observer,
            }
        })
    }

    #[gpui::test]
    fn the_list_comes_from_the_port(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let ids = rig.model.read_with(cx, |model, _| {
            model
                .gadgets()
                .iter()
                .map(|gadget| gadget.id.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(ids, ["clipboard-manager", "app-launcher"]);
    }

    #[gpui::test]
    fn enabled_follows_the_settings_key_and_unset_means_on(cx: &mut TestAppContext) {
        let rig = rig(&[("enabled.clipboard-manager", json!(false))], cx);
        let read = |rig: &Rig, cx: &mut TestAppContext| {
            cx.update(|cx| {
                let model = rig.model.read(cx);
                (
                    model.is_enabled("clipboard-manager", cx),
                    model.is_enabled("app-launcher", cx),
                )
            })
        };
        assert_eq!(read(&rig, cx), (false, true));

        rig.settings.update(cx, |settings, cx| {
            settings.set_raw("enabled.clipboard-manager", json!(true), cx);
        });
        cx.run_until_parked();
        assert_eq!(read(&rig, cx), (true, true));
        assert_eq!(rig.notified.get(), 1, "a switch re-renders the gadget list");
    }

    #[gpui::test]
    fn other_settings_do_not_notify(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.settings.update(cx, |settings, cx| {
            settings.set_raw("mascotMode", json!("off"), cx);
        });
        cx.run_until_parked();
        assert_eq!(rig.notified.get(), 0);
    }

    #[gpui::test]
    fn a_failure_announced_by_the_host_shows(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets
            .set_failures([("clipboard-manager", "the pasteboard is gone")]);
        cx.run_until_parked();
        assert_eq!(
            rig.model.read_with(cx, |model, _| model
                .enable_failure("clipboard-manager")
                .map(str::to_owned)),
            Some("the pasteboard is gone".to_owned())
        );
    }

    #[gpui::test]
    fn crashed_gadgets_are_named_by_the_list_and_follow_the_hosts_notes(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets
            .set_crashes([("clipboard-manager", "wasm trap"), ("ghost", "gone")]);
        cx.run_until_parked();

        rig.model.read_with(cx, |model, _| {
            assert_eq!(
                model.crashed_gadgets(),
                [
                    ("clipboard-manager".to_owned(), "Clipboard".to_owned()),
                    ("ghost".to_owned(), "ghost".to_owned()),
                ]
            );
            assert_eq!(model.crash("clipboard-manager"), Some("wasm trap"));
            assert_eq!(model.crash("app-launcher"), None);
        });

        rig.gadgets.set_crashes([]);
        cx.run_until_parked();
        rig.model
            .read_with(cx, |model, _| assert!(model.crashed_gadgets().is_empty()));
    }

    #[gpui::test]
    fn reported_problems_follow_the_hosts_notes(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets
            .set_problems([("clipboard-manager", "token expired")]);
        cx.run_until_parked();

        rig.model.read_with(cx, |model, _| {
            assert_eq!(model.problem("clipboard-manager"), Some("token expired"));
            assert_eq!(model.problem("app-launcher"), None);
        });

        rig.gadgets.set_problems([]);
        cx.run_until_parked();
        rig.model.read_with(cx, |model, _| {
            assert_eq!(model.problem("clipboard-manager"), None)
        });
    }

    #[gpui::test]
    fn host_notes_follow_the_hosts_notes_in_kind_order(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.model.read_with(cx, |model, _| {
            assert!(model.host_notes("clipboard-manager").is_empty());
        });

        rig.gadgets.set_host_notes([(
            "clipboard-manager",
            vec!["pictures are off", "a call ran long"],
        )]);
        cx.run_until_parked();
        rig.model.read_with(cx, |model, _| {
            assert_eq!(
                model.host_notes("clipboard-manager"),
                ["pictures are off", "a call ran long"]
            );
            assert!(model.host_notes("app-launcher").is_empty());
        });

        rig.gadgets.set_host_notes([]);
        cx.run_until_parked();
        rig.model.read_with(cx, |model, _| {
            assert!(model.host_notes("clipboard-manager").is_empty());
        });
    }

    #[gpui::test]
    fn the_prefixes_of_a_gadget_are_what_the_host_says_it_claims(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets.set_prefixes(
            "clipboard-manager",
            &[("clip:", None), ("!", Some("bangs"))],
        );
        cx.run_until_parked();

        rig.model.read_with(cx, |model, _| {
            let claims = model.prefixes("clipboard-manager");
            assert_eq!(claims.len(), 2);
            assert_eq!(claims[1].prefix, "!");
            assert_eq!(claims[1].lost_to.as_deref(), Some("bangs"));
            assert!(model.prefixes("app-launcher").is_empty());
        });
    }

    #[test]
    fn the_conflict_text_names_the_gadget_that_owns_the_prefix() {
        assert_eq!(
            prefix_conflict_text("Bangs"),
            "Bangs owns this prefix, so this gadget is not asked for it"
        );
    }

    #[test]
    fn the_problem_text_says_that_the_gadget_reported_it() {
        assert_eq!(
            problem_banner_text("token expired"),
            "The gadget reported a problem: token expired"
        );
    }

    #[test]
    fn the_crash_texts_name_the_gadget_and_send_the_cause_to_the_log() {
        assert_eq!(
            crash_notice_text("Clipboard"),
            "Clipboard crashed and was turned off"
        );
        assert_eq!(
            crash_notice_plural_text(3),
            "3 gadgets crashed and were turned off"
        );
        assert_eq!(
            crash_banner_text("Clipboard"),
            "Clipboard crashed and was turned off. Details in the log file."
        );
    }

    #[gpui::test]
    fn failed_gadgets_are_named_by_the_list_and_fall_back_to_the_id(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets
            .set_failures([("clipboard-manager", "broken"), ("ghost", "gone")]);
        cx.run_until_parked();
        assert_eq!(
            rig.model.read_with(cx, |model, _| model.failed_gadgets()),
            [
                ("clipboard-manager".to_owned(), "Clipboard".to_owned()),
                ("ghost".to_owned(), "ghost".to_owned()),
            ]
        );
    }

    #[gpui::test]
    fn the_gadgets_the_loader_skipped_come_from_the_port_and_a_resync_reads_them_again(
        cx: &mut TestAppContext,
    ) {
        let rig = rig(&[], cx);
        rig.gadgets
            .set_load_failures(vec![load_failure("Weather", "no such file")]);
        rig.gadgets.announce(GadgetsChange::Resync);
        cx.run_until_parked();
        let skipped: Vec<(String, String)> = rig.model.read_with(cx, |model, _| {
            model
                .load_failures()
                .iter()
                .map(|failure| (failure.name.clone(), failure.reason()))
                .collect()
        });
        assert_eq!(skipped, [("Weather".to_owned(), "no such file".to_owned())]);
    }

    #[test]
    fn a_skipped_gadget_reads_name_could_not_be_loaded_reason() {
        assert_eq!(
            load_failure_text(&load_failure("Weather", "no such file")),
            "Weather could not be loaded: no such file"
        );
    }

    #[test]
    fn a_skipped_gadget_reads_the_root_cause_not_the_loader_steps() {
        let failure = LoadFailure::new(
            "Weather".to_owned(),
            None,
            anyhow::anyhow!("manifest.toml is not valid").context("build the bridge"),
        );

        assert_eq!(
            load_failure_text(&failure),
            "Weather could not be loaded: manifest.toml is not valid"
        );
    }

    #[gpui::test]
    fn retrying_shows_for_at_least_600_ms(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets.set_failures([("clipboard-manager", "broken")]);
        rig.gadgets.script_retry("clipboard-manager", Ok(()), None);
        cx.run_until_parked();

        rig.model
            .update(cx, |model, cx| model.retry_enable("clipboard-manager", cx));
        let retrying = |cx: &mut TestAppContext| {
            rig.model
                .read_with(cx, |model, _| model.is_retrying("clipboard-manager"))
        };
        cx.run_until_parked();
        assert!(retrying(cx), "the host answered at once, the label stays");
        assert_eq!(
            rig.gadgets.calls().last().map(String::as_str),
            Some("retry_enable clipboard-manager")
        );

        cx.executor()
            .advance_clock(MIN_RETRY_DISPLAY - Duration::from_millis(1));
        cx.run_until_parked();
        assert!(retrying(cx));

        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert!(!retrying(cx));
        assert_eq!(
            rig.model.read_with(cx, |model, _| model
                .enable_failure("clipboard-manager")
                .map(str::to_owned)),
            None
        );
    }

    #[gpui::test]
    fn a_second_retry_while_one_runs_does_nothing(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.model.update(cx, |model, cx| {
            model.retry_enable("app-launcher", cx);
            model.retry_enable("app-launcher", cx);
        });
        cx.executor().advance_clock(MIN_RETRY_DISPLAY);
        cx.run_until_parked();
        let retries = rig
            .gadgets
            .calls()
            .iter()
            .filter(|call| call.starts_with("retry_enable"))
            .count();
        assert_eq!(retries, 1);
    }

    #[gpui::test]
    fn a_failed_retry_shows_the_hosts_reason(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets.script_retry(
            "clipboard-manager",
            Err(PortError::new("enable failed")),
            Some("still broken"),
        );
        rig.model
            .update(cx, |model, cx| model.retry_enable("clipboard-manager", cx));
        cx.executor().advance_clock(MIN_RETRY_DISPLAY);
        cx.run_until_parked();
        assert_eq!(
            rig.model.read_with(cx, |model, _| model
                .enable_failure("clipboard-manager")
                .map(str::to_owned)),
            Some("still broken".to_owned())
        );
    }

    #[gpui::test]
    fn a_failed_retry_without_a_host_reason_shows_the_error(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets.script_retry(
            "nonexistent",
            Err(PortError::new("unknown gadget source: nonexistent")),
            None,
        );
        rig.model
            .update(cx, |model, cx| model.retry_enable("nonexistent", cx));
        cx.executor().advance_clock(MIN_RETRY_DISPLAY);
        cx.run_until_parked();
        assert_eq!(
            rig.model.read_with(cx, |model, _| model
                .enable_failure("nonexistent")
                .map(str::to_owned)),
            Some("unknown gadget source: nonexistent".to_owned())
        );
    }

    #[gpui::test]
    async fn a_stats_call_reaches_the_gadget_and_returns_its_rows(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let rows = vec![StatLine {
            label: "Lists".to_owned(),
            value: "3".to_owned(),
        }];
        rig.gadgets
            .script_stats("app-launcher", "settings_stats", Ok(rows.clone()));
        let task = rig.model.read_with(cx, |model, cx| {
            model.stats("app-launcher", "settings_stats", cx)
        });
        cx.run_until_parked();
        assert_eq!(task.await, Ok(rows));
        assert_eq!(
            rig.gadgets.calls().last().map(String::as_str),
            Some("stats app-launcher settings_stats")
        );
    }

    #[gpui::test]
    async fn an_action_call_reaches_the_gadget_and_returns_its_reply(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let reply = SettingsActionReply {
            message: Some("no network".to_owned()),
        };
        rig.gadgets
            .script_action("app-launcher", "settings_refresh", Ok(reply.clone()));
        let task = rig.model.read_with(cx, |model, cx| {
            model.settings_action("app-launcher", "settings_refresh", cx)
        });
        cx.run_until_parked();
        assert_eq!(task.await, Ok(reply));
        assert_eq!(
            rig.gadgets.calls().last().map(String::as_str),
            Some("settings_action app-launcher settings_refresh")
        );
    }

    #[gpui::test]
    async fn a_gadget_error_comes_back_as_the_error(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let failure =
            PortError::caused_by("The gadget did not answer", SharedError::msg("no network"));
        rig.gadgets
            .script_action("app-launcher", "settings_refresh", Err(failure.clone()));
        let task = rig.model.read_with(cx, |model, cx| {
            model.settings_action("app-launcher", "settings_refresh", cx)
        });
        assert_eq!(task.await, Err(failure));
    }

    #[gpui::test]
    async fn a_call_without_an_answer_fails_after_ten_seconds(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let _held = rig.gadgets.hold_action("app-launcher", "settings_refresh");
        let task = rig.model.read_with(cx, |model, cx| {
            model.settings_action("app-launcher", "settings_refresh", cx)
        });
        cx.executor()
            .advance_clock(MESSAGE_TIMEOUT - Duration::from_millis(1));
        cx.run_until_parked();
        assert!(!task.is_ready(), "still waiting just before the limit");

        cx.executor().advance_clock(Duration::from_millis(1));
        assert_eq!(
            task.await,
            Err(PortError::new("The gadget did not answer in time"))
        );
    }

    #[gpui::test]
    async fn a_stats_call_without_an_answer_fails_after_ten_seconds(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let _held = rig.gadgets.hold_stats("app-launcher", "settings_stats");
        let task = rig.model.read_with(cx, |model, cx| {
            model.stats("app-launcher", "settings_stats", cx)
        });
        cx.executor().advance_clock(MESSAGE_TIMEOUT);
        assert_eq!(
            task.await,
            Err(PortError::new("The gadget did not answer in time"))
        );
    }

    #[gpui::test]
    fn a_resync_reads_the_list_again(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets.announce(GadgetsChange::Resync);
        cx.run_until_parked();
        let lists = rig
            .gadgets
            .calls()
            .iter()
            .filter(|call| *call == "list")
            .count();
        assert_eq!(lists, 2);
    }

    #[gpui::test]
    fn the_pump_ends_with_the_model(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.run_until_parked();
        assert_eq!(rig.gadgets.listening(), 1);
        let gadgets = rig.gadgets.clone();
        drop(rig);
        // GPUI releases a dropped entity when it next flushes its effects.
        cx.update(|_| {});
        cx.run_until_parked();
        assert_eq!(gadgets.listening(), 0);
    }

    fn png(edge: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(edge, edge, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encoding to memory cannot fail");
        bytes
    }

    fn icon_image(
        rig: &Rig,
        id: &str,
        pixel_size: u32,
        cx: &mut TestAppContext,
    ) -> Option<(u32, u32)> {
        rig.model
            .update(cx, |model, cx| model.icon_image(id, pixel_size, cx))
            .map(|image| {
                let size = image.size(0);
                (size.width.0 as u32, size.height.0 as u32)
            })
    }

    #[gpui::test]
    fn an_icon_image_arrives_decoded_after_the_read_and_notifies(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets.script_icon("clipboard-manager", png(64));

        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        cx.run_until_parked();

        assert_eq!(
            icon_image(&rig, "clipboard-manager", 36, cx),
            Some((36, 36))
        );
        assert_eq!(rig.notified.get(), 1, "the view draws the image");
        let reads = rig
            .gadgets
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("icon_image"))
            .count();
        assert_eq!(reads, 1, "asking again reads nothing");
    }

    #[gpui::test]
    fn each_pixel_size_is_decoded_on_its_own(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.gadgets.script_icon("clipboard-manager", png(64));
        icon_image(&rig, "clipboard-manager", 16, cx);
        icon_image(&rig, "clipboard-manager", 40, cx);
        cx.run_until_parked();
        // The second size waited for the first and is asked for again.
        icon_image(&rig, "clipboard-manager", 40, cx);
        cx.run_until_parked();

        assert_eq!(
            icon_image(&rig, "clipboard-manager", 16, cx),
            Some((16, 16))
        );
        assert_eq!(
            icon_image(&rig, "clipboard-manager", 40, cx),
            Some((40, 40))
        );
    }

    #[gpui::test]
    fn a_file_that_is_no_image_stays_without_a_picture_and_is_not_read_again(
        cx: &mut TestAppContext,
    ) {
        let rig = rig(&[], cx);
        rig.gadgets
            .script_icon("clipboard-manager", b"not an image".to_vec());
        icon_image(&rig, "clipboard-manager", 36, cx);
        cx.run_until_parked();

        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        let reads = rig
            .gadgets
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("icon_image"))
            .count();
        assert_eq!(reads, 1);
    }

    #[gpui::test]
    fn a_gadget_without_an_icon_file_stays_without_a_picture(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        icon_image(&rig, "app-launcher", 36, cx);
        cx.run_until_parked();
        assert_eq!(icon_image(&rig, "app-launcher", 36, cx), None);
    }

    // ---------------------------------------------------------
    // Icons on the image pool
    // ---------------------------------------------------------

    use std::time::Duration;

    use torchsnap_core::runtime::{DecodeSource, HUNG_AFTER, IMAGE_DECODE_THREAD, MAX_PENDING};

    use crate::bridge::call::PrivatePool;
    use crate::test_support::gate::{Gate, HANDOVER_LIMIT};

    /// A rig whose retries run on `pool` and whose icon reads run on
    /// `decode_pool`.
    fn rig_on(pool: BlockingPool, decode_pool: BlockingPool, cx: &mut TestAppContext) -> Rig {
        let gadgets = FakeGadgets::new(vec![
            native("clipboard-manager", "Clipboard"),
            native("app-launcher", "App Launcher"),
            native("bangs", "Bangs"),
        ]);
        let store: Arc<dyn SettingsPort> = FakeSettings::new([]);
        let port: Arc<dyn GadgetsPort> = gadgets.clone();
        let notified = Rc::new(Cell::new(0));
        let counter = notified.clone();
        cx.update(|cx| {
            let settings =
                cx.new(|cx| SettingsModel::with_pool(store, BlockingPool::TestExecutor, cx));
            let model = cx
                .new(|cx| GadgetsModel::with_pools(port, settings.clone(), pool, decode_pool, cx));
            let _observer = cx.observe(&model, move |_, _| counter.set(counter.get() + 1));
            Rig {
                gadgets,
                settings,
                model,
                notified,
                _observer,
            }
        })
    }

    /// `receiver`'s answer, or a panic after ten seconds of the test clock.
    async fn within_ten_seconds<T>(
        receiver: futures::channel::oneshot::Receiver<T>,
        cx: &TestAppContext,
    ) -> T {
        let timer = cx.executor().timer(Duration::from_secs(10));
        match futures::future::select(receiver, timer).await {
            futures::future::Either::Left((Ok(answer), _)) => answer,
            futures::future::Either::Left((Err(_), _)) => panic!("the sender went away"),
            futures::future::Either::Right(((), _)) => panic!("the wait ended without an answer"),
        }
    }

    /// Resolves at the model's next notification.
    fn next_notification(
        rig: &Rig,
        cx: &mut TestAppContext,
    ) -> futures::channel::oneshot::Receiver<()> {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let mut sender = Some(sender);
        let subscription = cx.update(|cx| {
            cx.observe(&rig.model, move |_, _| {
                if let Some(sender) = sender.take() {
                    torchsnap_core::best_effort::discard(sender.send(()), "the test may be over");
                }
            })
        });
        // The test ends with the model; the observation goes with it.
        std::mem::forget(subscription);
        receiver
    }

    #[gpui::test]
    async fn an_icon_read_runs_on_the_image_pool(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let rig = rig_on(BlockingPool::Core, BlockingPool::ImageDecode, cx);
        rig.gadgets.script_icon("clipboard-manager", png(64));
        let drawn = next_notification(&rig, cx);
        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        within_ten_seconds(drawn, cx).await;

        assert_eq!(
            rig.gadgets.icon_read_threads(),
            vec![Some(IMAGE_DECODE_THREAD.to_owned())]
        );
    }

    #[gpui::test]
    async fn a_queued_icon_read_falls_back_at_the_deadline_and_is_asked_for_again(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let private = PrivatePool::new(2);
        let rig = rig_on(
            BlockingPool::TestExecutor,
            BlockingPool::ImageDecodeOn(private),
            cx,
        );
        for id in ["clipboard-manager", "app-launcher", "bangs"] {
            rig.gadgets.script_icon(id, png(64));
        }
        let (gate, arrivals) = Gate::new();
        rig.gadgets.hold_icon_reads(gate.clone());
        // Deadlines real time cannot reach: the test moves the clock.
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
        });
        // Two gadgets hang both threads, the third waits in the queue.
        for id in ["clipboard-manager", "app-launcher"] {
            icon_image(&rig, id, 24, cx);
        }
        arrivals.wait(2);
        icon_image(&rig, "bangs", 24, cx);

        cx.executor().advance_clock(Duration::from_secs(3601));
        cx.run_until_parked();

        let reads = |rig: &Rig| {
            rig.gadgets
                .calls()
                .into_iter()
                .filter(|call| call.starts_with("icon_image"))
                .count()
        };
        assert_eq!(icon_image(&rig, "bangs", 24, cx), None);
        gate.open();
        private.wait_idle();
        // The pool is idle, so a queued read that
        // was not cancelled has run by now.
        assert_eq!(reads(&rig), 2, "the queued read never started");
        let before = rig.notified.get();

        cx.executor().advance_clock(Duration::from_secs(601));
        cx.run_until_parked();

        assert!(rig.notified.get() > before, "the page is told to ask again");
        let arrived = next_notification(&rig, cx);
        assert_eq!(icon_image(&rig, "bangs", 24, cx), None);
        within_ten_seconds(arrived, cx).await;
        assert_eq!(
            icon_image(&rig, "bangs", 24, cx),
            Some((24, 24)),
            "the new request found the pool free"
        );
    }

    #[gpui::test]
    async fn a_full_image_pool_is_asked_again_after_the_retry_delay(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let private = PrivatePool::new(2);
        let (hold, _held_arrivals) = Gate::new();
        let held: Vec<_> = (0..MAX_PENDING)
            .map(|_| {
                let hold = hold.clone();
                private
                    .pool()
                    .spawn(move || hold.pass())
                    .expect("the pool has room")
            })
            .collect();
        let rig = rig_on(
            BlockingPool::TestExecutor,
            BlockingPool::ImageDecodeOn(private),
            cx,
        );
        rig.gadgets.script_icon("clipboard-manager", png(64));
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
        });

        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        cx.run_until_parked();
        assert!(
            rig.gadgets
                .calls()
                .iter()
                .all(|call| !call.starts_with("icon_image")),
            "a refused read never reached the port"
        );

        hold.open();
        for job in held {
            job.await.expect("the held job ends");
        }
        cx.executor().advance_clock(Duration::from_secs(601));
        cx.run_until_parked();
        let arrived = next_notification(&rig, cx);
        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        within_ten_seconds(arrived, cx).await;
        assert_eq!(
            icon_image(&rig, "clipboard-manager", 36, cx),
            Some((36, 36))
        );
    }

    #[gpui::test]
    async fn an_undecodable_icon_is_not_asked_for_again(cx: &mut TestAppContext) {
        let rig = rig_on(BlockingPool::TestExecutor, BlockingPool::TestExecutor, cx);
        rig.gadgets
            .script_icon("clipboard-manager", b"not a picture".to_vec());
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
        });
        icon_image(&rig, "clipboard-manager", 36, cx);
        cx.run_until_parked();

        cx.executor().advance_clock(Duration::from_secs(7200));
        cx.run_until_parked();
        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        cx.run_until_parked();

        let reads = rig
            .gadgets
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("icon_image"))
            .count();
        assert_eq!(reads, 1, "a picture that cannot be decoded is read once");
    }

    #[gpui::test]
    async fn a_decode_that_started_and_did_not_end_is_not_asked_for_again(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let private = PrivatePool::new(2);
        let rig = rig_on(
            BlockingPool::TestExecutor,
            BlockingPool::ImageDecodeOn(private),
            cx,
        );
        rig.gadgets.script_icon("clipboard-manager", png(64));
        let (gate, arrivals) = Gate::new();
        rig.gadgets.hold_icon_reads(gate.clone());
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
        });
        icon_image(&rig, "clipboard-manager", 36, cx);
        arrivals.wait(1);

        cx.executor().advance_clock(Duration::from_secs(3601));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(601));
        cx.run_until_parked();
        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        gate.open();
        // No job is left in the pool: a queued one that was not cancelled has run.
        private.wait_idle();

        let reads = rig
            .gadgets
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("icon_image"))
            .count();
        assert_eq!(
            reads, 1,
            "a picture that hangs its decoder is submitted once"
        );
    }

    #[gpui::test]
    async fn a_panicked_icon_read_is_not_asked_for_again(cx: &mut TestAppContext) {
        let rig = rig_on(BlockingPool::TestExecutor, BlockingPool::Core, cx);
        cx.executor().allow_parking();
        rig.gadgets.script_icon("clipboard-manager", png(64));
        rig.gadgets.panic_on_icon_reads();
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
        });
        let failed = next_notification(&rig, cx);
        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        within_ten_seconds(failed, cx).await;

        cx.executor().advance_clock(Duration::from_secs(7200));
        cx.run_until_parked();
        assert_eq!(icon_image(&rig, "clipboard-manager", 36, cx), None);
        cx.run_until_parked();

        let reads = rig
            .gadgets
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("icon_image"))
            .count();
        assert_eq!(reads, 1, "a read that panics is not repeated");
    }

    #[gpui::test]
    async fn two_sizes_of_one_icon_are_not_submitted_together_and_a_hang_marks_all_sizes(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let private = PrivatePool::new(2);
        let rig = rig_on(
            BlockingPool::TestExecutor,
            BlockingPool::ImageDecodeOn(private),
            cx,
        );
        rig.gadgets.script_icon("clipboard-manager", png(64));
        let (gate, arrivals) = Gate::new();
        rig.gadgets.hold_icon_reads(gate.clone());
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
        });

        icon_image(&rig, "clipboard-manager", 16, cx);
        icon_image(&rig, "clipboard-manager", 20, cx);

        assert_eq!(
            private.pool().pending(),
            1,
            "the same bytes were submitted at two sizes"
        );
        arrivals.wait(1);
        cx.executor().advance_clock(Duration::from_secs(3601));
        cx.run_until_parked();
        assert_eq!(icon_image(&rig, "clipboard-manager", 20, cx), None);
        assert_eq!(
            private.pool().pending(),
            1,
            "a hanging icon was submitted again at another size"
        );
        gate.open();
        private.wait_idle();
        let reads = rig
            .gadgets
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("icon_image"))
            .count();
        assert_eq!(reads, 1);
    }

    /// The pool's only turn is held by one gadget's hung decode and
    /// another gadget's icon waits for it. The hung icon's deadline passes
    /// first; its waiter has the pool judge its jobs, and the waiting icon
    /// gets the turn.
    #[gpui::test]
    async fn an_icon_queued_behind_a_hung_decode_loads_once_the_hung_ones_deadline_passed(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (private, clock) = PrivatePool::on_manual_clock(1);
        let rig = rig_on(
            BlockingPool::TestExecutor,
            BlockingPool::ImageDecodeOn(private),
            cx,
        );
        for id in ["clipboard-manager", "app-launcher"] {
            rig.gadgets.script_icon(id, png(64));
        }
        let (hang, hung_arrivals) = Gate::new();
        rig.gadgets
            .hold_icon_reads_of("clipboard-manager", hang.clone());
        let (waiting, waiting_arrivals) = Gate::new();
        rig.gadgets
            .hold_icon_reads_of("app-launcher", waiting.clone());
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(10), Duration::from_secs(600));
        });
        icon_image(&rig, "clipboard-manager", 24, cx);
        hung_arrivals.wait(1);
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
        });
        icon_image(&rig, "app-launcher", 24, cx);

        clock.advance(HUNG_AFTER + Duration::from_secs(1));
        cx.executor().advance_clock(Duration::from_secs(11));
        cx.run_until_parked();

        waiting_arrivals.wait_within(1, HANDOVER_LIMIT);
        let drawn = next_notification(&rig, cx);
        waiting.open();
        within_ten_seconds(drawn, cx).await;
        assert_eq!(icon_image(&rig, "app-launcher", 24, cx), Some((24, 24)));
        hang.open();
        private.wait_idle();
    }

    /// An icon that waited in the queue until its deadline has the pool
    /// judge its jobs: the hung decode that held the only turn gives it to
    /// the next queued job.
    #[gpui::test]
    async fn an_icon_that_waited_past_its_deadline_hands_on_the_turn_of_a_hung_decode(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (private, clock) = PrivatePool::on_manual_clock(1);
        let rig = rig_on(
            BlockingPool::TestExecutor,
            BlockingPool::ImageDecodeOn(private),
            cx,
        );
        for id in ["clipboard-manager", "app-launcher"] {
            rig.gadgets.script_icon(id, png(64));
        }
        let (hang, hung_arrivals) = Gate::new();
        rig.gadgets
            .hold_icon_reads_of("clipboard-manager", hang.clone());
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
        });
        icon_image(&rig, "clipboard-manager", 24, cx);
        hung_arrivals.wait(1);
        let (next, next_arrivals) = Gate::new();
        next.open();
        let queued = private
            .pool()
            .spawn_for(DecodeSource::Website("c.example".to_owned()), move || {
                next.pass();
            })
            .expect("the pool has room");
        rig.model.update(cx, |model, _| {
            model.set_icon_timing(Duration::from_secs(10), Duration::from_secs(600));
        });
        icon_image(&rig, "app-launcher", 24, cx);

        clock.advance(HUNG_AFTER + Duration::from_secs(1));
        cx.executor().advance_clock(Duration::from_secs(11));
        cx.run_until_parked();

        next_arrivals.wait_within(1, HANDOVER_LIMIT);
        hang.open();
        queued.await.expect("the queued job ends");
        private.wait_idle();
    }
}
