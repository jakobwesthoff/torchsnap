// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `UpdateModel`: the phase of the update, and the actions on it, over
//! `UpdatePort`.
//!
//! The state machine behind the port owns the phase. The model mirrors it
//! for the update window and the tray, and starts the port's blocking
//! calls on a pool. A change of phase always arrives through the port's
//! stream, whoever caused it, so the model sets no phase itself.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context, Entity, EventEmitter, Task};
use serde_json::Value;
use torchsnap_core::updates::state::{
    AUTOMATIC_CHECKS_KEY, InstallOutcome, Phase, Trigger, UpdateEvent, automatic_checks_enabled,
    tray_text,
};

use crate::bridge::call::BlockingPool;
use crate::bridge::pump;
use crate::models::settings::SettingsModel;
use crate::ports::update::UpdatePort;

/// What the model asks of the app beyond its own state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateModelEvent {
    /// The update window should open or come to the front.
    ShowWindow,
    /// The new bundle is in place and the relaunch is arranged: the app
    /// quits now.
    Installed,
}

pub struct UpdateModel {
    port: Arc<dyn UpdatePort>,
    settings: Entity<SettingsModel>,
    phase: Phase,
    /// The version of the offer the window shows or last showed, which
    /// "Install", "Try Again" and "Skip" name when they reach the machine.
    /// A failed install step keeps it for the retry; any other phase
    /// without an offer clears it.
    offered: Option<String>,
    pool: BlockingPool,
    _pump: Task<()>,
}

impl EventEmitter<UpdateModelEvent> for UpdateModel {}

impl UpdateModel {
    pub fn new(
        port: Arc<dyn UpdatePort>,
        settings: Entity<SettingsModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_pool(port, settings, BlockingPool::Core, cx)
    }

    /// A model whose blocking calls run on `pool`; tests pass the test
    /// executor.
    pub fn with_pool(
        port: Arc<dyn UpdatePort>,
        settings: Entity<SettingsModel>,
        pool: BlockingPool,
        cx: &mut Context<Self>,
    ) -> Self {
        // Subscribing first is what keeps a change that lands during the
        // first read: it waits on the stream and wins over the read.
        let _pump = pump::pump(port.changes(), cx.weak_entity(), cx, Self::apply);
        let phase = port.phase();
        Self {
            offered: offered_version(&phase, None),
            phase,
            port,
            settings,
            pool,
            _pump,
        }
    }

    fn apply(&mut self, event: UpdateEvent, cx: &mut Context<Self>) {
        match event {
            UpdateEvent::PhaseChanged(phase) => {
                if phase != self.phase {
                    self.offered = offered_version(&phase, self.offered.take());
                    self.phase = phase;
                    cx.notify();
                }
            }
            UpdateEvent::ShowWindow => cx.emit(UpdateModelEvent::ShowWindow),
        }
    }

    // =========================================================
    // Reading
    // =========================================================

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The tray item's text: "Update to X..." while an update waits.
    pub fn tray_text(&self) -> String {
        tray_text(&self.phase)
    }

    /// Whether the user agreed to automatic checks.
    pub fn automatic_checks(&self, cx: &App) -> bool {
        automatic_checks_enabled(self.settings.read(cx).get_raw(AUTOMATIC_CHECKS_KEY))
    }

    // =========================================================
    // Actions
    // =========================================================

    /// Starts a manual check and asks for the window. While a check runs
    /// or an update waits, only the window comes up.
    pub fn check_now(&mut self, cx: &mut Context<Self>) {
        let port = self.port.clone();
        self.run_blocking("check", move || port.check(Trigger::Manual), cx);
    }

