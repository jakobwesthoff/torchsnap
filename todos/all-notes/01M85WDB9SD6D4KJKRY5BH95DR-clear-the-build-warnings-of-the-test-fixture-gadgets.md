---
title: "Clear the build warnings of the test fixture gadgets"
kind: chore
component: gadget-host
origin: implementation
tags: [testing]
---
# Clear the build warnings of the test fixture gadgets

Building the test fixtures (`just build-test-fixtures`) prints warnings
that predate the U7 work of 2026-11-23 (seen in its lockstep runs, present
at gpui-rewrite 18a15525):

- `assets-gadget`: unused variable `request` in `fn answer(request:
  QueryRequest)` (`src/lib.rs:49`).
- `async-view-gadget`, `bad-views-gadget`, `collection-gadget`,
  `collection-plain-gadget`: unused `use torchsnap_gadget_sdk::model;`
  (`src/lib.rs:13`).
- `views-gadget`: unused `use torchsnap_gadget_sdk::model;`
  (`src/lib.rs:15`).

The fixtures live under `crates/torchsnap-core/tests/fixtures/`. Fix the
sources, rebuild the fixture wasm, and consider letting the fixture build
fail on warnings so new ones do not pile up.
