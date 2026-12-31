// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Guest bounds, end to end
//
// Drives the `bounds-gadget` fixture through a real runtime. The
// fixture misuses its `search` export on a query keyword; each test
// checks that the host stops it and says why.
// =========================================================

use crate::runtime::wiring::InstanceWiring;
use std::sync::Arc;
use std::time::{Duration, Instant};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::search_order::SearchOrder;

use torchsnap_base::console::testing::{collecting_console, quiet_console};

use super::WasmRuntime;
use super::instance::{GuestCallFailed, WasmGadgetInstance, is_guest_call_failure};
use super::limits::GuestLimits;
use super::state::GadgetState;

const BOUNDS_GADGET_WASM: &[u8] =
    include_bytes!("../../tests/fixtures/bounds-gadget/bounds_gadget.wasm");

const LOOP_AT_START_WASM: &[u8] =
    include_bytes!("../../tests/fixtures/loop-at-start/loop_at_start.wasm");

const MIB: usize = 1024 * 1024;

/// An instance of the fixture under `limits`.
fn instance_under(limits: GuestLimits) -> (Arc<WasmRuntime>, WasmGadgetInstance) {
    let runtime = WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(BOUNDS_GADGET_WASM);
    let caps = GadgetState::default_for_test().caps().clone();
    let instance = runtime
        .instantiate(
            &gid("bounds-gadget"),
            &component,
            &quiet_console(),
            InstanceWiring::quiet(caps),
        )
        .expect("instantiate the bounds fixture");
    (runtime, instance)
}

fn search(instance: &WasmGadgetInstance, query: &str) -> anyhow::Result<()> {
    instance
        .search(query, None, SearchOrder::of_a_first_search())
        .map(|_| ())
}

/// The failed call behind `error`.
fn failed_call(error: &anyhow::Error) -> &GuestCallFailed {
    error
        .chain()
        .find_map(|link| link.downcast_ref::<GuestCallFailed>())
        .unwrap_or_else(|| panic!("not a failed guest call: {error:#}"))
}

// =========================================================
// Memory
// =========================================================

#[test]
fn growing_past_the_memory_limit_fails_the_call() {
    let (_runtime, instance) = instance_under(GuestLimits {
        memory_bytes: 64 * MIB,
        ..GuestLimits::default()
    });

    let error = search(&instance, "grow").expect_err("512 MiB is past a 64 MiB limit");

    assert!(is_guest_call_failure(&error), "{error:#}");
}

/// The limiter is wired into the store a real runtime builds, with the
/// limit it ships with: the fixture asks for 512 MiB, twice the default.
#[test]
fn the_default_limits_stop_a_gadget_that_grows_past_256_mib() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    let error = search(&instance, "grow").expect_err("512 MiB is past the 256 MiB default");

    assert!(is_guest_call_failure(&error), "{error:#}");
}

#[test]
fn growing_below_the_memory_limit_succeeds() {
    let (_runtime, instance) = instance_under(GuestLimits {
        memory_bytes: 64 * MIB,
        ..GuestLimits::default()
    });

    search(&instance, "grow-ok").expect("8 MiB is below a 64 MiB limit");
}

// =========================================================
// Hostcall fuel: what the host copies out of the guest in one lift
// =========================================================

#[test]
fn the_store_gets_the_hostcall_fuel_of_the_limits() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    let fuel = instance
        .store
        .lock()
        .expect("store not poisoned")
        .hostcall_fuel();

    assert_eq!(fuel, 48 * MIB);
}

#[test]
fn a_result_of_94_mib_is_past_the_hostcall_fuel() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    let error = search(&instance, "bulk").expect_err("94 MiB lifted is past 48 MiB");

    assert!(is_guest_call_failure(&error), "{error:#}");
    assert!(
        format!("{:#}", failed_call(&error).cause()).contains("hostcall"),
        "{:#}",
        failed_call(&error).cause()
    );
}