    /// Downloads and installs the offered update, then asks the app to
    /// quit. The machine gets the version the window shows, so an offer
    /// that replaced it unseen is not installed. Without an offer in view
    /// there is nothing to install, except the retry of a failed install
    /// step, which the window shows without a version.
    pub fn install(&mut self, cx: &mut Context<Self>) {
        let retry = matches!(&self.phase, Phase::Failed { step, .. } if step.retries_install());
        if self.offered.is_none() && !retry {
            return;
        }
        let version = self.offered.clone();
        let port = self.port.clone();
        let job = self.pool.run(cx, move || port.install(version.as_deref()));
        cx.spawn(async move |this, cx| match job.await {
            Ok(InstallOutcome::Installed) => {
                torchsnap_ui::released::ignore_released(
                    this.update(cx, |_, cx| cx.emit(UpdateModelEvent::Installed)),
                );
            }
            // The machine put the reason into the phase.
            Ok(InstallOutcome::Failed | InstallOutcome::NothingToInstall) => {}
            Err(error) => log::error!("the update install did not finish: {error}"),
        })
        .detach();
    }

    /// Never offers the shown version again in automatic checks.
    pub fn skip_version(&mut self, cx: &mut Context<Self>) {
        let Phase::Available(available) = &self.phase else {
            return;
        };
        let version = available.version.clone();
        let port = self.port.clone();
        self.run_blocking("skip", move || port.skip(&version), cx);
    }

    /// The update window was closed, by any of its controls.
    pub fn window_closed(&mut self) {
        self.port.window_closed();
    }

    /// Writes the user's answer about automatic checks.
    pub fn set_automatic_checks(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.set_raw(AUTOMATIC_CHECKS_KEY, Value::Bool(enabled), cx);
        });
        cx.notify();
    }

    /// Runs an automatic check when the user agreed to them and one is
    /// due.
    pub fn check_if_due(&mut self, interval: Duration, cx: &mut Context<Self>) {
        let port = self.port.clone();
        self.run_blocking("check_if_due", move || port.check_if_due(interval), cx);
    }

    /// Runs a blocking port call on the pool. Its effect comes back as
    /// phase changes, so only a job that did not finish is logged.
    fn run_blocking(
        &self,
        what: &'static str,
        job: impl FnOnce() + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let task = self.pool.run(cx, job);
        cx.spawn(async move |_, _| {
            if let Err(error) = task.await {
                log::error!("the update {what} did not finish: {error}");
            }
        })
        .detach();
    }
}

