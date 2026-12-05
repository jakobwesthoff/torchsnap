// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{AppContext as _, Subscription, TestAppContext};
use serde_json::json;
use torchsnap_core::error::SharedError;
use torchsnap_updates::release_notes::ReleaseNotes;
use torchsnap_updates::state::{Available, FailedStep};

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
            UpdateModel::with_pool(port, settings_model, BlockingPool::TEST_EXECUTOR, cx)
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
        rig.settings.stored("updates.automatic_checks"),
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

// =========================================================
// Notes
// =========================================================

fn offer_of(version: &str, releases: &[(&str, Option<&str>, &str)]) -> Phase {
    Phase::Available(Available {
        installed: "0.16.0".into(),
        version: version.into(),
        releases: releases
            .iter()
            .map(|(version, date, notes)| ReleaseNotes {
                version: (*version).into(),
                date: date.map(Into::into),
                notes: (*notes).into(),
            })
            .collect(),
        pending_gadget_changes: 0,
        location_problem: None,
        download_url: "https://example.invalid/Torchsnap.dmg".into(),
    })
}

fn headings(rig: &Rig, cx: &mut TestAppContext) -> Vec<String> {
    rig.model.read_with(cx, |model, _| {
        model.notes().iter().map(|s| s.heading.clone()).collect()
    })
}

fn notes_text(rig: &Rig, cx: &mut TestAppContext) -> String {
    rig.model
        .read_with(cx, |model, _| model.notes_text().to_owned())
}

#[gpui::test]
fn the_notes_of_an_offer_are_parsed_per_release_with_their_dates(cx: &mut TestAppContext) {
    let rig = rig(
        offer_of(
            "0.18.0",
            &[
                ("0.18.0", Some("2026-12-01"), "- Added a thing."),
                ("0.17.0", None, "### Fixed\n\n- A fix."),
            ],
        ),
        cx,
    );
    assert_eq!(headings(&rig, cx), ["0.18.0 (2026-12-01)", "0.17.0"]);
    let documents = rig.model.read_with(cx, |model, _| {
        model
            .notes()
            .iter()
            .map(|section| (*section.document).clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(documents[0], torchsnap_markdown::parse("- Added a thing."));
    assert_eq!(
        documents[1],
        torchsnap_markdown::parse("### Fixed\n\n- A fix.")
    );
}

#[gpui::test]
fn the_notes_text_joins_every_release_under_its_version(cx: &mut TestAppContext) {
    let rig = rig(
        offer_of(
            "0.18.0",
            &[
                ("0.18.0", Some("2026-12-01"), "- New."),
                ("0.17.0", None, "- Old."),
            ],
        ),
        cx,
    );
    assert_eq!(
        notes_text(&rig, cx),
        "## 0.18.0\n\n- New.\n\n## 0.17.0\n\n- Old."
    );
}

#[gpui::test]
fn an_announced_offer_replaces_the_notes_and_leaving_it_drops_them(cx: &mut TestAppContext) {
    let rig = rig(offer_of("0.18.0", &[("0.18.0", None, "- One.")]), cx);
    rig.fake
        .announce_phase(offer_of("0.19.0", &[("0.19.0", None, "- Two.")]));
    cx.run_until_parked();
    assert_eq!(headings(&rig, cx), ["0.19.0"]);
    assert_eq!(notes_text(&rig, cx), "## 0.19.0\n\n- Two.");

    rig.fake.announce_phase(Phase::Checking);
    cx.run_until_parked();
    assert!(headings(&rig, cx).is_empty());
    assert_eq!(notes_text(&rig, cx), "");
}

#[gpui::test]
fn the_notes_are_parsed_once_while_the_same_version_stays_on_offer(cx: &mut TestAppContext) {
    let rig = rig(offer_of("0.18.0", &[("0.18.0", None, "- One.")]), cx);
    let first = rig
        .model
        .read_with(cx, |model, _| model.notes()[0].document.clone());
    // Another detail of the same offer changes, the notes do not.
    let Phase::Available(mut same) = offer_of("0.18.0", &[("0.18.0", None, "- One.")]) else {
        unreachable!("offer_of builds an offer");
    };
    same.pending_gadget_changes = 3;
    rig.fake.announce_phase(Phase::Available(same));
    cx.run_until_parked();
    let second = rig
        .model
        .read_with(cx, |model, _| model.notes()[0].document.clone());
    assert!(Arc::ptr_eq(&first, &second));
}

fn failed_in(step: FailedStep) -> Phase {
    Phase::Failed {
        step,
        error: SharedError::from(anyhow::anyhow!("dns")),
    }
}

#[gpui::test]
fn the_notes_stay_while_the_offer_downloads_installs_or_fails_to_install(cx: &mut TestAppContext) {
    let rig = rig(offer_of("0.18.0", &[("0.18.0", None, "- One.")]), cx);
    let parsed = rig
        .model
        .read_with(cx, |model, _| model.notes()[0].document.clone());
    let later = [
        Phase::Downloading {
            version: "0.18.0".into(),
            downloaded: 1,
            total: Some(2),
        },
        failed_in(FailedStep::Download),
        Phase::Downloading {
            version: "0.18.0".into(),
            downloaded: 0,
            total: None,
        },
        Phase::Installing {
            version: "0.18.0".into(),
        },
    ];
    for phase in later {
        rig.fake.announce_phase(phase.clone());
        cx.run_until_parked();
        assert_eq!(headings(&rig, cx), ["0.18.0"], "{phase:?}");
        assert_eq!(notes_text(&rig, cx), "## 0.18.0\n\n- One.", "{phase:?}");
        let kept = rig
            .model
            .read_with(cx, |model, _| model.notes()[0].document.clone());
        assert!(Arc::ptr_eq(&parsed, &kept), "parsed once: {phase:?}");
    }
}

#[gpui::test]
fn the_notes_go_when_the_failure_does_not_belong_to_the_offer(cx: &mut TestAppContext) {
    let rig = rig(offer_of("0.18.0", &[("0.18.0", None, "- One.")]), cx);
    rig.fake.announce_phase(Phase::Downloading {
        version: "0.18.0".into(),
        downloaded: 0,
        total: None,
    });
    rig.fake.announce_phase(failed_in(FailedStep::Check));
    cx.run_until_parked();
    assert!(headings(&rig, cx).is_empty());
    assert_eq!(notes_text(&rig, cx), "");
}

#[gpui::test]
fn a_download_of_another_version_than_the_notes_shows_none(cx: &mut TestAppContext) {
    let rig = rig(offer_of("0.18.0", &[("0.18.0", None, "- One.")]), cx);
    rig.fake.announce_phase(Phase::Downloading {
        version: "0.19.0".into(),
        downloaded: 0,
        total: None,
    });
    cx.run_until_parked();
    assert!(headings(&rig, cx).is_empty());
}