#[test]
fn a_failed_lift_leaves_the_instance_unusable() {
    let (_runtime, instance) = instance_under(GuestLimits::default());
    search(&instance, "bulk").expect_err("past the hostcall fuel");

    let error = search(&instance, "grow-ok").expect_err("the store is poisoned");

    assert_eq!(
        failed_call(&error).trap(),
        Some(wasmtime::Trap::CannotEnterComponent)
    );
}

#[test]
fn the_hostcall_fuel_starts_afresh_for_each_lift() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    // 30 MiB each, 60 MiB together: past 48 MiB if the budget were kept
    // across calls or lifts.
    search(&instance, "fill30").expect("first result of 30 MiB");
    search(&instance, "fill30").expect("second result of 30 MiB");
}

#[test]
fn two_host_calls_of_30_mib_in_one_export_call_both_get_the_whole_budget() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    search(&instance, "clip2").expect("two clipboard writes of 30 MiB each");
}

// =========================================================
// Time
// =========================================================

/// Limits that stop a looping guest within a fraction of a second.
fn fast_limits() -> GuestLimits {
    GuestLimits {
        quick: Duration::from_millis(100),
        long: Duration::from_secs(5),
        tick: Duration::from_millis(5),
        ..GuestLimits::default()
    }
}

/// Runs `work` on its own thread and gives it ten seconds, so a call that
/// the deadline does not stop fails its test and does not hang the run.
fn answers_within_ten_seconds<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            sender.send(work()),
            "the test gave up waiting and dropped the receiver",
        );
    });
    receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("the guest call did not return: the deadline did not stop it")
}

#[test]
fn a_guest_that_loops_in_search_is_stopped_at_the_quick_limit() {
    let (_runtime, instance) = instance_under(fast_limits());
    let started = Instant::now();

    let result = answers_within_ten_seconds(move || search(&instance, "loop"));

    let error = result.expect_err("a loop never answers");
    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(100),
        "stopped after {elapsed:?}, before its limit"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "stopped after {elapsed:?}, at the long limit"
    );
}

#[test]
fn a_guest_that_loops_in_an_update_gets_the_long_limit() {
    let limits = GuestLimits {
        quick: Duration::from_millis(100),
        long: Duration::from_millis(300),
        tick: Duration::from_millis(5),
        ..GuestLimits::default()
    };
    let (_runtime, instance) = instance_under(limits);
    let started = Instant::now();

    let result = answers_within_ten_seconds(move || instance.probe("loop", "{}").map(|_| ()));

    let error = result.expect_err("a loop never answers");
    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(300),
        "stopped after {elapsed:?}, at the quick limit"
    );
    // `describe_duration` has its own tests for whole seconds.
    assert_eq!(
        failed_call(&error).to_string(),
        "call the gadget's update(): ran longer than its time limit of 300 ms"
    );
}

#[test]
fn a_call_that_ends_in_time_is_not_stopped() {
    let (_runtime, instance) = instance_under(fast_limits());

    search(&instance, "grow-ok").expect("a quick call finishes within its limit");
}

/// A clipboard whose writes wait at a gate: each write says it arrived and
/// waits for the test to let it through, so a test holds a guest call
/// inside the host for as long as it needs.
struct ClipboardGate {
    arrived: std::sync::mpsc::Receiver<()>,
    pass: std::sync::mpsc::Sender<()>,
}

