---
title: "Clear the build warnings of the test fixture gadgets"
kind: chore
component: gadget-host
origin: implementation
tags: [testing]
---
# Clear the build warnings of the test fixture gadgets

Building the test fixtures (`just build-test-fixtures`) printed warnings
that predate the U7 work of 2026-11-23 (seen in its lockstep runs, present
at gpui-rewrite be7a2a33). The unused `use torchsnap_gadget_sdk::model;`
lines of `async-view-gadget`, `bad-views-gadget`, `collection-gadget`,
`collection-plain-gadget` and `views-gadget` are gone (checked 2026-12-01;
the commit that removed them is not identified and predates `cff0b20f`).
One warning remains:

- `assets-gadget`: unused variable `request` in `fn answer(request:
  QueryRequest)` (`src/lib.rs:48`).

The fixtures live under `crates/torchsnap-gadget-runtime/tests/fixtures/`. Fix the
source, rebuild the fixture wasm, and consider letting the fixture build
(`build-test-fixtures` in `just/gadgets.just`) fail on warnings so new
ones do not pile up; it does not fail on them today.
