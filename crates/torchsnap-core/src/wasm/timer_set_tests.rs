// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::wasm::bindings::torchsnap::gadget::ui_types::{Extension, Timer};

type Job = (Duration, Box<dyn FnOnce() + Send>);

#[derive(Default)]
struct ManualTimers {
    jobs: Mutex<Vec<Job>>,
    /// One flag per job ever armed, in arming order: set when the job's
    /// handle was cancelled.
    cancelled: Mutex<Vec<Arc<AtomicBool>>>,
}

impl Timers for ManualTimers {
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel {
        self.jobs
            .lock()
            .expect("the test lock is never poisoned")
            .push((delay, job));
        let flag = Arc::new(AtomicBool::new(false));
        self.cancelled
            .lock()
            .expect("the test lock is never poisoned")
            .push(Arc::clone(&flag));
        TimerCancel::new(move || flag.store(true, Ordering::SeqCst))
    }
}

impl ManualTimers {
    /// Fires every job armed so far, once. Jobs they arm wait.
    fn fire_all(&self) -> Vec<Duration> {
        let jobs: Vec<_> = self
            .jobs
            .lock()
            .expect("the test lock is never poisoned")
            .drain(..)
            .collect();
        let delays = jobs.iter().map(|(delay, _)| *delay).collect();
        for (_, job) in jobs {
            job();
        }
        delays
    }

    /// Which of the jobs armed so far were cancelled, in arming order.
    fn cancelled(&self) -> Vec<bool> {
        self.cancelled
            .lock()
            .expect("the test lock is never poisoned")
            .iter()
            .map(|flag| flag.load(Ordering::SeqCst))
            .collect()
    }

    fn armed(&self) -> usize {
        self.jobs
            .lock()
            .expect("the test lock is never poisoned")
            .len()
    }
}

#[test]
fn a_list_applied_after_stop_all_arms_nothing() {
    let rig = rig();
    rig.set.apply(&[every("tick", 1000)], &rig.fire);
    rig.set.stop_all();
    let armed_before = rig.timers.armed();

    rig.set
        .apply(&[every("tick", 1000), every("other", 500)], &rig.fire);

    assert_eq!(rig.timers.armed(), armed_before, "nothing new is armed");
    assert!(rig.set.keys().is_empty());
}

#[test]
fn a_fire_recorded_before_stop_all_arms_and_fires_nothing() {
    let rig = rig();
    rig.set.apply(&[every("tick", 1000)], &rig.fire);
    rig.set.stop_all();

    rig.timers.fire_all();

    assert!(rig.fired().is_empty(), "the timer still ticks");
    assert_eq!(rig.timers.armed(), 0, "and arms its next fire");
}

#[test]
fn a_replaced_timer_ends_its_armed_fire() {
    let rig = rig();
    rig.set.apply(&[every("poll", 3_600_000)], &rig.fire);
    rig.set.apply(&[every("poll", 7_200_000)], &rig.fire);

    assert_eq!(rig.timers.cancelled(), vec![true, false]);
}

#[test]
fn a_removed_timer_ends_its_armed_fire() {
    let rig = rig();
    rig.set.apply(&[every("poll", 3_600_000)], &rig.fire);

    rig.set.apply(&[], &rig.fire);

    assert_eq!(rig.timers.cancelled(), vec![true]);
}

#[test]
fn stop_all_ends_every_armed_fire() {
    let rig = rig();
    rig.set
        .apply(&[every("a", 3_600_000), every("b", 3_600_000)], &rig.fire);

    rig.set.stop_all();

    assert_eq!(rig.timers.cancelled(), vec![true, true]);
}

#[test]
fn dropping_the_set_ends_every_armed_fire() {
    let rig = rig();
    rig.set.apply(&[every("a", 3_600_000)], &rig.fire);
    let timers = Arc::clone(&rig.timers);

    drop(rig);

    assert_eq!(timers.cancelled(), vec![true]);
}

#[test]
fn a_fire_that_arms_the_next_leaves_that_one_to_cancel() {
    let rig = rig();
    rig.set.apply(&[every("poll", 500)], &rig.fire);
    rig.timers.fire_all();

    rig.set.stop_all();

    assert_eq!(rig.timers.cancelled(), vec![false, true], "the next fire");
}

fn every(key: &str, milliseconds: u32) -> Subscription {
    Subscription::Every(Timer {
        key: key.to_owned(),
        interval_ms: milliseconds,
        props: Vec::new(),
    })
}

struct Rig {
    set: TimerSet,
    timers: Arc<ManualTimers>,
    fired: Arc<Mutex<Vec<String>>>,
    alive: Arc<AtomicBool>,
    fire: Fire,
}

