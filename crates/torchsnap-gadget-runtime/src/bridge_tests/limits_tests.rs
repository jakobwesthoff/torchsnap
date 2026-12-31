// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Calls that run long or past their limit.

use super::super::*;
use super::support::*;
use crate::runtime::WasmRuntime;
use torchsnap_base::console::testing::quiet_console;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;
use torchsnap_gadget_ui::Effect;

// =========================================================
// A gadget that runs past its time limit
// =========================================================

/// The bounds fixture, enabled, under limits that stop a loop within
/// a fraction of a second, with a crash hook that records its causes.
fn looping_bridge(tmp: &std::path::Path) -> (Arc<WasmGadgetBridge>, Causes) {
    let limits = crate::runtime::limits::GuestLimits {
        quick: std::time::Duration::from_millis(100),
        long: std::time::Duration::from_millis(300),
        tick: std::time::Duration::from_millis(5),
        ..Default::default()
    };
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("bounds-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    let (crash_hook, causes) = recording_hook();
    let links = HostLinks {
        crash_hook,
        ..unheard_links(&source, quiet_console())
    };
    let bridge = WasmGadgetBridge::new(
        manifest,
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        links,
        source,
        tmp,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    bridge.enable().expect("the fixture enables");
    (Arc::new(bridge), causes)
}

/// A turn-off, an uninstall, an update and a quit give a gadget the same
/// time (ADR 44), so a running call is waited for as long as a gadget may
/// take to tear down.
#[test]
fn a_disable_waits_for_a_running_call_as_long_as_a_teardown_may_take() {
    assert_eq!(
        TeardownTimes::default().idle_wait,
        crate::runtime::limits::TEARDOWN_LIMIT
    );
    assert_eq!(
        crate::runtime::limits::TEARDOWN_LIMIT,
        crate::runtime::limits::GuestLimits::default().teardown
    );
}

/// A caller of an action waits the slow time of a long call and the lane's
/// margin once the call started. That is a number of its own, not the
/// teardown time that a turn-off waits for a running call.
#[test]
fn the_default_answer_wait_is_the_long_slow_time_plus_the_margin() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    let instance = bridge.current_instance().expect("an instance");

    assert_eq!(
        instance.answer_wait(),
        crate::runtime::limits::GuestLimits::default().long_slow
    );
    assert_eq!(
        instance.answer_wait() + crate::runtime::lane::LaneConfig::default().answer_margin,
        std::time::Duration::from_secs(12)
    );
    bridge.disable();
}

#[test]
fn a_disable_cuts_a_looping_action_once_the_idle_wait_is_over() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, causes) = cutting_bridge(tmp.path());
    let instance = bridge.current_instance().expect("an instance");

    let running = Arc::clone(&bridge);
    let action = std::thread::spawn(move || Gadget::execute(&*running, "loop", None));
    let waiting_since = std::time::Instant::now();
    while instance.running_for().is_none() {
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the loop never started"
        );
        std::thread::yield_now();
    }
    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());

    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(5),
        "the cut ends the loop long before its 10 s limit: {:?}",
        disabling.elapsed()
    );
    let answer = action.join().expect("the action thread ends");
    assert!(answer.is_err(), "the cut call has no answer");
    assert!(!bridge.instance_is_some(), "the instance is gone");
    assert!(
        causes.lock().expect("not poisoned").is_empty(),
        "a user's disable is not a crash"
    );
    let warned = warnings(&collector);
    assert!(
        warned
            .iter()
            .any(|message| message.contains("did not stop in time")),
        "{warned:?}"
    );
}