impl ClipboardGate {
    /// The default test capabilities with this gate as the clipboard.
    fn caps() -> (Arc<torchsnap_gadget_services::caps::ProvisionedCaps>, Self) {
        let (arrive, arrived) = std::sync::mpsc::channel();
        let (pass, passes) = std::sync::mpsc::channel::<()>();
        let passes = std::sync::Mutex::new(passes);
        let defaults = GadgetState::default_for_test().caps().clone();
        let caps = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
            opener: defaults.opener.clone(),
            http: defaults.http.clone(),
            filesystem: defaults.filesystem.clone(),
            command: defaults.command.clone(),
            clipboard: Some(Arc::new(
                torchsnap_gadget_services::caps::ClipboardCap::new(Box::new(
                    move |_contents, _marks| {
                        torchsnap_base::best_effort::discard(
                            arrive.send(()),
                            "the test may be over",
                        );
                        torchsnap_base::best_effort::discard(
                            passes
                                .lock()
                                .expect("not poisoned")
                                .recv_timeout(Duration::from_secs(10)),
                            "a test that failed lets the write go on its own",
                        );
                        Ok(())
                    },
                )),
            )),
            clipboard_watch: defaults.clipboard_watch.clone(),
            sql_storage: defaults.sql_storage.clone(),
            website_metadata: defaults.website_metadata.clone(),
            icon_cache: defaults.icon_cache.clone(),
            settings: defaults.settings.clone(),
            frecency: defaults.frecency.clone(),
            path_resolver: defaults.path_resolver.clone(),
            app_commands: defaults.app_commands.clone(),
            system_actions: defaults.system_actions.clone(),
            dark_mode: defaults.dark_mode.clone(),
            launchables: defaults.launchables.clone(),
        });
        (caps, Self { arrived, pass })
    }

    /// Waits until a write is at the gate.
    fn wait_for_a_write(&self) {
        self.arrived
            .recv_timeout(Duration::from_secs(10))
            .expect("the guest writes to the clipboard");
    }

    fn let_one_through(&self) {
        self.pass.send(()).expect("the write waits");
    }
}

/// The host skips a gadget's search by how long its running call has held
/// the store, so the time is there exactly while a call holds it.
#[test]
fn running_for_counts_while_a_call_holds_the_store() {
    let (caps, gate) = ClipboardGate::caps();
    let (_runtime, instance, _collector) =
        instance_recorded_with(GuestLimits::default(), |_| InstanceWiring::quiet(caps));
    let instance = Arc::new(instance);
    assert_eq!(instance.running_for(), None, "no call runs");

    let writing = Arc::clone(&instance);
    let call = std::thread::spawn(move || writing.probe("clip-write", "/a.txt"));
    gate.wait_for_a_write();
    assert!(instance.running_for().is_some(), "the call holds the store");
    gate.let_one_through();
    call.join()
        .expect("the call does not panic")
        .expect("the call answers")
        .expect("the write passes");

    assert_eq!(instance.running_for(), None, "the call is over");
}

/// The budget of a call starts with the call. A budget that kept the start
/// of the first call would find a later call past its limit.
#[test]
fn every_call_gets_a_budget_of_its_own() {
    let limits = GuestLimits {
        quick: Duration::from_millis(600),
        ..fast_limits()
    };
    let (_runtime, instance) = instance_under(limits);
    search(&instance, "grow-ok").expect("first call");

    // The pause and the second call's 300 ms add up to 100 ms past the
    // limit, so a budget that counted from the first call would stop the
    // second one.
    std::thread::sleep(Duration::from_millis(400));

    answers_within_ten_seconds(move || search(&instance, "sleep-300ms"))
        .expect("the second call sleeps 300 ms in a limit of its own");
}

#[test]
fn a_call_stopped_by_the_deadline_leaves_the_instance_unusable() {
    let (_runtime, instance) = instance_under(fast_limits());
    let instance = Arc::new(instance);
    let looping = Arc::clone(&instance);
    answers_within_ten_seconds(move || search(&looping, "loop")).expect_err("stopped");

    let error = search(&instance, "grow-ok").expect_err("the store is poisoned");

    assert_eq!(
        failed_call(&error).trap(),
        Some(wasmtime::Trap::CannotEnterComponent)
    );
}