fn rig() -> Rig {
    let timers = Arc::new(ManualTimers::default());
    let fired = Arc::new(Mutex::new(Vec::new()));
    let alive = Arc::new(AtomicBool::new(true));
    let fire: Fire = {
        let fired = Arc::clone(&fired);
        let alive = Arc::clone(&alive);
        Arc::new(move |key| {
            fired
                .lock()
                .expect("the test lock is never poisoned")
                .push(key.to_owned());
            alive.load(Ordering::SeqCst)
        })
    };
    Rig {
        set: TimerSet::new(Arc::clone(&timers) as Arc<dyn Timers>),
        timers,
        fired,
        alive,
        fire,
    }
}

impl Rig {
    fn fired(&self) -> Vec<String> {
        self.fired
            .lock()
            .expect("the test lock is never poisoned")
            .clone()
    }
}

#[test]
fn a_new_key_starts_a_timer_that_ticks_and_arms_itself_again() {
    let rig = rig();
    let warnings = rig.set.apply(&[every("poll", 500)], &rig.fire);

    assert!(warnings.is_empty());
    assert_eq!(rig.timers.fire_all(), vec![Duration::from_millis(500)]);
    assert_eq!(rig.fired(), vec!["poll"]);
    assert_eq!(rig.timers.armed(), 1, "the next period is armed");
}

#[test]
fn a_key_that_leaves_the_list_stops_and_its_armed_fire_does_nothing() {
    let rig = rig();
    rig.set.apply(&[every("poll", 500)], &rig.fire);

    rig.set.apply(&[], &rig.fire);
    rig.timers.fire_all();

    assert!(rig.fired().is_empty());
    assert_eq!(rig.timers.armed(), 0, "a stopped timer arms nothing");
    assert!(rig.set.keys().is_empty());
}

#[test]
fn a_key_with_the_same_interval_keeps_its_timer() {
    let rig = rig();
    rig.set.apply(&[every("poll", 500)], &rig.fire);
    rig.set.apply(&[every("poll", 500)], &rig.fire);

    assert_eq!(rig.timers.armed(), 1, "no second timer for the same key");
}

#[test]
fn a_key_with_a_new_interval_replaces_its_timer() {
    let rig = rig();
    rig.set.apply(&[every("poll", 500)], &rig.fire);
    rig.set.apply(&[every("poll", 900)], &rig.fire);

    let delays = rig.timers.fire_all();
    assert_eq!(delays.len(), 2);
    assert_eq!(rig.fired(), vec!["poll"], "only the new timer ticks");
    assert_eq!(rig.timers.armed(), 1);
}

#[test]
fn an_interval_below_the_floor_runs_at_the_floor() {
    let rig = rig();
    rig.set.apply(&[every("fast", 1)], &rig.fire);

    assert_eq!(rig.timers.fire_all(), vec![MIN_INTERVAL]);
}

#[test]
fn the_seventeenth_timer_is_dropped_with_one_warning_naming_its_key() {
    let rig = rig();
    let list: Vec<Subscription> = (0..18)
        .map(|index| every(&format!("t{index:02}"), 100))
        .collect();

    let warnings = rig.set.apply(&list, &rig.fire);

    assert_eq!(rig.set.keys().len(), MAX_TIMERS);
    assert!(rig.set.keys().contains(&"t15".to_owned()));
    assert_eq!(warnings.len(), 2, "one warning for each dropped key");
    assert!(warnings[0].contains("t16"), "{warnings:?}");
    assert!(warnings[1].contains("t17"), "{warnings:?}");
    assert!(
        rig.set.apply(&list, &rig.fire).is_empty(),
        "a key that stays in the list is warned about once"
    );
}

#[test]
fn a_duplicate_key_keeps_the_first_entry() {
    let rig = rig();
    rig.set
        .apply(&[every("poll", 500), every("poll", 900)], &rig.fire);

    assert_eq!(rig.timers.fire_all(), vec![Duration::from_millis(500)]);
}

#[test]
fn selection_setting_and_extension_are_dropped_with_one_warning_each() {
    let rig = rig();
    let list = [
        Subscription::Selection,
        Subscription::Setting("theme".to_owned()),
        Subscription::Extension(Extension {
            kind: "clipboard".to_owned(),
            args: Vec::new(),
        }),
    ];

    let warnings = rig.set.apply(&list, &rig.fire);

    assert_eq!(warnings.len(), 3, "{warnings:?}");
    assert!(warnings[0].contains("selection"));
    assert!(warnings[1].contains("theme"));
    assert!(warnings[2].contains("clipboard"));
    assert!(rig.set.keys().is_empty());
    assert!(rig.set.apply(&list, &rig.fire).is_empty());
    assert_eq!(
        rig.set.apply(&[], &rig.fire).len(),
        0,
        "leaving the list warns about nothing"
    );
    assert_eq!(
        rig.set.apply(&list, &rig.fire).len(),
        3,
        "entering the list again warns again"
    );
}