/// A call counts as running from the moment it asks for the store. A
/// disable that found the store taken and no call counted would think the
/// gadget idle and wait out the call's whole limit instead of cutting it.
/// The test holds the store itself, so the search waits for it as long as
/// the test likes.
#[test]
fn a_call_that_waits_for_the_store_counts_as_running() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge_under(
        tmp.path(),
        WasmRuntime::with_limits(
            crate::runtime::Compiler::InProcess,
            crate::runtime::limits::GuestLimits::default(),
        )
        .expect("runtime"),
    );
    let instance = bridge.current_instance().expect("an instance");
    let held = instance.store.lock().expect("store not poisoned");

    let searching = Arc::clone(&bridge);
    let search = std::thread::spawn(move || {
        searching.search("grow-ok", None, SearchOrder::of_a_first_search())
    });
    let counted = eventually(std::time::Duration::from_secs(5), || {
        instance.has_running_calls()
    });
    drop(held);
    search.join().expect("search thread ends");

    assert!(counted, "the search waited for the store without counting");
}

/// A direct `search` is no job of the lane, so the lane is idle while it
/// loops. The disable still sees the running call, waits the idle wait
/// and cuts it, where it would otherwise wait for the call limit.
#[test]
fn a_disable_cuts_a_looping_direct_search_once_the_idle_wait_is_over() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let slow_limits = crate::runtime::limits::GuestLimits {
        quick: std::time::Duration::from_secs(8),
        ..Default::default()
    };
    let (bridge, _collector, causes) = cutting_bridge_under(
        tmp.path(),
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, slow_limits)
            .expect("runtime"),
    );
    let instance = bridge.current_instance().expect("an instance");

    let looping = Arc::clone(&bridge);
    let search =
        std::thread::spawn(move || looping.search("loop", None, SearchOrder::of_a_first_search()));
    let waiting_since = std::time::Instant::now();
    while instance.store.try_lock().is_ok() {
        assert!(
            !search.is_finished(),
            "the search ended without ever holding the store"
        );
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the search never took the store"
        );
        std::thread::yield_now();
    }
    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    std::thread::spawn(move || turning_off.disable());
    let ended = search.join().expect("search thread ends");

    assert!(ended.is_none(), "the cut call has no answer");
    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(5),
        "the cut ends the loop long before its call limit: {:?}",
        disabling.elapsed()
    );
    assert!(
        causes.lock().expect("not poisoned").is_empty(),
        "a user's disable is not a crash"
    );
}

#[test]
fn a_loop_in_search_turns_the_gadget_off_and_names_the_time_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = looping_bridge(tmp.path());

    let looping = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || {
        assert!(
            looping
                .search("loop", None, SearchOrder::of_a_first_search())
                .is_none()
        );
    });

    assert!(!bridge.instance_is_some(), "the instance is dropped");
    let causes = causes.lock().expect("not poisoned");
    assert_eq!(causes.len(), 1, "the host hears of the crash once");
    assert_eq!(
        causes[0],
        "call the gadget's query.answer(): ran longer than its time limit of 100 ms"
    );
}

/// A user's disable that waits for the mutex behind a looping call
/// returns once the deadline has stopped the loop. It took the instance
/// out of the slot first, so the stopped call is not the crash and the
/// host is not told of one; the guest's `disable()` meets the poisoned
/// store.
#[test]
fn a_disable_behind_a_loop_returns_and_the_stopped_call_is_not_a_crash() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = looping_bridge(tmp.path());
    let instance = bridge.current_instance().expect("an instance");

    let looping = Arc::clone(&bridge);
    let search =
        std::thread::spawn(move || looping.search("loop", None, SearchOrder::of_a_first_search()));
    // The loop holds the store mutex from its first instruction on.
    let waiting_since = std::time::Instant::now();
    while instance.store.try_lock().is_ok() {
        assert!(
            !search.is_finished(),
            "the search ended without ever holding the store"
        );
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the search never took the store"
        );
        std::thread::yield_now();
    }
    let disabling = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || disabling.disable());

    assert!(search.join().expect("search thread ends").is_none());
    assert!(!bridge.instance_is_some(), "the instance is gone");
    assert!(
        causes.lock().expect("not poisoned").is_empty(),
        "a user's disable is not a crash"
    );
}

