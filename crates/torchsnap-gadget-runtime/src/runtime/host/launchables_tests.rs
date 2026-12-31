// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use super::super::test_support::{
    assert_needs_a_recent_user_action, edit_caps, failures, stamp_aged, state_with_console,
};
use super::*;
use crate::published_catalog::PublishedCatalog;
use crate::runtime::clock::FakeClock;
use crate::runtime::requests::{Completion, RequestAccess, RequestOwner, RequestTable};
use torchsnap_base::console::Collector;
use torchsnap_gadget_services::caps::LaunchablesCap;
use torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink;
use torchsnap_gadget_services::host_api::host::OpenLimit;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;

struct Harness {
    state: GadgetState,
    host: Arc<RecordingHost>,
    collector: Collector,
    completions: mpsc::Receiver<Completion>,
}

/// A gadget granted `kinds` in a call that may start requests and follows
/// no user action, such as a timer's.
fn harness(kinds: &[LaunchableKind]) -> Harness {
    let collector = Collector::new(true);
    let host = Arc::new(RecordingHost::default());
    let (completed, completions) = mpsc::channel();
    let mut state = state_with_console(&collector);
    state.call_stamp = None;
    state.request_access = RequestAccess {
        start: true,
        take: true,
        cancel: true,
    };
    state.current_owner = Some(RequestOwner::Gadget);
    state.requests = Some(Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        FakeClock::new(),
        move |completion| {
            torchsnap_base::best_effort::discard(completed.send(completion), "the test is over");
        },
    )));
    edit_caps(&mut state, |caps| {
        caps.launchables = Some(Arc::new(LaunchablesCap::new(
            host.clone(),
            kinds.iter().copied().collect(),
        )));
    });
    Harness {
        state,
        host,
        collector,
        completions,
    }
}

/// [`harness`] with both kinds, in a call that follows a user action.
fn after_a_user_action() -> Harness {
    let mut harness = harness(&[LaunchableKind::Application, LaunchableKind::SettingsPane]);
    harness.state.call_stamp = Some(stamp_aged(Duration::ZERO));
    harness
}

impl Harness {
    fn completion(&self) -> Completion {
        self.completions
            .recv_timeout(Duration::from_secs(10))
            .expect("a completion should arrive")
    }

    fn open(&mut self) -> wasmtime::Result<Result<(), LaunchablesError>> {
        Host::open(&mut self.state, GuestKind::Application, "abc".into())
    }

    /// The limit the host was given with the only open that reached it.
    fn only_limit(&self) -> OpenLimit {
        let limits = self.host.launchable_limits.lock().expect("not poisoned");
        assert_eq!(limits.len(), 1, "one open");
        limits[0].clone()
    }
}

#[test]
fn a_list_needs_no_user_action_and_lends_no_stamp() {
    for stamp in [None, Some(stamp_aged(Duration::ZERO))] {
        let mut harness = harness(&[LaunchableKind::Application]);
        harness.state.call_stamp = stamp;
        harness
            .host
            .launchables
            .lock()
            .expect("not poisoned")
            .push(HostLaunchable {
                id: "id".into(),
                name: "Notes".into(),
                keywords: vec!["text".into()],
                path: Some("/notes".into()),
                icon: "reference".into(),
            });

        let id = Host::start_list(&mut harness.state, GuestKind::Application).expect("starts");

        let completion = harness.completion();
        assert_eq!(completion.id, id);
        assert!(completion.stamp.is_none());
        let found = Host::take_list(&mut harness.state, id)
            .expect("an outcome")
            .expect("the host lists");
        let [found] = found.as_slice() else {
            panic!("one launchable, got {found:?}");
        };
        assert_eq!(found.id, "id");
        assert_eq!(found.name, "Notes");
        assert_eq!(found.keywords, ["text"]);
        assert_eq!(found.path.as_deref(), Some("/notes"));
        assert_eq!(found.icon.reference, "reference");
        assert!(Host::take_list(&mut harness.state, id).is_none());
    }
}

#[test]
fn a_list_of_a_kind_without_its_grant_is_denied_and_recorded() {
    let mut harness = harness(&[LaunchableKind::SettingsPane]);

    let error = Host::start_list(&mut harness.state, GuestKind::Application).expect_err("denied");

    assert!(
        matches!(&error, StartError::Denied(why) if why == "application not granted"),
        "{error:?}"
    );
    assert!(harness.host.calls().is_empty());
    assert_eq!(failures(&harness.collector, TARGET).len(), 1);
}

#[test]
fn a_second_list_of_a_running_one_is_busy() {
    let mut harness = harness(&[LaunchableKind::Application]);
    harness.host.hold_launchables.store(true, Ordering::SeqCst);
    Host::start_list(&mut harness.state, GuestKind::Application).expect("starts");

    let error = Host::start_list(&mut harness.state, GuestKind::Application).expect_err("running");

    assert!(matches!(&error, StartError::Busy(_)), "{error:?}");
}

#[test]
fn a_failed_list_reaches_the_gadget_in_the_hosts_words_and_is_recorded() {
    let mut harness = harness(&[LaunchableKind::Application]);
    *harness.host.launchables_error.lock().expect("not poisoned") = Some("no folders".to_owned());

    let id = Host::start_list(&mut harness.state, GuestKind::Application).expect("starts");
    harness.completion();

    let outcome = Host::take_list(&mut harness.state, id).expect("an outcome");
    assert!(
        matches!(&outcome, Err(LaunchablesError::Other(why)) if why == "no folders"),
        "{outcome:?}"
    );
    assert!(
        failures(&harness.collector, TARGET)
            .iter()
            .any(|record| record.message == "listing the application kind failed: no folders")
    );
}