#[test]
fn another_thread_gets_its_own_deadline() {
    let (_runtime, instance) = instance_under(fast_limits());
    let instance = Arc::new(instance);

    // Two threads call the same instance: the second waits for the mutex
    // behind the loop and then finds the poisoned store, not an expired
    // deadline of the first call. The second call is no search: a search
    // that finds a newer one registered answers at once without running,
    // which would leave the loop with nothing to stop.
    let looping = Arc::clone(&instance);
    let first = std::thread::spawn(move || search(&looping, "loop"));
    let second = {
        let instance = Arc::clone(&instance);
        std::thread::spawn(move || instance.probe("quiet", "{}").map(|_| ()))
    };

    let first = answers_within_ten_seconds(move || first.join().expect("thread ends"));
    let second = answers_within_ten_seconds(move || second.join().expect("thread ends"));
    // Which of the two got the mutex first is up to the scheduler.
    let failed: Vec<_> = [first, second]
        .into_iter()
        .filter_map(Result::err)
        .collect();
    assert!(!failed.is_empty(), "the loop must fail");
    assert!(
        failed
            .iter()
            .any(|error| failed_call(error).trap() == Some(wasmtime::Trap::Interrupt)),
        "{failed:?}"
    );
}

// =========================================================
// What the user is told
// =========================================================

/// An instantiation the host refuses for a reason that is none of its
/// bounds says what wasmtime says, under the instantiation's own context.
#[test]
fn an_instantiation_that_fails_for_no_bound_names_no_bound() {
    let runtime = WasmRuntime::with_limits(
        crate::runtime::Compiler::InProcess,
        GuestLimits {
            memory_bytes: 64 * 1024,
            ..GuestLimits::default()
        },
    )
    .expect("runtime construction succeeds");
    let component = runtime.compile_shared(BOUNDS_GADGET_WASM);
    let caps = GadgetState::default_for_test().caps().clone();

    let Err(error) = runtime.instantiate(
        &gid("bounds-gadget"),
        &component,
        &quiet_console(),
        InstanceWiring::quiet(caps),
    ) else {
        panic!("one page of memory cannot hold the fixture");
    };

    let text = format!("{error:#}");
    assert!(text.starts_with("instantiate WASM gadget"), "{text}");
    assert!(text.contains("memory"), "{text}");
    for bound in ["time limit", "turned off", "grew past"] {
        assert!(!text.contains(bound), "{text}");
    }
}

#[test]
fn a_loop_while_instantiating_is_reported_as_exceeding_the_time_limit() {
    let limits = GuestLimits {
        long: Duration::from_millis(300),
        ..fast_limits()
    };
    let runtime = WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(LOOP_AT_START_WASM);
    let caps = GadgetState::default_for_test().caps().clone();

    let error = answers_within_ten_seconds(move || {
        runtime
            .instantiate(
                &gid("loop-at-start"),
                &component,
                &quiet_console(),
                InstanceWiring::quiet(caps),
            )
            .map(|_| ())
    })
    .expect_err("the start function never returns");

    assert!(
        format!("{error:#}").contains("ran longer than its time limit of 300 ms"),
        "{error:#}"
    );
}

#[test]
fn a_loop_is_reported_as_exceeding_its_time_limit() {
    let (_runtime, instance) = instance_under(fast_limits());

    let error = answers_within_ten_seconds(move || search(&instance, "loop"))
        .expect_err("a loop never answers");

    assert_eq!(
        failed_call(&error).to_string(),
        "call the gadget's query.answer(): ran longer than its time limit of 100 ms"
    );
}

#[test]
fn growing_past_the_memory_limit_is_reported_as_such() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    let error = search(&instance, "grow").expect_err("512 MiB is past the 256 MiB default");

    assert_eq!(
        failed_call(&error).to_string(),
        "call the gadget's query.answer(): grew past its memory limit of 256 MiB"
    );
}