#[test]
fn a_disable_after_the_stopped_loop_finds_nothing_to_do() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = looping_bridge(tmp.path());
    let looping = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || {
        assert!(
            looping
                .search("loop", None, SearchOrder::of_a_first_search())
                .is_none()
        );
    });

    let disabling = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || disabling.disable());

    assert_eq!(causes.lock().expect("not poisoned").len(), 1);
}

// =========================================================
// A direct call that runs long
// =========================================================

/// Like [`bridge_behind_a_direct_search`], but returns only once the
/// search has held the store for longer than `busy`, so the call has run
/// too long.
fn bridge_behind_a_long_direct_search(
    tmp: &std::path::Path,
    busy: std::time::Duration,
    query: &'static str,
    change: impl FnOnce(HostLinks) -> HostLinks,
) -> (
    Arc<WasmGadgetBridge>,
    std::thread::JoinHandle<Option<GadgetResponse>>,
) {
    let (bridge, search) = bridge_behind_a_direct_search(tmp, busy, query, change);
    let holding_since = std::time::Instant::now();
    while holding_since.elapsed() <= busy {
        std::thread::yield_now();
    }
    (bridge, search)
}

/// A bounds-gadget bridge whose direct `search(query)` runs on a thread of
/// its own, with the busy times scaled down to `busy` and a disable that
/// would wait 5 s for a running call. Returns as soon as the search holds
/// the store, with the search's thread.
fn bridge_behind_a_direct_search(
    tmp: &std::path::Path,
    busy: std::time::Duration,
    query: &'static str,
    change: impl FnOnce(HostLinks) -> HostLinks,
) -> (
    Arc<WasmGadgetBridge>,
    std::thread::JoinHandle<Option<GadgetResponse>>,
) {
    // A search limit far above the test's waits, so only a skip or a cut
    // ends the call early.
    let limits = crate::runtime::limits::GuestLimits {
        quick: std::time::Duration::from_secs(30),
        ..Default::default()
    };
    let (bridge, _collector, _causes) = cutting_bridge_linked(
        tmp,
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        |bridge| bridge,
        change,
    );
    let bridge = Arc::new(
        Arc::try_unwrap(bridge)
            .unwrap_or_else(|_| panic!("the bridge has one owner"))
            .with_busy_times(busy)
            .with_teardown_times(
                std::time::Duration::from_secs(5),
                std::time::Duration::from_secs(1),
            ),
    );
    let instance = bridge.current_instance().expect("an instance");
    let running = Arc::clone(&bridge);
    let search =
        std::thread::spawn(move || running.search(query, None, SearchOrder::of_a_first_search()));
    let waiting_since = std::time::Instant::now();
    while instance.store.try_lock().is_ok() {
        assert!(
            !search.is_finished(),
            "the search ended without ever holding the store"
        );
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the search never took the store"
        );
        std::thread::yield_now();
    }
    (bridge, search)
}

#[test]
fn a_search_is_skipped_while_a_direct_search_has_run_too_long() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _looping) = bridge_behind_a_long_direct_search(
        tmp.path(),
        std::time::Duration::from_millis(50),
        "loop",
        |links| links,
    );
    let searching = Arc::clone(&bridge);

    let answer = answers_within_three_seconds(move || {
        searching.search("grow-ok", None, SearchOrder::of_a_first_search())
    });

    assert!(answer.is_none(), "a skipped search gives no answer");
    bridge.disable();
}

