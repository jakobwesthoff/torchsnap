---
title: "Keep whether a gadget runs as one state instead of flags in host and runtime"
kind: refactor
component: gadget-host
status: needs-discussion
horizon: someday
origin: review
tags: [cleanup, simplification, concurrency]
---
# Keep whether a gadget runs as one state instead of flags in host and runtime

Whether a gadget is off, starting, running or crashed is recorded twice: in four flags of the gadget host and in five flags of the runtime. Neither half can answer the question alone, so each has code and long comments for the gaps of the other. This note collects what reviews found up to 2026-12-31, for a design round before anything is built.

The code works and is well tested. The reason to change it is that every new rule for starting, stopping or crashing has to be thought through on both sides. The risk is that a rewrite loses one of the cases below, where two things happen at once.

## Decisions

- 2026-12-27: not now, but the todo stays. Jakob wants to look again later at one summary value, together with extensive tests.
- 2026-12-31: a project of its own, not part of the work on the switch in Settings that is under way. Before the code changes, Jakob and the lead go through it calmly in asqr: the architecture variants, the code of each, and a detailed explanation. The design comes out of that. The rebuild starts only when we are reasonably sure that every edge case handled today is still handled.

## Today

| | Gadget host, `GadgetSlot` (`crates/torchsnap-gadget-host/src/lib.rs`) | Runtime, `InstanceSlot` (`crates/torchsnap-gadget-runtime/src/bridge/instance_slot.rs`) |
|---|---|---|
| Flags | `enabled`, `running`, `restart_due`, `shutting_down` | `crashed`, `starting`, `start_failed`, `abort_requested`, `search_owed` |
| Locks | `lifecycle`, the queue of changes | `instance`, `lane`, `prefixes`, `views`, `published` |
| Order | `start_order`, `launch_rank` | none |

A third place, `GadgetStatusStore`, keeps why a gadget doesn't run, a failed start or a crash, which Settings shows. `enabled` is the host's own knowledge: whether the gadget is meant to run. Most of the others mirror something: `running` the instance in the runtime's slot, `restart_due` the flag `crashed`, and `start_failed` the failure in the status store.

What that costs:

- `running` can be true for an instance that is gone, when a crash hits during a start. `restart_due` exists to say so (`start_gadget` in `lifecycle.rs`).
- `start_with` in `lifecycle.rs` has to write `running` before it reads `enabled`. A long comment guards that order.
- A call that finds no instance has to guess whether that is normal or a bug of the host (`log_dispatched_while_disabled` in `bridge/mod.rs`).
- `restart_due` was added on 2026-12-30 for the automatic restart after a crash (ADR 0115). The last new rule was paid for with one more flag.

**The cause** is the trait `Gadget`. It describes a gadget that exists whether or not it runs, and mixes three things: facts of the manifest (`id`, `shortcuts`), control (`enable`, `disable`, `abort_start`), and calls that only a running gadget can answer (`search`, `execute`, `views`). So "I don't run" has to be a possible answer of every call. That fitted when some gadgets were compiled into the app. Today every gadget has an instance exactly while it runs.

### The way of a crash today

1. A call fails. `quarantine` empties the runtime's slot, sets `crashed` and calls the crash hook of the host.
2. The hook looks at `enabled`, sets `restart_due`, clears `running` and sends to a channel.
3. A listener queues `Restart`. The queue looks at `restart_due` and `enabled`, clears `running` again and starts the gadget.
4. The start resets three flags of the runtime and fills its slot.

## Windows that are open today

None was seen in use. Each is rare, and each but window 4 does little harm:

1. A search that reaches an instance a turn-off just stopped counts as a crash.
2. A late cut can hit the gadget's own `disable`.
3. A cut that comes between two steps of a start is lost, and the start runs to its end (`abort_start` in `bridge/mod.rs`). When the cut comes from a quit, the quit waits for the whole start, and its watchdog does not help, as `running` and `disabling` are both false then.
4. A crash report does not say which run it belongs to. The runtime calls the crash hook after it let go of the lock on `instance`, and the hook does not take the lock `lifecycle`. When the user turns the gadget off and on in between, the hook writes the flags of the new run. Before the last allowed crash, that asks for a restart of a gadget that runs. The restart then fails with "has an instance already". The host records a failed start while the new instance stays in the runtime's slot, and no later start succeeds until Torchsnap starts again. At the last one the gadget is marked off with a live instance, and a later turn-off calls no `disable()`.
5. The crash hook clears `enabled` and records the crash some lines later. When the user turns the gadget off and on in between, Settings show the crash on a gadget that runs, with a Retry button that does nothing, and the launcher notice names it. Both go when the gadget is turned off or Torchsnap starts again.

Windows 3 to 5 were concluded from the code on 2026-12-31 and not reproduced. No test for them was found, except for the runtime's half of 4 (`a_re_enable_between_the_teardown_and_the_hook_keeps_its_instance_and_lane`).

`start_instance` also holds the lock on `instance` while it compiles and instantiates the component. So `begin_shutdown`, `abort_start` and `abort_calls` can wait for a compile, although they want to stop it.

## The cases a new shape must keep

1. A crash and a turn-off, or two crashes, at once: whoever takes the instance out of the slot does the teardown. The other finds nothing.
2. A failure of an old call that arrives late must not hit a newer instance (`Arc::ptr_eq` in `quarantine`).
3. When a start traps, a search that waited behind it fails too. That is no second crash.
4. A cut can come before an instance exists. The migrations read `abort_requested`, and `enable` looks at it before the database opens, after the instance is there and before it reports success.
5. A cut sets the flag and then looks whether a start runs; `enable` ends the start and then looks at the flag. No cut that stopped the instance goes unseen.
6. A call between the end of a failed start and its cleanup finds "start failed", not "off", which would be reported as a bug of the host.
7. A catalog search reads the published list during a start without waiting for the compile.
8. A queued call can crash the instance right after the lane opens, before `enable` returns. `enable` must not turn "crashed" back into "running".
9. A search that came during a start is owed one refresh afterwards. It is neither lost nor paid twice.
10. A turn-off takes the instance out before it cuts, so the cut call is no crash. It still needs the lane to wait for it.
11. After a crash and the turn-off that follows, late calls still read "crashed" and are not reported as a bug.
12. During a start the lane already takes setting changes.

From the host's half:

13. A crash during a start that the host answers with a restart must not leave the gadget as running (`restart_due`).
14. A gadget the user turned off meanwhile stays off, although a restart is queued.
15. A crash while the app quits, or while the gadget is being turned off, is not recorded.
16. A gadget keeps its place in the start order while it runs and gives it up when it stops, as the order decides who gets a shared prefix.

Orders the code relies on, which a new shape has to keep or make unnecessary:

17. A quit marks a gadget as `disabling` before it clears `running`, so the watchdog never takes it for off. No test for the order.
18. A quit sets `shutting_down` for all gadgets before it calls the first one.
19. The crash hook reads `shutting_down` once. A quit right after it can still get a restart request, which the slot drops. Tested one after the other, not overlapping.
20. A Retry reads the stored switch again after its start, as its own "on" may have replaced a queued "off".
21. The place in the start order and the inline view are updated inside the lock `lifecycle`, after a panic too.
22. The signal to register shortcuts comes after the switch is applied, whoever applies it.
23. When the thread for settings falls behind, every stored key is applied again. A gadget that is off after a failed start or after its last allowed crash, with its switch on, then starts once more, the second with a crash count of zero.
24. `crashed` is set before the lane closes, as a caller whose job is dropped reads it to say why. Tests set the flag by hand.
25. `start_failed` is set before `starting` goes. No test for the moment between.
26. The last look for a cut comes before the lane opens, so no queued job reaches a stopped instance. No test for this look.
27. An instance that left the slot during its start gets no lane.

The lock `lifecycle` in the host's slot already keeps two starts, or a start and a turn-off, apart. This list was read from the code and is not proven complete. Completing it is the first step.

## Variants

Three reviewers looked at this independently on 2026-12-31. The code below is a sketch that nobody compiled, and all sizes and risks are estimates.

### A. One phase value in the runtime

Cleans up the runtime's half; the host keeps its flags.