#[test]
fn a_fire_nobody_listens_to_ends_the_timer() {
    let rig = rig();
    rig.set.apply(&[every("poll", 500)], &rig.fire);
    rig.alive.store(false, Ordering::SeqCst);

    rig.timers.fire_all();

    assert_eq!(rig.timers.armed(), 0);
}

#[test]
fn dropping_the_set_stops_its_timers() {
    let rig = rig();
    rig.set.apply(&[every("poll", 500)], &rig.fire);
    let Rig {
        set, timers, fired, ..
    } = rig;
    drop(set);

    timers.fire_all();

    assert!(fired.lock().expect("the test lock").is_empty());
    assert_eq!(timers.armed(), 0);
}

// ----- session scope ------------------------------------------------

fn session_every(key: &str, milliseconds: u32) -> ViewSubscription {
    ViewSubscription::Every {
        key: key.to_owned(),
        milliseconds,
    }
}

#[test]
fn a_session_list_returns_its_selection_and_settings_without_warning() {
    let rig = rig();
    let interest = rig.set.apply_session(
        &[
            ViewSubscription::Selection,
            ViewSubscription::Setting("historyEnabled".into()),
            ViewSubscription::Setting("theme".into()),
            session_every("poll", 500),
        ],
        &rig.fire,
    );

    assert!(interest.selection);
    assert_eq!(
        interest.settings.into_iter().collect::<Vec<_>>(),
        ["historyEnabled", "theme"]
    );
    assert!(interest.warnings.is_empty(), "{:?}", interest.warnings);
    assert_eq!(rig.set.keys(), ["poll"]);
}

#[test]
fn a_session_list_without_them_asks_for_neither() {
    let rig = rig();
    let interest = rig
        .set
        .apply_session(&[session_every("poll", 500)], &rig.fire);
    assert_eq!(
        interest,
        SessionInterest {
            selection: false,
            settings: BTreeSet::new(),
            warnings: Vec::new()
        }
    );
}

#[test]
fn a_seventeenth_session_timer_is_dropped_with_a_warning_naming_the_view() {
    let rig = rig();
    let list: Vec<ViewSubscription> = (0..17)
        .map(|index| session_every(&format!("t{index:02}"), 500))
        .collect();

    let interest = rig.set.apply_session(&list, &rig.fire);

    assert_eq!(rig.set.keys().len(), MAX_TIMERS);
    assert_eq!(interest.warnings.len(), 1);
    assert!(
        interest.warnings[0].contains("\"t16\" is dropped: a view keeps at most 16"),
        "{}",
        interest.warnings[0]
    );
}

#[test]
fn a_session_extension_is_dropped_with_a_warning() {
    let rig = rig();
    let interest = rig.set.apply_session(
        &[ViewSubscription::Extension("clipboard".into())],
        &rig.fire,
    );
    assert_eq!(interest.warnings.len(), 1);
    assert!(interest.warnings[0].contains("clipboard"));
}

/// Raises the stop flag while the timer is being armed, the way a stop on
/// another thread lands between the arming and the storing of its handle.
struct StopWhileArming {
    stopped: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
}

impl Timers for StopWhileArming {
    fn after(&self, _delay: Duration, _job: Box<dyn FnOnce() + Send>) -> TimerCancel {
        self.stopped.store(true, Ordering::SeqCst);
        let cancelled = Arc::clone(&self.cancelled);
        TimerCancel::new(move || cancelled.store(true, Ordering::SeqCst))
    }
}

#[test]
fn a_stop_between_arming_and_storing_the_handle_cancels_the_late_fire() {
    let stopped = Arc::new(AtomicBool::new(false));
    let cancelled = Arc::new(AtomicBool::new(false));
    let armed = Arc::new(Mutex::new(None));
    let timers = Arc::new(StopWhileArming {
        stopped: Arc::clone(&stopped),
        cancelled: Arc::clone(&cancelled),
    });
    let fire: Fire = Arc::new(|_| true);

    arm(
        timers,
        "poll".to_owned(),
        Duration::from_millis(500),
        (Arc::clone(&stopped), Arc::clone(&armed)),
        fire,
    );

    assert!(cancelled.load(Ordering::SeqCst), "the late fire is ended");
    assert!(
        armed
            .lock()
            .expect("the test lock is never poisoned")
            .is_none(),
        "no handle is left behind"
    );
}

#[test]
fn an_armed_fire_of_a_running_timer_keeps_its_handle() {
    let stopped = Arc::new(AtomicBool::new(false));
    let armed = Arc::new(Mutex::new(None));
    let timers = Arc::new(ManualTimers::default());
    let fire: Fire = Arc::new(|_| true);

    arm(
        Arc::clone(&timers) as Arc<dyn Timers>,
        "poll".to_owned(),
        Duration::from_millis(500),
        (stopped, Arc::clone(&armed)),
        fire,
    );

    assert!(
        armed
            .lock()
            .expect("the test lock is never poisoned")
            .is_some()
    );
    assert_eq!(timers.cancelled(), vec![false]);
}