/// A call that has not run long yet is waited for: the search after it
/// answers for the query typed last.
#[test]
fn a_search_waits_for_a_call_that_has_not_run_long() {
    let tmp = tempfile::tempdir().expect("tempdir");
    // A busy time far above the first call's 300 ms sleep, so that call
    // never counts as having run too long.
    let (bridge, sleeping) = bridge_behind_a_direct_search(
        tmp.path(),
        std::time::Duration::from_secs(5),
        "sleep-300ms",
        |links| links,
    );
    let searching = Arc::clone(&bridge);
    let behind_since = std::time::Instant::now();

    answers_within_three_seconds(move || {
        searching.search("grow-ok", None, SearchOrder::of_a_first_search())
    });

    // The first call took the store just before, so a search that waits
    // for it returns only after most of its sleep. A skipped one returns at
    // once; `grow-ok` answers nothing either way, so only the time tells.
    let waited = behind_since.elapsed();
    assert!(
        waited >= std::time::Duration::from_millis(150),
        "the second search answered after {waited:?}, before the first one's sleep was over"
    );
    sleeping.join().expect("the first search ends");
    bridge.disable();
}

#[test]
fn a_disable_cuts_a_direct_call_that_ran_too_long_at_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _looping) = bridge_behind_a_long_direct_search(
        tmp.path(),
        std::time::Duration::from_millis(50),
        "loop",
        |links| links,
    );
    let started = std::time::Instant::now();
    let quitting = Arc::clone(&bridge);

    answers_within_three_seconds(move || {
        Gadget::disable_by(
            &*quitting,
            std::time::Instant::now() + std::time::Duration::from_secs(5),
        );
    });

    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "the idle wait of 5 s was not skipped: {:?}",
        started.elapsed()
    );
    assert!(!bridge.instance_is_some());
}

/// [`cutting_bridge_configured`] whose effects the test reads. The sink
/// listens from the start on, which sends nothing.
fn listening_bridge(
    tmp: &std::path::Path,
    runtime: Arc<WasmRuntime>,
    configure: impl FnOnce(WasmGadgetBridge) -> WasmGadgetBridge,
) -> (
    Arc<WasmGadgetBridge>,
    torchsnap_base::console::Collector,
    std::sync::mpsc::Receiver<Applied>,
) {
    let (effects, applied) = recording_sink();
    let (bridge, collector, _causes) = cutting_bridge_linked(tmp, runtime, configure, |links| {
        HostLinks { effects, ..links }
    });
    assert!(applied.try_recv().is_err(), "the start sends no effect");
    (bridge, collector, applied)
}

/// The gadget asks the host to search `gadget` again, as `rerun-query`
/// does.
fn assert_refresh_asked(applied: &std::sync::mpsc::Receiver<Applied>, gadget: &str) {
    let (asking, stamp, effects) = applied
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the gadget is searched again");
    assert_eq!(asking, gadget);
    assert_eq!(stamp, None);
    assert_eq!(effects, [Effect::RerunQuery]);
}

#[test]
fn a_skipped_search_is_asked_again_when_the_call_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (effects, applied) = recording_sink();
    let (bridge, sleeping) = bridge_behind_a_long_direct_search(
        tmp.path(),
        std::time::Duration::from_millis(50),
        "sleep-300ms",
        |links| HostLinks { effects, ..links },
    );
    assert!(applied.try_recv().is_err(), "the start sends no effect");

    assert!(
        bridge
            .search("grow-ok", None, SearchOrder::of_a_first_search())
            .is_none(),
        "skipped"
    );
    sleeping.join().expect("the first search ends");

    assert_refresh_asked(&applied, "bounds-gadget");
    assert!(applied.try_recv().is_err(), "asked once");
    bridge.disable();
}

#[test]
fn a_call_without_a_skipped_search_asks_for_no_refresh() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, applied) =
        listening_bridge(tmp.path(), test_runtime(), |bridge| bridge);

    bridge.search("sleep-300ms", None, SearchOrder::of_a_first_search());

    assert!(applied.try_recv().is_err());
    bridge.disable();
}