/// A guest that survives a refused growth and then fails for another
/// reason must not have that reason blamed on memory.
#[test]
fn a_refused_growth_the_guest_survived_is_not_blamed_for_a_later_timeout() {
    let limits = GuestLimits {
        memory_bytes: 64 * MIB,
        ..fast_limits()
    };
    let (_runtime, instance) = instance_under(limits);

    let error = answers_within_ten_seconds(move || search(&instance, "reserve-then-loop"))
        .expect_err("the loop is stopped");

    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    assert!(
        failed_call(&error).to_string().contains("time limit"),
        "{}",
        failed_call(&error)
    );
}

#[test]
fn a_looping_enable_reaches_settings_with_the_time_limit() {
    let limits = GuestLimits {
        long: Duration::from_millis(300),
        ..fast_limits()
    };
    let (_runtime, instance) = instance_under(limits);
    instance
        .update(&[super::lane::Queued {
            event: super::lane::Event::Setting {
                key: "loop_enable".into(),
                value: "1".into(),
            },
            stamp: None,
        }])
        .expect("the call does not trap")
        .expect("arm the loop");

    let error =
        answers_within_ten_seconds(move || instance.enable()).expect_err("enable never returns");

    let message = error
        .downcast_ref::<torchsnap_gadget_services::host_api::gadget_contract::GadgetMessage>()
        .unwrap_or_else(|| panic!("no gadget message in {error:#}"));
    assert!(message.0.contains("time limit"), "{}", message.0);
}

// =========================================================
// Time in the host counts like any other time
// =========================================================

/// The text a call stopped at its time limit gives, for the quick limit of
/// [`fast_limits`].
const STOPPED_AT_THE_QUICK_LIMIT: &str =
    "call the gadget's query.answer(): ran longer than its time limit of 100 ms";

#[test]
fn a_sleep_longer_than_the_limit_is_a_timeout() {
    let (_runtime, instance) = instance_under(fast_limits());

    let error = answers_within_ten_seconds(move || search(&instance, "sleep-300ms"))
        .expect_err("300 ms of sleep is past a limit of 100 ms");

    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    assert_eq!(failed_call(&error).to_string(), STOPPED_AT_THE_QUICK_LIMIT);
}

#[test]
fn a_loop_of_waits_in_the_host_is_stopped_at_the_limit() {
    let (_runtime, instance) = instance_under(fast_limits());

    let error = answers_within_ten_seconds(move || search(&instance, "sleep-loop"))
        .expect_err("a loop of waits never answers");

    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    assert_eq!(failed_call(&error).to_string(), STOPPED_AT_THE_QUICK_LIMIT);
}

#[test]
fn a_loop_of_host_calls_that_copy_but_do_not_wait_is_stopped_at_the_limit() {
    let (_runtime, instance) = instance_under(fast_limits());

    let error = answers_within_ten_seconds(move || search(&instance, "clip-loop"))
        .expect_err("a loop of clipboard writes never answers");

    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    assert_eq!(failed_call(&error).to_string(), STOPPED_AT_THE_QUICK_LIMIT);
}

/// A sleep of a minute ends at the limit of the call, not after the 30 s
/// the compute clock used to add for time in the host.
#[test]
fn a_sleep_of_a_minute_is_cut_at_the_limit() {
    let (_runtime, instance) = instance_under(fast_limits());
    let started = Instant::now();

    let error = answers_within_ten_seconds(move || search(&instance, "sleep"))
        .expect_err("a minute of sleep is past the limit");

    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(100),
        "stopped after {elapsed:?}, before the limit of 100 ms"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "stopped after {elapsed:?}, long after the limit of 100 ms"
    );
    assert_eq!(failed_call(&error).to_string(), STOPPED_AT_THE_QUICK_LIMIT);
}

// =========================================================
// Turning the gadget off while it waits in the host
// =========================================================