```rust
struct Running {
    instance: Arc<WasmGadgetInstance>,
    lane: Arc<GuestLane>,
    published: PublishedCatalog,
    described: OnceLock<Described>, // prefixes and views
}

enum Phase {
    Off,
    /// `None` until the component is instantiated.
    Starting(Option<Arc<Running>>),
    Running(Arc<Running>),
    StartFailed,
    Crashed,
}

phase: Mutex<Phase>,          // held for a read or a swap, never while compiling
abort_requested: AtomicBool,  // the migrations read it
search_owed: AtomicBool,
```

It replaces four locks and three flags. A cut and the step from `Starting` to `Running` happen under the one lock, which closes windows 1 and 2, and a quit no longer waits for a compile. For cases 1, 2 and 8 the swap looks at the phase it replaces. A smaller form makes only `starting`, `start_failed` and `crashed` one atomic value. Then the locks, the wait and the windows stay.

Effort large, for about 60 lines less.

### B. One state in the host

Cleans up the host's half; the runtime keeps its flags.

```rust
enum SlotState {
    Off,
    Starting { generation: u64 },
    Running { rank: u64 },
    RestartDue,
    Failed,
    TurnedOffByCrash,
    Quitting,
}
```

The state stands with the crash times behind one lock that is never held during a call of the gadget. Each step from one state to the next is a pure function that says what to do then, so its rules can be tested as a table, without gadgets or threads. The crash hook only asks "restart or turn off?".

`running`, `restart_due`, `shutting_down`, `start_order` and `launch_rank` go as separate fields. In return, every search takes a short lock per gadget, and much of `lifecycle_tests.rs` is rewritten. Risk medium.

### C. The host asks the runtime

The smallest variant. The trait gets `run_state()`, which the runtime answers from what its slot holds. The host keeps only what it alone knows: the user's switch, the crash count and that the app quits. `running` and `restart_due` go.

It can start beside the old flags, with a check in debug builds that both agree. The price is that a test gadget that lies about its state can hide a bug of the host. Two to four days, risk medium to high, as it changes the same delicate order.

### D. An object for each run

The furthest step. An installed gadget exists as long as the app runs. Each start creates a run, which is thrown away at the stop or the crash.

```rust
trait InstalledGadget {
    fn id(&self) -> &GadgetId;
    // shortcuts, settings defaults, search flags: facts of the manifest
    fn new_run(&self) -> Arc<dyn GadgetRun>; // cheap, compiles nothing
}

/// One run, from the start to the stop or the crash. Never used again.
trait GadgetRun {
    fn start(&self) -> anyhow::Result<()>; // database, compile, guest start
    fn cut(&self);                         // ends this run only
    fn stop(&self, deadline: Instant);
    // search, execute, entries, views, sessions, stats, settings
}

enum SlotState {
    Off,
    Due,                            // before the first start, after a crash
    Starting(Arc<dyn GadgetRun>),
    Running { run: Arc<dyn GadgetRun>, start_order: u64 },
    Quitting(Option<Arc<dyn GadgetRun>>),
}
```

The host creates the run before it starts it, so a cut and a catalog search can reach it during a long start. The way of a crash becomes:

1. A call fails. The run closes itself and reports that it ended, and why.
2. If it is still the current run, the host moves its state to `Due`, or to `Off` after too many crashes. A report of an old run changes nothing.
3. `Due` queues a start, which creates a new run with fresh flags.

`running`, `restart_due`, `crashed`, `starting` and `start_failed` go, with the reset of `abort_requested`, the guess about an empty slot and open windows 1 to 4. A caller can then hold a run that has ended and has to handle its error. Every test gadget changes, and a new ADR amends 0012, 0115 and 0123.

Risk medium to high in the runtime's part, low elsewhere.

## Steps, for variant D

Each leaves `main` working, and it can stop after step 2 or 3 with a gain of its own.

1. Give the host tests one scripted gadget, so the trait changes in one test type (see Relations).
2. Complete the list of cases and write a test for each that reaches its state through calls. They pass on the present code, except those for the open windows, which fail first.
3. Move `GadgetSlot` out of `lib.rs` and replace its flags with the enum (variant B).
4. Move what belongs to one instance into a run object in the runtime (close to variant A). The open windows close here.
5. Split the trait and let the host hold the run.

