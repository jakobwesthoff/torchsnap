---
title: "Make a missing gadget build fail the bundled gadget harness instead of skipping"
kind: chore
component: gadgets
impact: low
origin: idea
tags: [gpui-rewrite, testing]
---
# Make a missing gadget build fail the bundled gadget harness instead of skipping

Raised while planning the search pins of the bundled gadgets (2026-11-20). `crates/torchsnap-core/tests/bundled_gadget_wasm.rs` passes every test whose gadget has no build, so a check script can pass with zero pins run. An environment variable that turns the skip into a failure would let a script that builds the gadgets first insist that the pins ran.

## Context

- `with_enabled_gadget` (around line 97) asks `built_gadget` for `target/bundled-gadgets/<id>.torchsnap` or `gadgets/target/wasm32-wasip2/release/<wasm>`. With neither present it prints `skipping <id>: no build found` with `eprintln!` and returns, so the test passes.
- libtest captures the output of passing tests, so the note shows only with `-- --show-output`.
- `cargo test` builds no gadget, and `just fullcycle` (`just/quality.just`, recipe `fullcycle`: fmt-check, lint, check, test, bundle-smoke) runs the tests before `bundle-smoke` stages any gadget. On a checkout without a gadget build, fullcycle's run of this file skips every test.
- The search pins add a second skip of the same kind: the bangs pin of the bundled bang list runs only when `gadgets/bangs/assets/bang.json` exists (gitignored, fetched by `just ensure-bang-data`).

## Proposal

An environment variable, for example `TORCHSNAP_REQUIRE_GADGET_BUILDS=1`, makes each skip a panic that names what is missing and how to build it. Without the variable the file behaves as today.

## Open questions

- Which recipes set it. `fullcycle` would have to build the gadgets (and fetch `bang.json`) before `just test`, which adds a gadget build to every run.
- Whether the variable also covers the missing `bang.json` skip, or only missing gadget builds.

## Done when

- With the variable set and no build present, the harness fails and names the missing gadget; without it, it skips as today.
- A test or a recorded run shows both outcomes.

## Relations

- Relates to: [Test the search answers of every bundled gadget from its built component](01M7XFCSTSZ5G6YCRJKYKCVRT3-test-the-search-answers-of-every-bundled-gadget-from-its-built-component.md), adds the skipping tests this policy covers