/// An abort already given ends a WASI wait at once, where the limit of
/// the call (five seconds here) would end it much later. The abort stays
/// set, so the call runs into it wherever it is when it starts.
#[test]
fn an_abort_ends_a_wasi_sleep_long_before_the_limit() {
    let (_runtime, instance) = instance_under(GuestLimits {
        quick: Duration::from_secs(5),
        tick: Duration::from_millis(50),
        ..fast_limits()
    });
    instance.abort();
    let started = Instant::now();

    let error = answers_within_ten_seconds(move || search(&instance, "sleep"))
        .expect_err("a sleeping call is ended by the abort");

    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "the abort took {elapsed:?} to end the wait"
    );
}

// =========================================================
// Slow calls
// =========================================================

/// [`instance_under`], with the records its console gets.
fn instance_recorded_under(
    limits: GuestLimits,
) -> (
    Arc<WasmRuntime>,
    WasmGadgetInstance,
    torchsnap_base::console::Collector,
) {
    let caps = GadgetState::default_for_test().caps().clone();
    instance_recorded_with(limits, |collector| InstanceWiring {
        notes: torchsnap_gadget_services::host_api::gadget_status::HostNotes::new(
            &gid("bounds-gadget"),
            Arc::default(),
            collector.log(),
        ),
        ..InstanceWiring::quiet(caps)
    })
}

/// [`instance_recorded_under`] with the wiring that `wire` makes for the
/// console.
fn instance_recorded_with(
    limits: GuestLimits,
    wire: impl FnOnce(&torchsnap_base::console::Collector) -> InstanceWiring,
) -> (
    Arc<WasmRuntime>,
    WasmGadgetInstance,
    torchsnap_base::console::Collector,
) {
    let runtime = WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(BOUNDS_GADGET_WASM);
    let (context, collector) = collecting_console();
    let instance = runtime
        .instantiate(
            &gid("bounds-gadget"),
            &component,
            &context,
            wire(&collector),
        )
        .expect("instantiate the bounds fixture");
    (runtime, instance, collector)
}

/// The slow-call records, as level and message.
fn slow_records(
    collector: &torchsnap_base::console::Collector,
) -> Vec<(torchsnap_base::console::Level, String, String)> {
    collector
        .records()
        .into_iter()
        // A call of an instance is reported through its card's notes, an
        // instantiation in the console alone.
        .filter(|record| matches!(record.target.as_str(), "gadget.slow" | "gadget.host"))
        .map(|record| (record.level, record.target.clone(), record.message.clone()))
        .collect()
}

/// A search that may run 5 s and is reported slow after 50 ms.
fn slow_search_limits() -> GuestLimits {
    GuestLimits {
        quick: Duration::from_secs(5),
        quick_slow: Duration::from_millis(50),
        tick: Duration::from_millis(5),
        ..GuestLimits::default()
    }
}

#[test]
fn a_search_past_its_slow_time_is_reported_and_so_is_its_end() {
    // The reports reach the card through the host's notes, whose changes
    // the test hears, so it waits for the report instead of for time.
    let notes =
        Arc::new(torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore::default());
    let (changed, changes) = std::sync::mpsc::channel();
    let mut records = notes.subscribe();
    torchsnap_base::runtime::spawn(async move {
        while records.changed().await.is_ok() {
            torchsnap_base::best_effort::discard(changed.send(()), "the test may be over");
        }
    });
    let caps = GadgetState::default_for_test().caps().clone();
    let (_runtime, instance, collector) =
        instance_recorded_with(slow_search_limits(), |collector| InstanceWiring {
            notes: torchsnap_gadget_services::host_api::gadget_status::HostNotes::new(
                &gid("bounds-gadget"),
                Arc::clone(&notes),
                collector.log(),
            ),
            ..InstanceWiring::quiet(caps)
        });
    let instance = Arc::new(instance);

    let sleeping = Arc::clone(&instance);
    let call = std::thread::spawn(move || search(&sleeping, "sleep-300ms"));
    changes
        .recv_timeout(Duration::from_secs(10))
        .expect("the slow call is reported while it runs");
    call.join()
        .expect("the call does not panic")
        .expect("the search ends by itself");

    let records: Vec<(torchsnap_base::console::Level, String)> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.host")
        .map(|record| (record.level, record.message.clone()))
        .collect();
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[0].0, torchsnap_base::console::Level::Warn);
    assert!(
        records[0]
            .1
            .starts_with("Its search has run for more than 50 ms."),
        "{records:?}"
    );
    assert!(records[0].1.contains("longer than 5 s"), "{records:?}");
    assert_eq!(records[1].0, torchsnap_base::console::Level::Info);
    assert!(
        records[1].1.starts_with("Its search ended after"),
        "{records:?}"
    );
}

