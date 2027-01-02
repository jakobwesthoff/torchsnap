---
title: "Give the host tests one scripted gadget instead of a type for each behaviour"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, testing]
---
# Give the host tests one scripted gadget instead of a type for each behaviour

The tests of the gadget host and of the app's adapters implement the `Gadget` trait by hand, one type for each behaviour a test needs. Some of those types are already general (`MockGadget`, `RecordingGadget`, `ScriptedGadget`), each in its own file and unknown to the others. The rest add one behaviour each: a start that waits, a start that fails, a crash on demand, a recorded search order, a recorded stamp. One scripted gadget shared through a `test-support` feature covers them.

## Finding

The types are listed by `rg 'impl .*Gadget for' crates/torchsnap-gadget-host crates/torchsnap-app` (2026-12-31). Most are in the tests of `crates/torchsnap-gadget-host/src/` and its `test_support/`, which also holds `MockGadget` and `RecordingGadget`, and among the gadgets of the app's adapter tests.

`ScriptedGadget` (`search/inline_view_tests.rs`) shows where this wants to go: it already holds an id, a queue of answers, a record of what ran, the crash hook and a search gate. `RefreshGadget` and `GatedStart` repeat its gate, `register_crasher` keeps a crash hook as it does, and `OrderRecorder` and `StampGadget` repeat its record.

## What the many types cost

Each type was the shortest way to the next test at the time. The price is that a test reader meets a new gadget type every few hundred lines and has to read its impl to see which defaults it changes, and that a change to `Gadget` is an edit in every one of them.

## Proposal

One `ScriptedGadget` behind the `test-support` feature of `torchsnap-gadget-services` (module `host_api`), where `host_testing.rs` already lives: builder calls for the id, the prefixes, the answers per query, a gate on start or on search, a failure or crash at a named step, and a record of every call with its arguments (query, order, stamp). These types become constructor calls. A type stays where it carries real logic of its own, which `SettingsPageGadget` (`settings_page_tests.rs`) may.

What would be lost: nothing in coverage.

## Effort and risk

Medium, mechanical, test code only. The gadget host first, since it holds most of them. `FakeLauncher` in `crates/torchsnap-app/src/test_support/launcher.rs` is the same change one layer up and shows a form that works: defaults that do nothing, closures for what a test scripts, recorded calls.

## To assess

- Which of the types need behaviour a script cannot express?
- Does the shared fake belong in `torchsnap-gadget-services` (the trait's crate) or in `torchsnap-gadget-host`?

## Assessment (2026-11-30)

- Verdict: do. Effort: medium, test code only. Put the shared gadget in the `host_api` test support of `torchsnap-gadget-services` next to `host_testing.rs`.
- Do after or beside 01M8MJYPJG so the adapter tests get one fake on each side.
