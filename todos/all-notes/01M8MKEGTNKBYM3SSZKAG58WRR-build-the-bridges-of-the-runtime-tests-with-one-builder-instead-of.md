---
title: "Build the bridges of the runtime tests with one builder instead of forty constructor functions"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Build the bridges of the runtime tests with one builder instead of forty constructor functions

`bridge_tests/` of the gadget runtime defines 39 functions whose name contains `bridge` (40 on 2026-11-29), and about 28 of them spell out the same seven-argument call of `WasmGadgetBridge::new` after the same four lines that open the fixture. Each exists because one input differs: the fixture, the time limits, the console, the capabilities, a probe, a crash hook, an edited manifest. A builder with those seven knobs would replace them, and a test would say which knob it turns.

## Finding

`crates/torchsnap-gadget-runtime/src/bridge_tests/` (7492 lines and 247 tests on 2026-12-05, then in one file):

- `WasmGadgetBridge::new(manifest, runtime, console, source, dir, compile_cache, caps)` appears 29 times, `DirectorySource::open(...)` 32 times (2026-12-05; 28 and 31 on 2026-11-29).
- The constructors, by what they vary:
  - fixture only: `test_bridge`, `enabled_bridge`, `enabled_views_bridge`, `enabled_trapping_calls`, `catalog_bridge`, `requests_bridge`, `async_bridge`, `async_bridge_in`;
  - capabilities: `test_bridge_with_caps`, `collecting_bridge_with`, `bridge_with_sql`, `sql_transaction_bridge`, `sql_transaction_bridge_migrating`, `sql_transaction_bridge_on`;
  - console that collects: `collecting_bridge`, `test_bridge_collecting`, `catalog_bridge_probed`, `migrating_bridge`, `noted_bridge`;
  - limits: `looping_bridge`, `cutting_bridge`, `cutting_bridge_under`, `cutting_bridge_configured`, `cutting_views_bridge`, `views_bridge_under`, `bridge_whose_migrations_are_cut_by`;
  - probe or held lane: `bridge_behind_a_busy_lane`, `bridge_behind_a_long_direct_search`, `bridge_behind_a_direct_search`, `bridge_whose_start_loops`, `bridge_whose_start_ends_with`;
  - manifest text: `bridge_with_manifest`, `bridge_with_manifest_extra`, `bridge_declaring_api`, `bridge_describing_rq`, `async_bridge_edited`;
  - crash hook: `crashing_bridge`, `looping_bridge`.
- Three samples side by side (`collecting_bridge_with` at line 2208, `looping_bridge` at 3703, `catalog_bridge_probed` at 3972 on 2026-12-05) are 25 to 30 lines each and differ in two or three of them.
- `hostile_tests.rs`, `runtime/tests.rs`, `runtime/cached_component_tests.rs`, `tests/bundled_gadget_wasm.rs` and `torchsnap-gadget-host/src/tests.rs` build bridges the same way again, with their own copies of `test_runtime`, `test_caps` and `shared_compile_cache` (todo `01M8MKBGB428W16GTGBCCA9V0A`).

## Why it is worth less than it costs

No case is served by the repetition. A reader of a test has to open the constructor to learn what is special about its bridge, and the names do not line up (`cutting_bridge_under` against `views_bridge_under` against `bridge_whose_migrations_are_cut_by`). A change of the constructor's signature is an edit in 28 places of one file.

## Proposal

A test builder in the runtime's test code, for example:

    TestBridge::fixture("bounds-gadget")
        .limits(GuestLimits { quick: ms(100), long: ms(300), ..default })
        .collecting()        // returns the collector with the bridge
        .probed()            // returns the probe
        .caps(caps)
        .manifest_edit(|text| ...)
        .crash_hook(...)
        .enabled()

It owns the temporary directory unless the test passes one. The forty functions shrink to the few that add real behaviour after construction (`bridge_behind_a_busy_lane` holds a lane call). Put it behind the crate's `test-support` feature so `torchsnap-gadget-host`'s tests and `bundled_gadget_wasm.rs` use it too.

What would be lost: nothing in coverage. The tests keep their bodies; only the first lines change.

## Effort and risk

Medium: one file of 7000 lines touched in about 150 places, mechanically. Do it in steps by group (limits, console, caps), with the suite green after each. Best done together with the fixture todo `01M8MJKY64E6PTHKVG2XJG0DAY`, which renames fixtures in the same lines.

## To assess

- Is the churn in the largest test file acceptable while implementation agents still edit it? If not, add the builder now, use it for new tests, and convert the rest when the file is quiet.

Found by Fable in the review of 2026-11-29 (tests).

## Also found by Opus

I read the bodies of the bridge tests independently and agree that the constructors are the one real cost. What I add:

- Past their first lines the bodies are in good shape. Shared assertions already exist and are used (`assert_turned_off` with the `a_trap_turns_the_gadget_off(call)` wrapper behind four one-line tests from about line 3390, `assert_start_was_cut`, `assert_refresh_asked`, `assert_no_more_ticks`), and only one real `std::thread::sleep` is left (line 6602, inside `eventually`). The builder therefore changes the setup and nothing else, which keeps the churn mechanical.
- The bridge tests barely repeat the lane's tests. I compared the 240 function names of the bridge tests with those of `runtime/lane_tests.rs` and `runtime/lane_sessions_tests.rs`, and the only behaviour pair is `open_then_update_then_close_reach_the_gadget_in_order` against `open_then_update_then_close_reach_the_target_in_order`, where the bridge test adds the real guest. So I found nothing to delete next to the builder.
- The knobs the builder needs come from what the constructors vary: fixture, `GuestLimits`, console (quiet or collecting), caps, manifest edit, crash hook, enabled or not. I would leave out the probe and the held-lane variants (`bridge_behind_a_busy_lane`, `bridge_whose_start_loops`). They do work after construction and read better as functions that take a built bridge.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium. Fewer than 40 real constructors (some matches are helpers), the 28 calls hold.
- Take Opus's scope (leave the probe and held-lane variants as functions over a built bridge). Do it with 01M8MJKY64, which renames fixtures in the same lines, and with 01M8MKBGB4's shared `test_runtime`, `test_caps`, `shared_compile_cache`.