Step 2 is a condition for every variant, as mistakes here are races that other tests find badly.

## What the reviewers said

- All three would keep the overall architecture and none would do this for its own sake. The open windows alone do not justify it.
- Opus prefers D, before the rules for starting, stopping and crashing change again. Sonnet prefers B, together with the next such change. Fable prefers C, as the first step of the next such change or never.
- Building a gadget with everything it needs is a useful first step for all variants, as it puts the instance and its lane into one function. The state does not make that work simpler, so neither waits for the other.
- It does not touch the gadget API, so it is not tied to version 1.0.

## A small step in the host

A crash could go through the slot's queue like every other change: the hook only counts it and queues "restart" or "off". Then `restart_due` goes, and `enabled` and `running` are written under one lock, so `start_with` needs no special order. Two things would change: a gadget turned off right after a crash starts once more before it stops, and after the last allowed crash the gadget counts as active until the queue gets to it. Risk medium, cases 13 to 16. It was left out of the work on the switch, as variants B, C and D each replace these flags in another way.

## To settle in the design round

1. Is the list of cases complete, and which of them have no test yet?
2. Which variant, and how far: A, B, C, or D in steps?
3. Which open windows must be closed, and which may stay as named gaps?
4. What does each variant do to a search, which today reads one flag per gadget without a lock?

## Tests that hold it today

In `crates/torchsnap-gadget-runtime/src/bridge_tests/`: `a_crash_and_a_disable_at_once_tear_down_at_most_once`, `calls_that_find_the_slot_empty_after_a_crash_are_no_bug`, `a_switch_that_goes_off_before_the_instance_exists_still_cuts_the_start`, `a_cut_after_the_starts_last_guest_call_undoes_the_start`, `a_late_cut_after_the_instance_already_left_answers_the_error_without_an_undo`, `a_search_of_a_starting_gadget_answers_at_once` and their neighbours in `crash_tests.rs`, `start_cut_tests.rs` and `lifecycle_tests.rs`; also `hostile_tests.rs`. For the host: `src/lifecycle_tests.rs` and `src/host_services_tests/lifecycle_tests.rs` in `crates/torchsnap-gadget-host`.

The host's cases have these tests:

- 13: `a_crash_while_the_gadget_still_starts_is_followed_by_a_restart`, `a_crash_right_after_enable_returned_leaves_the_gadget_not_running`
- 14: `a_gadget_turned_off_before_its_restart_stays_off`, `a_gadget_turned_off_and_on_before_its_restart_starts_once`
- 15: `a_crash_during_quit_changes_nothing`, `a_crash_of_a_gadget_the_user_turned_off_records_nothing`
- 16: `starting_a_slot_notes_its_place_and_switching_it_off_clears_it`, `a_restart_takes_a_new_place_in_the_start_order_and_ends_the_start_notes`

Some set `crashed` and `abort_requested` or call `fail_start` directly and have to be rewritten to reach the state through calls. The probe points of `StartProbe` can hold a start where a test needs it.

## Relations

- Relates to: [Fail loudly when the WASM bridge is called while its gadget is disabled](01KNWQ80DHKS7HBVDNMQ5F8E0H-fail-loudly-when-the-wasm-bridge-is-called-while-its-gadget-is-disabled.md), which needs "off" and "crashed" kept apart
- Relates to: [Mutex-poisoning `expect`s turn one panic into a permanent cascade](01KWFZ4KKAQ7SPWNM2NCKET1GE-mutex-poisoning-expect-s-turn-one-panic-into-a-permanent-cascade.md)
- Relates to: [Give the host tests one scripted gadget instead of a type for each behaviour](01M8MKGJDDGRM9FFHTXNDYD8J3-give-the-host-tests-one-scripted-gadget-instead-of-a-type-for-each.md), step 1 of variant D

## Revisit when

The work on the switch in Settings (locked while a gadget starts, left alone after crashes) is on `main`, or another rule for starting, stopping or crashing is about to change.
