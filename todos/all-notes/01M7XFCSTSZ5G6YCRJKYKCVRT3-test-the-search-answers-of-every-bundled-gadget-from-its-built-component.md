---
title: "Test the search answers of every bundled gadget from its built component"
kind: chore
component: gadgets
origin: implementation
tags: [gpui-rewrite, testing]
---
# Test the search answers of every bundled gadget from its built component

Found by step U3 of the gadget rebuild at its step C6 (2026-11-20), when
it added search tests to `crates/torchsnap-core/tests/bundled_gadget_wasm.rs`.
That harness loads a bundled gadget's built `.wasm` through the host's
bridge, but it can enable only some of them, so the search rows of
emoji-picker, awake, open-url and bangs are pinned only by the SDK and
`ui_tree` tests and by each gadget's own `testing::search` tests, never
from the component that ships.

## Scope

- The harness's `provision` builds the opener, HTTP, clipboard, SQL,
  website metadata and settings caps and skips every other request. It
  provisions no frecency, filesystem or command cap: emoji-picker asks
  for `frecency`, awake for `[permissions.filesystem]` and
  `[[permissions.command]]` (their `manifest.toml`).
- Per the U3 report, open-url cannot be enabled there either, and the
  bangs search needs a downloaded `bang.json`; find out what each needs.
- Give the harness test doubles for the missing caps (a frecency store,
  a filesystem root and a command backend that answer from the test),
  and a bang database for bangs, then add search tests for the four
  gadgets next to the calculator's.

## Done when

- Each gadget listed in `gadgets/bundled.toml` has at least one search
  test in `bundled_gadget_wasm.rs` that runs its built component.