#[test]
fn a_search_within_its_slow_time_writes_no_slow_record() {
    let (_runtime, instance, collector) = instance_recorded_under(slow_search_limits());

    search(&instance, "grow-ok").expect("a quick call");

    assert_eq!(slow_records(&collector), []);
}

#[test]
fn a_loop_is_reported_slow_and_then_stopped_at_its_limit() {
    let limits = GuestLimits {
        quick: Duration::from_millis(400),
        ..slow_search_limits()
    };
    let (_runtime, instance, collector) = instance_recorded_under(limits);
    let instance = Arc::new(instance);
    let started = Instant::now();

    let looping = Arc::clone(&instance);
    let error = answers_within_ten_seconds(move || search(&looping, "loop"))
        .expect_err("a loop never answers");

    assert_eq!(failed_call(&error).trap(), Some(wasmtime::Trap::Interrupt));
    assert!(
        started.elapsed() >= Duration::from_millis(400),
        "stopped at its slow time: {:?}",
        started.elapsed()
    );
    let records = slow_records(&collector);
    assert!(
        records.iter().all(|(_, target, _)| target == "gadget.host"),
        "{records:?}"
    );
    let messages: Vec<String> = records.into_iter().map(|(_, _, message)| message).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages[0].starts_with("Its search has run for more than 50 ms."));
    assert_stopped_at_or_after(&messages[1], "search", 0.4);
}

/// Checks that `message` reports the stop of a `call` and that the time it
/// names is not below the call's limit. The upper side is left open: a
/// loaded machine stops a looping call well after its limit (1.1 s for a
/// 400 ms limit on a CI runner), and only the time of the stop says so.
fn assert_stopped_at_or_after(message: &str, call: &str, limit_seconds: f64) {
    let prefix = format!("Its {call} was stopped after ");
    let seconds: f64 = message
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix(" s."))
        .and_then(|number| number.parse().ok())
        .unwrap_or_else(|| panic!("not a stop message of a {call}: {message:?}"));
    assert!(
        seconds >= limit_seconds,
        "stopped after {seconds} s, before the limit of {limit_seconds} s: {message:?}"
    );
}

#[test]
fn a_start_past_its_slow_time_is_reported() {
    let limits = GuestLimits {
        long: Duration::from_millis(400),
        long_slow: Duration::from_millis(50),
        tick: Duration::from_millis(5),
        ..GuestLimits::default()
    };
    let runtime =
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime");
    let component = runtime.compile_shared(LOOP_AT_START_WASM);
    let caps = GadgetState::default_for_test().caps().clone();
    let (context, collector) = collecting_console();

    answers_within_ten_seconds(move || {
        runtime
            .instantiate(
                &gid("loop-at-start"),
                &component,
                &context,
                InstanceWiring::quiet(caps),
            )
            .map(|_| ())
    })
    .expect_err("the start function never returns");

    let records = slow_records(&collector);
    assert!(
        records.iter().all(|(_, target, _)| target == "gadget.slow"),
        "{records:?}"
    );
    let messages: Vec<String> = records.into_iter().map(|(_, _, message)| message).collect();
    assert!(
        messages
            .first()
            .is_some_and(|message| message.starts_with("Its start has run for more than 50 ms.")),
        "{messages:?}"
    );
    let stop = messages.last().expect("the stop is reported");
    assert_stopped_at_or_after(stop, "start", 0.4);
}