/// A search skipped while the call that made it busy was ending has
/// missed that call's end: the skip asks for the search itself.
#[test]
fn a_search_owed_after_the_call_ended_is_asked_at_once_and_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, applied) =
        listening_bridge(tmp.path(), test_runtime(), |bridge| bridge);

    bridge.slot.owe_search(|| false);

    assert_refresh_asked(&applied, "bounds-gadget");
    bridge.slot.pay_owed_search();
    assert!(
        applied.try_recv().is_err(),
        "the end that comes after pays nothing more"
    );
    bridge.disable();
}

#[test]
fn a_search_owed_while_the_call_runs_is_asked_when_it_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, applied) =
        listening_bridge(tmp.path(), test_runtime(), |bridge| bridge);

    bridge.slot.owe_search(|| true);
    assert!(applied.try_recv().is_err(), "the call still runs");
    bridge.slot.pay_owed_search();

    assert_refresh_asked(&applied, "bounds-gadget");
    bridge.disable();
}

#[test]
fn a_search_skipped_during_the_start_is_asked_again_once_started() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (effects, applied) = recording_sink();
    let (bridge, _collector, probe) =
        catalog_bridge_linked(tmp.path(), |links| HostLinks { effects, ..links });
    assert!(
        applied.try_recv().is_err(),
        "the first start sends no effect"
    );
    bridge.disable();
    *probe.before_instance.lock().expect("not poisoned") = Some(Box::new(|bridge| {
        assert!(
            bridge
                .search("anything", None, SearchOrder::of_a_first_search())
                .is_none()
        );
    }));

    Gadget::enable(&bridge).expect("enables");

    assert_refresh_asked(&applied, "catalog-gadget");
    bridge.disable();
}

/// A start holds the instance slot while it compiles and instantiates
/// the component, which runs guest code under the long call limit. A
/// search in that window answers at once instead of waiting for it.
#[test]
fn a_search_of_a_starting_gadget_answers_at_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, probe) = catalog_bridge_probed(tmp.path());
    bridge.disable();
    let (entered, building) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let released = Mutex::new(released);
    *probe.instantiating.lock().expect("not poisoned") = Some(Box::new(move || {
        torchsnap_base::best_effort::discard(
            entered.send(()),
            "the test may have stopped listening",
        );
        torchsnap_base::best_effort::discard(
            released.lock().expect("not poisoned").recv(),
            "a test that failed drops the release",
        );
    }));
    let bridge = Arc::new(bridge);
    let starting = Arc::clone(&bridge);
    let start = std::thread::spawn(move || Gadget::enable(&*starting));
    building
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the start builds an instance");
    let searching = Arc::clone(&bridge);

    let answer = answers_within_three_seconds(move || {
        searching.search("anything", None, SearchOrder::of_a_first_search())
    });

    assert!(answer.is_none(), "a starting gadget gives no answer");
    release.send(()).expect("the start waits");
    start
        .join()
        .expect("the start does not panic")
        .expect("enables");
    bridge.disable();
}

// =========================================================
// Polling
// =========================================================

/// Polls `condition` every 10 ms until it holds or `limit` passes.
fn eventually(limit: std::time::Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + limit;
    while !condition() {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    true
}

// =========================================================
// The link from the timers and requests to the lane
// =========================================================

// ----- the records after a call are written under its operation ------------

/// The operation of the newest record the gadget's `update` calls wrote.
fn last_update_op(
    collector: &torchsnap_base::console::Collector,
) -> Option<torchsnap_base::console::OpId> {
    collector
        .records()
        .iter()
        .rfind(|record| record.target == "gadget.update")
        .expect("an update call wrote a record")
        .op
}

// =========================================================
// A lane call that runs long
// =========================================================

#[test]
fn a_search_is_skipped_while_the_lane_call_has_run_too_long() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
    let searching = Arc::clone(&bridge);

    let answer = answers_within_three_seconds(move || {
        searching.search("anything", None, SearchOrder::of_a_first_search())
    });

    assert!(answer.is_none(), "a skipped search gives no answer");
    bridge.disable();
}

