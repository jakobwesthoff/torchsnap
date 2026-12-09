---
title: "Give the test helpers that are copied between test files one definition each"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Give the test helpers that are copied between test files one definition each

A handful of small test helpers and no-op fakes exist as identical copies in three or four test files, some across crates. The crates already have the places for shared ones: `torchsnap-test-support`, the `test-support` features of the host crates, `torchsnap_base::console::testing`. The copies are short, but a change in what they wrap (the compile cache, the view message channel, a platform trait) has to be made in each.

## Finding

Counted with `rg` over the test files on 2026-11-29:

- `shared_compile_cache(source)`: the same 14 lines (read the wasm, `compile_cache::dir_for`, build a `CachedComponent`, `acquire`) in `crates/torchsnap-gadget-runtime/src/bridge_tests.rs` (line 100), `crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs` (333) and `crates/torchsnap-gadget-host/src/tests.rs` (208). They differ only in how they get a quiet console.
- `next_view_message(messages)`: wait up to ten seconds for the next `ViewMessage`. `torchsnap-gadget-runtime/src/bridge_tests.rs` (1247), `torchsnap-gadget-host/src/host_services_tests.rs` (1715), `torchsnap-gadget-host/src/tests.rs` (2293), and a fourth over another channel type in `torchsnap-app/src/adapters/launcher_tests.rs` (1618).
- `eventually(limit, condition)`: the same polling loop in `bridge_tests.rs` (6489) and `hostile_tests.rs` (115) of one crate.
- `test_runtime()` four times and `test_caps()` three times inside `torchsnap-gadget-runtime` (`bridge_tests.rs`, `interface_gate_tests.rs`, `runtime/cached_component_tests.rs`, `runtime/tests.rs`).
- `make_fifo(path)` in `torchsnap-gadget-services/src/caps/filesystem_tests.rs` (770), `torchsnap-gadget-services/src/caps/command_tests.rs` (2346) and `torchsnap-gadget-services/src/gadget_source/source_tests.rs` (1358).
- A clipboard platform that does nothing: `QuietClipboard` implements `ClipboardPlatform` in `torchsnap-builtin-gadgets/src/clipboard/tests.rs`, `view_tests.rs` and `watcher_tests.rs`, and `NoSystem` again in `torchsnap-gadget-host/src/gadget_loader_tests.rs` (`NoDesktop` in `torchsnap-gadget-host/examples/headless.rs`).
- A key source for the shortcut recorder that does nothing (`pause_hotkeys`, `resume_hotkeys`, `physical_code`, `physical_name`): `torchsnap-ui/src/controls/shortcut_recorder_tests.rs`, `torchsnap-ui/tests/visual/stories/shortcut_recorder.rs`, `torchsnap-app/src/shared/shortcut_section_tests.rs`, `torchsnap-app/src/windows/settings/pages/general_tests.rs`.

Checked again on 2026-12-05: every helper still has its copies, and the line numbers above drifted. Two copies came in since: `shared_compile_cache` in `crates/torchsnap-app/src/test_support/wasm_gadgets.rs` (line 164) and a fourth `QuietClipboard` in `crates/torchsnap-builtin-gadgets/src/clipboard/seeded_tests.rs` (line 12); `interface_gate_tests.rs` and `runtime/tests.rs` hold the `test_runtime` copies.

Opus's todo `01M8MJV85W0VYMK6HHCPJRQNWC` covers the hand-fired timers, and `01M8MJYPJG7TX3RC12X34V00ZQ` the launcher port; they are the same pattern at a larger size.

## Why it is worth less than it costs

Nothing here serves a case; the copies exist because the second test file was written from the first. Each is cheap. Together they are why a change to `CachedComponent::new` or to a platform trait touches four test files that have nothing else to do with it.

## Proposal

- `shared_compile_cache`, `test_runtime`, `next_view_message`: one definition behind `torchsnap-gadget-runtime`'s `test-support` feature (the crate's own tests and `torchsnap-gadget-host` already enable it).
- `eventually`, `test_caps`: one per crate, in a `test_util` module of the runtime's tests.
- `make_fifo`: `torchsnap-test-support`, next to `read_only_dir`.
- The no-op clipboard: a `QuietClipboard` behind a `test-support` feature of `torchsnap-builtin-gadgets`, used by core's tests and the example too.
- The no-op key source: `torchsnap-ui`'s `test_support`, which the app's tests already use.

What would be lost: nothing. A helper behind a feature is visible to dependants' tests, which is the point.

## Effort and risk

Small, mechanical, test code only. Each move can be its own commit.

## To assess

- Is one sweep worth a task, or should this ride along when the files are touched for the fixture and fake todos?

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do, riding along with 01M8MKEGTN, 01M8MJV85W and the fixture work. Effort: small.
- Minor correction: the no-op clipboard in `examples/headless.rs` is `NoDesktop`, a general fake over several traits.
