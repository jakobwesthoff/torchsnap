---
title: "Give the host tests one scripted native gadget instead of seventeen gadget types"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Give the host tests one scripted native gadget instead of seventeen gadget types

The tests of the gadget host and of the app's adapters implement the `Gadget` and `ErasedSearch` traits by hand seventeen times. Three of those types are already general (`MockGadget`, `RecordingGadget`, `ScriptedGadget`), each in its own file and unknown to the others. The rest add one behaviour each: a start that waits, a start that fails, a crash on demand, a recorded search order, a recorded stamp. One scripted gadget shared through a `test-support` feature covers them.

## Finding

Types that implement `Gadget` in test code (`rg 'impl .*Gadget for'` over `crates/`, 2026-11-29):

- `crates/torchsnap-gadget-host/src/host_services_tests/`, nine: `ShortcutGadget`, `CrashingGadget`, `StampGadget`, `RefreshGadget` (`support.rs`), `GatedStart` (`lifecycle_tests.rs`), `NativeGadget` (`native_views_tests.rs`), `ScriptedGadget`, `FailingStart` (`inline_tests.rs`), `OrderRecorder` (`search_tests.rs`). Together about 575 lines of struct, constructor and the two trait impls.
- `crates/torchsnap-gadget-host/src/tests.rs`: `MockGadget` (62) and `RecordingGadget`, the latter used 96 times in that file.
- `crates/torchsnap-gadget-host/src/lifecycle_tests.rs`: `TestGadget`.
- `crates/torchsnap-app/src/adapters/launcher_tests.rs`: `CommandGadget`, `InlineGadget`, `ViewGadget`, `GatedGadget` (from line 772).
- `crates/torchsnap-app/src/adapters/gadgets_tests.rs`: `ProbeGadget`.

`ScriptedGadget` shows where this wants to go: it already holds an id, prefixes, a queue of answers, a record of what ran, the crash hook and a search gate. `RefreshGadget` and `GatedStart` repeat its gate, `CrashingGadget` and `FailingStart` its hook, `OrderRecorder` and `StampGadget` its record.

## Why it is worth less than it costs

Each type was the shortest way to the next test at the time. The price is that a test reader meets a new gadget type every few hundred lines and has to read its impls to see which defaults it changes, and that a change to `Gadget` or `ErasedSearch` (the search order arrived during the rewrite) is an edit in up to seventeen places.

## Proposal

One `ScriptedGadget` behind the `test-support` feature of `torchsnap-gadget-services` (module `host_api`), where `host_testing.rs` and `views/native_testing.rs` already live: builder calls for the id, the prefixes, the answers per query, a gate on start or on search, a failure or crash at a named step, the views it has, and a record of every call with its arguments (query, order, stamp). The seventeen types become constructor calls. A type stays where it carries real logic of its own, which `NativeGadget` with its two views may.

What would be lost: nothing in coverage.

## Effort and risk

Medium, mechanical, test code only. `host_services_tests/` first, since it holds nine of them. The launcher port todo `01M8MJYPJG7TX3RC12X34V00ZQ` is the same change one layer up; doing both gives the app's adapter tests one fake on each side.

## To assess

- Which of the seventeen need behaviour a script cannot express?
- Does the shared fake belong in `torchsnap-gadget-services` (the trait's crate) or in `torchsnap-gadget-host`?

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium, test code only. Put the shared gadget in the `host_api` test support of `torchsnap-gadget-services` next to `host_testing.rs`.
- Do after or beside 01M8MJYPJG so the adapter tests get one fake on each side.