#[test]
fn the_published_list_answers_while_the_lane_call_runs_long() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
    let asking = Arc::clone(&bridge);

    let listed = answers_within_three_seconds(move || Gadget::entries(&*asking));

    let titles: Vec<&str> = listed.iter().map(|entry| entry.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Bounded"],
        "the entry bounds-gadget published at enable"
    );
    bridge.disable();
}

#[test]
fn a_quit_cuts_a_call_that_ran_too_long_without_waiting_for_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
    let started = std::time::Instant::now();
    let quitting = Arc::clone(&bridge);

    answers_within_three_seconds(move || {
        Gadget::disable_by(
            &*quitting,
            std::time::Instant::now() + std::time::Duration::from_secs(5),
        );
    });

    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "the idle wait of 5 s was not skipped: {:?}",
        started.elapsed()
    );
    assert!(!bridge.instance_is_some());
}

/// The caller of an action waits the slow time of a background call
/// and its margin, not the call's limit, which only stops the call.
#[test]
fn a_lane_caller_gives_up_at_the_slow_time_and_not_at_the_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let limits = crate::runtime::limits::GuestLimits {
        long: std::time::Duration::from_secs(30),
        long_slow: std::time::Duration::from_millis(100),
        tick: std::time::Duration::from_millis(5),
        ..Default::default()
    };
    // The lane's margin scaled down from its 2 s: the caller then gives up
    // after 200 ms, still far from the call's 30 s limit.
    let (bridge, _collector, _causes) = cutting_bridge_configured(
        tmp.path(),
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        |bridge| bridge.with_lane_answer_margin(std::time::Duration::from_millis(100)),
    );
    let started = std::time::Instant::now();
    let (answered, answer) = std::sync::mpsc::channel();
    let acting = Arc::clone(&bridge);
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            answered.send(Gadget::execute(&*acting, "loop", None).is_err()),
            "the test may have given up",
        );
    });

    let failed = answer
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the caller gives up long before the call's limit");

    assert!(failed, "a call that did not answer is an error");
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    bridge.disable();
}

/// An action whose caller stopped waiting goes on, and its answer is
/// carried out as a background call's under the action's stamp.
#[test]
fn a_late_action_answer_shows_its_line_and_drops_what_needs_its_caller() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let limits = crate::runtime::limits::GuestLimits {
        long_slow: std::time::Duration::from_millis(10),
        ..Default::default()
    };
    // The caller gives up after 110 ms, long before the fixture's `late`
    // answers.
    let (bridge, collector, applied) = listening_bridge(
        tmp.path(),
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        |bridge| bridge.with_lane_answer_margin(std::time::Duration::from_millis(100)),
    );
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 7,
        user_event_at: std::time::Instant::now(),
    };

    let error = Gadget::execute(&*bridge, "late", Some(stamp))
        .expect_err("the caller stops waiting before the answer");

    assert_eq!(format!("{error:#}"), "the gadget is still working on it");
    let (gadget, late_stamp, effects) = applied
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the late answer is carried out");
    assert_eq!(gadget, "bounds-gadget");
    assert_eq!(late_stamp, Some(stamp));
    assert_eq!(
        effects,
        [Effect::ShowMessage("done".into()), Effect::RerunQuery]
    );
    let lane_warnings: Vec<String> = collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.lane" && record.level == torchsnap_base::console::Level::Warn
        })
        .map(|record| record.message.clone())
        .collect();
    assert!(
        lane_warnings
            .iter()
            .any(|message| message.starts_with("An action answered after")
                && message.ends_with("applied: show-message, rerun-query; dropped: open-settings")),
        "{lane_warnings:?}"
    );
    // The line belongs to the operation of the call that answered late.
    let line = record_saying(&collector, "gadget.lane", "An action answered after");
    assert!(last_update_op(&collector).is_some());
    assert_eq!(line.op, last_update_op(&collector));
    bridge.disable();
}