#[test]
fn a_call_that_starts_no_requests_cannot_list() {
    let mut harness = harness(&[LaunchableKind::Application]);
    harness.state.request_access = RequestAccess::NONE;

    assert!(matches!(
        Host::start_list(&mut harness.state, GuestKind::Application),
        Err(StartError::NotInCall)
    ));
    assert!(harness.host.calls().is_empty());
}

#[test]
fn an_open_without_a_recent_user_action_is_denied_and_opens_nothing() {
    let Harness { state, host, .. } = after_a_user_action();

    assert_needs_a_recent_user_action(state, |state| {
        match Host::open(state, GuestKind::Application, "abc".into()).expect("the call goes on") {
            Ok(()) => false,
            Err(LaunchablesError::Denied(why)) if why == "needs a user action" => true,
            Err(error) => panic!("{error:?}"),
        }
    });

    assert_eq!(
        host.calls().len(),
        2,
        "only the two opens that passed reach the host"
    );
}

#[test]
fn an_open_of_a_kind_without_its_grant_is_denied_and_opens_nothing() {
    let mut harness = harness(&[LaunchableKind::SettingsPane]);
    harness.state.call_stamp = Some(stamp_aged(Duration::ZERO));

    let error = harness
        .open()
        .expect("the call goes on")
        .expect_err("denied");

    assert!(
        matches!(&error, LaunchablesError::Denied(why) if why == "application not granted"),
        "{error:?}"
    );
    assert!(harness.host.calls().is_empty());
    assert_eq!(failures(&harness.collector, TARGET).len(), 1);
}

#[test]
fn a_failed_open_reaches_the_gadget_in_the_hosts_words() {
    let mut harness = after_a_user_action();
    *harness.host.launchables_error.lock().expect("not poisoned") = Some("unknown id".to_owned());

    let error = harness
        .open()
        .expect("the call goes on")
        .expect_err("refused");

    assert!(
        matches!(&error, LaunchablesError::Other(why) if why == "unknown id"),
        "{error:?}"
    );
}

#[test]
fn an_open_waits_until_the_deadline_of_its_call() {
    let mut harness = after_a_user_action();
    let started = Instant::now();
    harness.state.budget.start(started, Duration::from_secs(10));

    harness.open().expect("the call goes on").expect("opens");

    assert_eq!(
        harness.only_limit().deadline,
        Some(started + Duration::from_secs(10))
    );
}

#[test]
fn an_open_is_cancelled_by_the_abort_flag_of_its_call() {
    let mut harness = after_a_user_action();
    harness
        .state
        .budget
        .start(Instant::now(), Duration::from_secs(10));
    let _abort = harness.state.budget.abort_handle();

    harness.open().expect("the call goes on").expect("opens");

    let cancel = harness
        .only_limit()
        .cancel
        .expect("the open can be cancelled");
    let flag = harness
        .state
        .budget
        .abort_flag()
        .expect("the call can be aborted");
    assert!(Arc::ptr_eq(&cancel, &flag));
}

#[test]
fn a_failed_open_of_a_call_that_is_cut_or_out_of_time_stops_the_call() {
    let cut = |harness: &mut Harness| {
        harness
            .state
            .budget
            .start(Instant::now(), Duration::from_secs(10));
        harness.state.budget.abort_handle().set();
    };
    let out_of_time = |harness: &mut Harness| {
        harness.state.budget.start(Instant::now(), Duration::ZERO);
    };
    let stops: [&dyn Fn(&mut Harness); 2] = [&cut, &out_of_time];

    for stop in stops {
        let mut harness = after_a_user_action();
        *harness.host.launchables_error.lock().expect("not poisoned") = Some("stopped".to_owned());
        stop(&mut harness);

        let error = harness.open().expect_err("the call stops");

        assert_eq!(
            error.downcast_ref::<wasmtime::Trap>(),
            Some(&wasmtime::Trap::Interrupt)
        );
    }
}

#[test]
fn a_drawn_icon_announces_the_published_catalog() {
    let mut harness = harness(&[LaunchableKind::Application]);
    let catalog = Arc::new(PublishedCatalog::new(
        harness.collector.log().for_gadget("launchables"),
    ));
    let heard = Arc::new(Heard::default());
    catalog.set_sink(Arc::clone(&heard) as Arc<dyn GadgetEffectSink>);
    harness.state.published = Some(catalog);
    harness
        .state
        .start_list(GuestKind::Application)
        .expect("granted");
    harness.completion();
    assert_eq!(heard.0.load(Ordering::SeqCst), 0);

    let drawn = harness.host.icon_drawn.lock().expect("not poisoned");
    drawn[0]();
    drawn[0]();

    assert_eq!(heard.0.load(Ordering::SeqCst), 2);
}

/// Counts how often it hears that a catalog changed.
#[derive(Default)]
struct Heard(AtomicU64);

impl GadgetEffectSink for Heard {
    fn apply(
        &self,
        _: &torchsnap_gadget_manifest::GadgetId,
        _: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
        _: Vec<torchsnap_gadget_ui::Effect>,
    ) {
    }

    fn catalog_changed(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
