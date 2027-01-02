// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::bindings::torchsnap::gadget::ui_types::{Extension, Timer};
use torchsnap_base::recurring::{ManualTime, Timers};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::clipboard_watch::ClipboardWatchService;
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, ClipboardChange, ContentOrigin};
use torchsnap_gadget_services::host_api::host::SystemServices;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;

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

/// A gadget's set with a watch of its own, and what the set was told.
struct Watching {
    set: SubscriptionSet,
    host: Arc<RecordingHost>,
    cap: Arc<ClipboardWatchCap>,
    told: std::sync::mpsc::Receiver<u64>,
    fire: Fire,
}

fn watching() -> Watching {
    let host = Arc::new(RecordingHost::default());
    let service = ClipboardWatchService::new(Arc::clone(&host) as Arc<dyn SystemServices>);
    let cap = Arc::new(ClipboardWatchCap::new(service, gid("listener")));
    let (tell, told) = std::sync::mpsc::channel();
    let rig = rig();
    let set = rig.set.with_clipboard(Some(ClipboardSource {
        cap: Arc::clone(&cap),
        notes: torchsnap_gadget_services::host_api::gadget_contract::HostLinks::unheard(
            &gid("listener"),
            torchsnap_base::console::testing::quiet_console(),
        )
        .notes,
        changed: Arc::new(move |number| {
            tell.send(number).expect("the test listens");
        }),
    }));
    Watching {
        set,
        host,
        cap,
        told,
        fire: rig.fire,
    }
}

impl Watching {
    fn wait_until_watching(&self, watching: bool) {
        assert!(
            self.host.wait_until_watching(watching, HANGING),
            "watching should be {watching}"
        );
    }

    fn copy(&self) {
        self.host.copy(ClipboardChange {
            contents: vec![ClipContent::Text("x".to_owned())],
            origin: ContentOrigin::default(),
        });
    }
}

/// Ends a test that hangs; never reached otherwise.
const HANGING: Duration = Duration::from_secs(10);

#[test]
fn a_clipboard_entry_that_stays_in_the_list_keeps_its_subscription() {
    let rig = watching();
    rig.set.apply(&[Subscription::Clipboard], &rig.fire);
    rig.wait_until_watching(true);
    rig.copy();

    let warnings = rig.set.apply(&[Subscription::Clipboard], &rig.fire);

    assert!(warnings.is_empty());
    assert!(rig.told.try_recv().is_ok(), "the gadget is told");
    // A second subscription would not be given the copy that waited.
    assert!(rig.cap.take().is_some());
}

#[test]
fn a_clipboard_entry_that_leaves_the_list_ends_the_subscription() {
    let rig = watching();
    rig.set.apply(&[Subscription::Clipboard], &rig.fire);
    rig.wait_until_watching(true);

    rig.set.apply(&[], &rig.fire);

    rig.wait_until_watching(false);
}

#[test]
fn stop_all_ends_the_clipboard_subscription_and_no_list_starts_it_again() {
    let rig = watching();
    rig.set.apply(&[Subscription::Clipboard], &rig.fire);
    rig.wait_until_watching(true);

    rig.set.stop_all();
    rig.wait_until_watching(false);
    rig.set.apply(&[Subscription::Clipboard], &rig.fire);

    assert!(!subscribed(&rig.set), "a stopped set subscribes nothing");
}

#[test]
fn a_clipboard_entry_without_the_permission_or_in_a_view_is_dropped_with_one_warning() {
    let gadget = rig();
    let first = gadget.set.apply(&[Subscription::Clipboard], &gadget.fire);
    let again = gadget.set.apply(&[Subscription::Clipboard], &gadget.fire);
    assert_eq!(
        first,
        [
            "Dropped the subscription to the clipboard: the manifest lacks \
          `clipboard-watch = true` under [permissions]"
        ]
    );
    assert!(again.is_empty());

    let view = watching();
    let first = view
        .set
        .apply_session(&[ViewSubscription::Clipboard], &view.fire);
    let again = view
        .set
        .apply_session(&[ViewSubscription::Clipboard], &view.fire);
    assert_eq!(
        first.warnings,
        [
            "Dropped the subscription to the clipboard: a view hears of no copies, the gadget \
          does"
        ]
    );
    assert!(again.warnings.is_empty());
    assert!(!subscribed(&view.set), "a view subscribes nothing");
}

/// Whether the set holds a subscription to the clipboard.
fn subscribed(set: &SubscriptionSet) -> bool {
    set.running
        .lock()
        .expect("not poisoned")
        .clipboard
        .is_some()
}

/// A timer that counts its interval from now: the delays of its fires are
/// the interval itself.
fn every(key: &str, milliseconds: u32) -> Subscription {
    placed_every(key, milliseconds, WireTimerPlacement::Exactly)
}

