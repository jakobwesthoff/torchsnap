---
title: "Hold the state of a WASM gadget's instance as one value"
kind: refactor
component: gadget-host
status: needs-discussion
horizon: someday
origin: review
tags: [cleanup, simplification, concurrency]
---
# Hold the state of a WASM gadget's instance as one value

Whether a WASM gadget is off, starting, running or crashed is spread over five locks and five flags in the bridge. Two reviewers in the cleanup review of 2026-12-26 found this independently and proposed different shapes. The code and its comments were read with care for the races below, but nothing was tried.

## Today

`InstanceSlot` in `crates/torchsnap-gadget-runtime/src/bridge.rs` holds the locks `instance`, `lane`, `prefixes`, `views` and `published`, and the flags `crashed`, `starting`, `start_failed`, `abort_requested` and `search_owed`. Most combinations cannot occur, and long comments explain the order in which the flags must be written and read.

`ensure_instance` holds the lock on `instance` while it compiles and instantiates the component. So `begin_shutdown`, `abort_start` and `abort_calls` can wait for a compile, although they want to stop it. A comment in `enable` names two windows that are open today: a search that reaches an instance a turn-off just stopped counts as a crash, and a late cut can hit the gadget's own `disable`.

## The races the present shape prevents

A new shape must keep every one of these:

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
11. `set_host_notes` can come while an instance is built. Either the instance gets the notes when it is built or right after.
12. After a crash and the turn-off that follows, late calls still read "crashed" and are not reported as a bug.
13. During a start the lane already takes setting changes.

The lifecycle lock in the host's slot already keeps two starts, or a start and a turn-off, apart.

## Proposal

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

A cut and the step from `Starting` to `Running` both happen under the one lock. That closes the two open windows, and a quit no longer waits for a compile. With races 1, 2 and 8 the swap looks at the phase it replaces.

## Decisions

- 2026-12-27: not now, but the todo stays. The spread state is unclean, and Jakob wants to look again later at one summary value, together with extensive tests.

## To decide when it comes back

1. **One phase value, as above (recommended).** It replaces four locks and three flags and closes the two windows. The price is a careful rewrite of the most delicate file of the runtime, for about 60 lines less.
2. **One atomic value for the three flags** `starting`, `start_failed` and `crashed`. Small, and most comments about the order of writes go. The five locks, the wait for a compile and the two windows stay.
3. **Leave it.** It works, and its tests are thorough.

I recommend 1, but not as a task of its own. Do it when work on starting or stopping gadgets touches this code anyway, and after the fields that bridge and slot both hold are cleaned up. The gain is the closed windows; the shorter code alone would not pay for the risk.

## The tests that hold it

In `bridge_tests.rs`: `a_crash_and_a_disable_at_once_tear_down_at_most_once`, `calls_that_find_the_slot_empty_after_a_crash_are_no_bug`, `a_switch_that_goes_off_before_the_instance_exists_still_cuts_the_start`, `a_cut_after_the_starts_last_guest_call_undoes_the_start`, `a_late_cut_after_the_instance_already_left_answers_the_error_without_an_undo`, `a_search_of_a_starting_gadget_answers_at_once` and their neighbours; also `hostile_tests.rs`. Some set `crashed` and `abort_requested` or call `fail_start` directly and have to be rewritten to reach the state through calls.

Write a test for each of the two open windows first and see it fail. The probe points of `StartProbe` can stop a start where that needs it.

The rewrite starts with the tests, not with the type: every race in the list above gets a test that reaches its state through calls and passes on the present code, except the two open windows, whose tests fail first. Only then does the shape change, with those tests unchanged.

Effort: large.

## Relations

- Depends on: [Keep each value of a WASM gadget once in the bridge and split `bridge.rs`](01MAT291R11QCA7TEC7R0W52SG-keep-each-value-of-a-wasm-gadget-once-in-the-bridge-and-split-bridge-rs.md)
- Relates to: [Fail loudly when the WASM bridge is called while its gadget is disabled](01KNWQ80DHKS7HBVDNMQ5F8E0H-fail-loudly-when-the-wasm-bridge-is-called-while-its-gadget-is-disabled.md), which needs "off" and "crashed" kept apart
- Relates to: [Mutex-poisoning `expect`s turn one panic into a permanent cascade](01KWFZ4KKAQ7SPWNM2NCKET1GE-mutex-poisoning-expect-s-turn-one-panic-into-a-permanent-cascade.md)

## Revisit when

Work on starting, stopping or crashing gadgets touches `InstanceSlot`, or one of the two open windows shows up in use.