/// The version of the offer `phase` shows. A failed install step keeps
/// `previous`, as the retry runs for the same offer.
fn offered_version(phase: &Phase, previous: Option<String>) -> Option<String> {
    match phase {
        Phase::Available(available) => Some(available.version.clone()),
        Phase::Downloading { version, .. } | Phase::Installing { version } => Some(version.clone()),
        Phase::Failed { step, .. } if step.retries_install() => previous,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{AppContext as _, Subscription, TestAppContext};
    use serde_json::json;
    use torchsnap_core::error::SharedError;
    use torchsnap_core::updates::state::{Available, FailedStep};

    use super::*;
    use crate::test_support::settings::{FakeSettings, settings_model};
    use crate::test_support::update::FakeUpdate;

    fn available(version: &str) -> Phase {
        Phase::Available(Available {
            installed: "0.16.0".into(),
            version: version.into(),
            releases: vec![],
            pending_gadget_changes: 0,
            location_problem: None,
            download_url: "https://example.invalid/Torchsnap.dmg".into(),
        })
    }

    struct Rig {
        model: Entity<UpdateModel>,
        fake: Arc<FakeUpdate>,
        settings: Arc<FakeSettings>,
        notified: Rc<RefCell<usize>>,
        events: Rc<RefCell<Vec<UpdateModelEvent>>>,
        _subscriptions: Vec<Subscription>,
    }

    fn rig(phase: Phase, cx: &mut TestAppContext) -> Rig {
        let fake = FakeUpdate::new(phase);
        let settings = FakeSettings::new([]);
        let notified = Rc::new(RefCell::new(0));
        let events = Rc::new(RefCell::new(Vec::new()));
        let port: Arc<dyn UpdatePort> = fake.clone();
        let fake_settings = settings.clone();
        let (model, subscriptions) = cx.update(|cx| {
            let settings_model = settings_model(fake_settings, cx);
            let model = cx.new(|cx| {
                UpdateModel::with_pool(port, settings_model, BlockingPool::TestExecutor, cx)
            });
            let counter = notified.clone();
            let sink = events.clone();
            let subscriptions = vec![
                cx.observe(&model, move |_, _| *counter.borrow_mut() += 1),
                cx.subscribe(&model, move |_, event, _| sink.borrow_mut().push(*event)),
            ];
            (model, subscriptions)
        });
        Rig {
            model,
            fake,
            settings,
            notified,
            events,
            _subscriptions: subscriptions,
        }
    }

    impl Rig {
        fn phase(&self, cx: &mut TestAppContext) -> Phase {
            self.model.read_with(cx, |model, _| model.phase().clone())
        }

        fn act(
            &self,
            cx: &mut TestAppContext,
            action: impl FnOnce(&mut UpdateModel, &mut Context<UpdateModel>),
        ) {
            self.model.update(cx, action);
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn the_first_read_shows_the_phase_of_the_port(cx: &mut TestAppContext) {
        let rig = rig(available("0.17.0"), cx);
        assert_eq!(rig.phase(cx), available("0.17.0"));
    }

    #[gpui::test]
    fn an_announced_phase_replaces_the_phase_and_notifies(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        rig.fake.announce_phase(Phase::Checking);
        cx.run_until_parked();
        assert_eq!(rig.phase(cx), Phase::Checking);
        assert_eq!(*rig.notified.borrow(), 1);
    }

    #[gpui::test]
    fn an_announcement_without_a_difference_does_not_notify(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        rig.fake.announce_phase(Phase::Idle);
        cx.run_until_parked();
        assert_eq!(*rig.notified.borrow(), 0);
    }

    #[gpui::test]
    fn a_lag_reads_the_phase_again(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        rig.fake.set_phase_silently(Phase::Checking);
        assert_eq!(rig.phase(cx), Phase::Idle);
        rig.fake.lag();
        cx.run_until_parked();
        assert_eq!(rig.phase(cx), Phase::Checking);
    }

    #[gpui::test]
    fn a_window_request_is_forwarded_once(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        rig.fake.announce_show_window();
        cx.run_until_parked();
        assert_eq!(*rig.events.borrow(), [UpdateModelEvent::ShowWindow]);
    }

    #[gpui::test]
    fn the_tray_text_follows_the_phase(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        let text = |cx: &mut TestAppContext| rig.model.read_with(cx, |model, _| model.tray_text());
        assert_eq!(text(cx), "Check for Updates...");
        rig.fake.announce_phase(available("0.17.0"));
        cx.run_until_parked();
        assert_eq!(text(cx), "Update to 0.17.0...");
    }

    #[gpui::test]
    fn check_now_runs_a_manual_check_on_the_pool(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        rig.act(cx, |model, cx| model.check_now(cx));
        assert_eq!(rig.fake.calls(), ["check Manual"]);
    }

    #[gpui::test]
    fn a_finished_install_asks_the_app_to_quit(cx: &mut TestAppContext) {
        let rig = rig(available("0.17.0"), cx);
        rig.fake.set_install_outcome(InstallOutcome::Installed);
        rig.act(cx, |model, cx| model.install(cx));
        assert_eq!(rig.fake.calls(), ["install"]);
        assert_eq!(rig.fake.versions(), [Some("0.17.0".to_owned())]);
        assert_eq!(*rig.events.borrow(), [UpdateModelEvent::Installed]);
    }

    #[gpui::test]
    fn the_install_names_the_version_the_window_shows(cx: &mut TestAppContext) {
        let rig = rig(available("0.17.0"), cx);
        rig.act(cx, |model, cx| model.install(cx));
        rig.fake.announce_phase(available("0.18.0"));
        cx.run_until_parked();
        rig.act(cx, |model, cx| model.install(cx));
        assert_eq!(
            rig.fake.versions(),
            [Some("0.17.0".to_owned()), Some("0.18.0".to_owned())]
        );
    }

    #[gpui::test]
    fn a_retry_after_a_failed_download_names_the_offer_it_failed_for(cx: &mut TestAppContext) {
        let rig = rig(available("0.17.0"), cx);
        rig.fake.announce_phase(Phase::Downloading {
            version: "0.17.0".into(),
            downloaded: 0,
            total: None,
        });
        rig.fake.announce_phase(Phase::Failed {
            step: FailedStep::Download,
            error: SharedError::from(anyhow::anyhow!("dns")),
        });
        cx.run_until_parked();
        rig.act(cx, |model, cx| model.install(cx));
        assert_eq!(rig.fake.versions(), [Some("0.17.0".to_owned())]);
    }

    #[gpui::test]
    fn a_retry_whose_offer_the_model_never_saw_installs_without_a_version(cx: &mut TestAppContext) {
        let rig = rig(
            Phase::Failed {
                step: FailedStep::Download,
                error: SharedError::from(anyhow::anyhow!("dns")),
            },
            cx,
        );
        rig.act(cx, |model, cx| model.install(cx));
        assert_eq!(rig.fake.versions(), [None]);
    }

    #[gpui::test]
    fn without_an_offer_in_view_nothing_is_installed_or_skipped(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        rig.act(cx, |model, cx| model.install(cx));
        rig.act(cx, |model, cx| model.skip_version(cx));
        rig.fake.announce_phase(Phase::Failed {
            step: FailedStep::Check,
            error: SharedError::from(anyhow::anyhow!("offline")),
        });
        cx.run_until_parked();
        rig.act(cx, |model, cx| model.install(cx));
        assert!(rig.fake.calls().is_empty(), "{:?}", rig.fake.calls());
    }

    #[gpui::test]
    fn a_failed_install_and_a_missing_offer_do_not_quit(cx: &mut TestAppContext) {
        let rig = rig(available("0.17.0"), cx);
        rig.fake.set_install_outcome(InstallOutcome::Failed);
        rig.act(cx, |model, cx| model.install(cx));
        rig.fake
            .set_install_outcome(InstallOutcome::NothingToInstall);
        rig.act(cx, |model, cx| model.install(cx));
        assert_eq!(rig.fake.calls(), ["install", "install"]);
        assert!(rig.events.borrow().is_empty());
    }

    #[gpui::test]
    fn skipping_and_closing_reach_the_port(cx: &mut TestAppContext) {
        let rig = rig(available("0.17.0"), cx);
        rig.act(cx, |model, cx| model.skip_version(cx));
        rig.act(cx, |model, _| model.window_closed());
        assert_eq!(rig.fake.calls(), ["skip", "window_closed"]);
        assert_eq!(rig.fake.versions(), [Some("0.17.0".to_owned())]);
    }

    #[gpui::test]
    fn the_due_check_goes_to_the_port_with_its_interval(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        rig.act(cx, |model, cx| {
            model.check_if_due(Duration::from_secs(86_400), cx);
        });
        assert_eq!(rig.fake.calls(), ["check_if_due 86400"]);
    }

    #[gpui::test]
    fn automatic_checks_need_an_explicit_true(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        let enabled = |cx: &mut TestAppContext| {
            let model = rig.model.clone();
            cx.update(|cx| model.read(cx).automatic_checks(cx))
        };
        assert!(!enabled(cx), "unset means the user has not agreed");

        rig.act(cx, |model, cx| model.set_automatic_checks(true, cx));
        assert!(enabled(cx));
        rig.act(cx, |model, cx| model.set_automatic_checks(false, cx));
        assert!(!enabled(cx));
    }

    #[gpui::test]
    fn the_answer_about_automatic_checks_is_stored_under_its_key(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        rig.act(cx, |model, cx| model.set_automatic_checks(true, cx));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(
            rig.settings.stored("updates.automaticChecks"),
            Some(json!(true))
        );
    }

    #[gpui::test]
    fn dropping_the_model_ends_the_subscription(cx: &mut TestAppContext) {
        let rig = rig(Phase::Idle, cx);
        assert_eq!(rig.fake.listening(), 1);
        let Rig { fake, model, .. } = rig;
        drop(model);
        cx.run_until_parked();
        fake.announce_phase(Phase::Checking);
        cx.run_until_parked();
        assert_eq!(fake.listening(), 0);
    }
}