fn placed_every(key: &str, milliseconds: u32, placement: WireTimerPlacement) -> Subscription {
    Subscription::Every(Timer {
        key: key.to_owned(),
        interval_ms: milliseconds,
        placement,
    })
}

struct Rig {
    set: SubscriptionSet,
    timers: Arc<ManualTime>,
    fired: Arc<Mutex<Vec<String>>>,
    alive: Arc<AtomicBool>,
    fire: Fire,
}

fn rig() -> Rig {
    let timers = ManualTime::at_epoch_plus(1_000_000);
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
        set: SubscriptionSet::new(RecurringWork::new(Arc::clone(&timers) as Arc<dyn Timers>)),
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
        placement: TimerPlacement::Exactly,
    }
}

#[test]
fn a_session_list_returns_its_selection_and_settings_without_warning() {
    let rig = rig();
    let interest = rig.set.apply_session(
        &[
            ViewSubscription::Selection,
            ViewSubscription::Setting("history_enabled".into()),
            ViewSubscription::Setting("theme".into()),
            session_every("poll", 500),
        ],
        &rig.fire,
    );

    assert!(interest.selection);
    assert_eq!(
        interest.settings.into_iter().collect::<Vec<_>>(),
        ["history_enabled", "theme"]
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
        interest.warnings[0].contains("Dropped the timer \"t16\": a view keeps at most 16"),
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

// ----- placement ----------------------------------------------------

#[test]
fn a_spread_timer_waits_for_its_slot_not_for_a_whole_interval() {
    let rig = rig();
    rig.set.apply(
        &[placed_every(
            "cleanup",
            1_800_000,
            WireTimerPlacement::Spread,
        )],
        &rig.fire,
    );

    let slot = torchsnap_base::recurring::next_run_of(
        Duration::from_millis(1_800_000),
        "\0cleanup",
        rig.timers.wall_now(),
    );
    rig.timers
        .advance(slot.duration_since(rig.timers.wall_now()).expect("ahead"));

    assert_eq!(rig.fired(), vec!["cleanup"]);
}

#[test]
fn an_exact_timer_ticks_one_interval_after_it_started_whatever_the_wall_clock_says() {
    let rig = rig();
    rig.set.apply(&[every("clock", 1000)], &rig.fire);

    rig.timers.advance(Duration::from_millis(3000));

    assert_eq!(rig.fired(), vec!["clock"; 3]);
}

#[test]
fn a_timer_soon_after_start_ticks_within_ten_minutes() {
    let rig = rig();
    rig.set.apply(
        &[placed_every(
            "cleanup",
            1_800_000,
            WireTimerPlacement::SpreadSoonAfterStart,
        )],
        &rig.fire,
    );

    rig.timers.advance(Duration::from_secs(10 * 60));

    assert!(!rig.fired().is_empty());
}

#[test]
fn a_key_with_a_new_placement_replaces_its_timer() {
    let rig = rig();
    rig.set.apply(&[every("poll", 500)], &rig.fire);
    rig.set.apply(
        &[placed_every("poll", 500, WireTimerPlacement::Spread)],
        &rig.fire,
    );

    assert_eq!(rig.timers.cancelled(), vec![true, false]);
}

#[test]
fn the_same_timer_of_two_gadgets_ticks_at_different_slots() {
    let timers = ManualTime::at_epoch_plus(0);
    let work = RecurringWork::new(Arc::clone(&timers) as Arc<dyn Timers>);
    let ticks = |owner: &str| {
        let fired = Arc::new(Mutex::new(Vec::new()));
        let set = SubscriptionSet::new(work.owned_by(owner));
        let record = Arc::clone(&fired);
        let fire: Fire = Arc::new(move |key| {
            record
                .lock()
                .expect("the test lock is never poisoned")
                .push(key.to_owned());
            true
        });
        set.apply(
            &[placed_every(
                "cleanup",
                1_800_000,
                WireTimerPlacement::Spread,
            )],
            &fire,
        );
        (set, fired)
    };
    let (_first_set, first) = ticks("calculator");
    let (_second_set, second) = ticks("template");

    let mut first_tick = None;
    let mut second_tick = None;
    for _ in 0..30 {
        timers.advance(Duration::from_secs(60));
        let now = timers.wall_now();
        if first_tick.is_none() && !first.lock().expect("the test lock").is_empty() {
            first_tick = Some(now);
        }
        if second_tick.is_none() && !second.lock().expect("the test lock").is_empty() {
            second_tick = Some(now);
        }
    }

    assert!(first_tick.is_some() && second_tick.is_some());
    assert_ne!(first_tick, second_tick);
}
