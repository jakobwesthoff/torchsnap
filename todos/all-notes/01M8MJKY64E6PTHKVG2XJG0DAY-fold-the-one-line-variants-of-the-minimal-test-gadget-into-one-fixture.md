---
title: "Fold the one-line variants of the minimal test gadget into one fixture that takes its behaviour from the test"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling]
---
# Fold the one-line variants of the minimal test gadget into one fixture that takes its behaviour from the test

The runtime's tests load 38 committed wasm fixtures, 34 of them crates of their own with a `Cargo.toml`, a `Cargo.lock`, a manifest, a README and a build directory. At least seven are copies of `minimal-gadget` that differ in one function body, and five of those have a single user. Every change of the WIT world rebuilds and recommits all of them. One fixture that reads the wanted misbehaviour from a setting or from the query would replace the copies.

## Finding

`crates/torchsnap-gadget-runtime/tests/fixtures/` (223 tracked files, 4513 lines of Rust in `*/src/`, 21 MB):

- 24 fixtures call `wit_bindgen::generate!` directly and repeat the same skeleton: the lifecycle, query, gadget-events and `ui::Guest` impls with no-op bodies. 16 of them carry the same "the fixture has no views" block of `ui::Guest`.
- The header of these seven says "Variant of `minimal-gadget`", and a diff against `minimal-gadget/src/lib.rs` (143 lines) shows only the renamed struct, the header comment and one body:
  - `failing-enable-gadget` (133 lines): `enable()` returns `Err`. 5 mentions in the tests.
  - `trapping-execute-gadget` (127): `execute()` panics. 4 mentions.
  - `describe-trap-gadget` (122): `describe()` panics. 1 mention.
  - `first-update-fails-gadget` (128): the first `update` returns `Err`. 1 mention.
  - `first-update-wakes-gadget` (137): the first `update` sets `wake_gadget`. 1 mention.
  - `trapping-calls-gadget` (164): counts enables and traps on chosen calls. 9 mentions.
  - `sql-transaction-gadget` (188).
- More single-user fixtures: `bad-prefix-gadget`, `bad-views-gadget`, `events-only-gadget`, `no-lifecycle-gadget`, `changed-lifecycle-gadget`, `changed-type-gadget`, `loop-at-enable` (one mention each outside the fixtures, counted with `rg` over `crates/` and `gadgets/`).
- The repository already has the other shape: `bounds-gadget` picks its misuse by the query keyword, by the action name and by a settings change (`LOOP_ENABLE`), and 18 test sites share that one file.
- `just build-test-fixtures` (`just/gadgets.just`) loops over the directories and runs one `cargo build --release` per crate, each outside any workspace, so each resolves and compiles `wit-bindgen` or the SDK into its own `target/`. `tools/checks/l10-gates.sh` in the Linux logbook notes that these build directories took about 7 GB of the build tmpfs and had to run apart from the workspace build.
- On `gpui-rewrite`, 8 commits rebuilt fixtures and changed 142 `.wasm` files between them (`git log main..gpui-rewrite --numstat -- '.../fixtures/*/*.wasm'`). Each such commit is binary noise in review, and todo `01M83VDFJB734WR64Y9NVPKGXT` records that the bytes also differ per worktree path.
- `loop-at-start` is `minimal_gadget.wasm` edited by hand in WAT; its README says to redo that by hand after every WIT change of `minimal-gadget`.

## Why it is worth less than it costs

Each copy serves one host path: "enable failed", "describe trapped", "first update failed". The path matters and the test stays. What does not pay is one crate per path. A WIT change costs an edit in up to 24 copies of the same skeleton (the `update` loop, the `QueryResponse` literal, the `ui::Guest` stub), 34 cargo builds, and a commit of dozens of binaries. A new host path that needs a misbehaving guest costs a new crate of about 130 lines plus manifest, README and lock file, where one `match` arm would do.

## Proposal

One raw fixture, `faults-gadget` or `minimal-gadget` itself, that misbehaves on request, the way `bounds-gadget` does:

- the fault comes from something the test already controls before the call: a setting written to the gadget's store before `enable` (for faults in `enable`, `describe` and the first `update`), the action name or the query text for the rest;
- `failing-enable`, `describe-trap`, `first-update-fails`, `first-update-wakes`, `trapping-execute` and `trapping-calls` become arms of it; `minimal` stays the no-fault default.

Second step, independent of the first: put the remaining fixture crates into one cargo workspace under `tests/fixtures/` with one `Cargo.lock` and one `target/`, and move the shared skeleton into a small `fixture-support` crate or macro. `build-test-fixtures` then is one `cargo build --release --workspace` plus the copy loop.

Left alone: the hand-made WAT fixtures for API versions (`old-api`, `newer-api`, `previous-api`) and the fixtures that must lack an export (`lifecycle-only`, `no-lifecycle`, `events-only`, `query-only`), since a missing export cannot be a runtime switch. `collection-plain-gadget` also stays apart, because the name-section test reads what its build links.

What would be lost: the guarantee that a fault fixture contains nothing but the fault. A fixture with switches could misbehave through the switch code itself. `bounds-gadget` shows the risk is small. A fault in `enable` needs a channel that exists before `enable` runs; if no setting or manifest value reaches the guest that early, those two fixtures stay separate crates.

## Effort and risk

Medium. No product code. About 20 test sites change the fixture name and add the line that sets the fault. Check: the runtime's tests still pass, `interface_gate_tests::every_committed_fixture_but_the_frozen_ones_imports_only_the_hosts_track` still walks the right files, the API corpus step in `just/gadgets.just` (it copies every fixture manifest into `gadgets/released-api/`) and the READMEs.

## To assess

- Can a test hand the guest a value before `enable` (settings store, manifest field), or do the enable-time faults need their own fixture?
- Is the one-workspace step wanted on its own? It removes the 7 GB of build directories and most of the build time without touching a test.
- Should the fixtures that link the SDK (10 crates, 500 to 880 KB each) be looked at the same way: `collection`, `views`, `async-view`, `bad-views` are all small SDK gadgets with one view each.

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: medium.
- Holds. Do the second step first: one cargo workspace for the fixtures with a shared skeleton crate removes the 7 GB of build directories and most of the rebuild time without touching a test. The fault switch per fixture (the first step) then follows, starting with the faults that a query or action name can select; the enable-time faults need a channel before `enable` and may stay apart.
- 01M8MK6N02 removes two fixtures (old-api, newer-api) and adds the `api` line to the rest; do it before. 01M8MK8F9A's `test_fixture_crates.py` loses its subject with the workspace.
