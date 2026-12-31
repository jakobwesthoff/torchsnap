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

- `shared_compile_cache(source)`: the same 14 lines (read the wasm, `compile_cache::dir_for`, build a `CachedComponent`, `acquire`) in `crates/torchsnap-gadget-runtime/src/bridge_tests/support.rs`, `crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs` (333) and `crates/torchsnap-gadget-host/src/tests.rs` (208). They differ only in how they get a quiet console.
- `next_view_message(messages)`: wait up to ten seconds for the next `ViewMessage`. `torchsnap-gadget-runtime/src/bridge_tests/support.rs`, `torchsnap-gadget-host/src/host_services_tests/views_tests.rs`, `torchsnap-gadget-host/src/tests.rs`, and a fourth over another channel type in `torchsnap-app/src/adapters/launcher_tests.rs`.
- `view_calls(collector)`: the targets of the console records of the calls into view sessions, without `gadget.ui.describe`. The same lines in `torchsnap-gadget-host/src/host_services_tests/views_tests.rs` and `torchsnap-app/src/adapters/launcher_tests.rs`.
- `eventually(limit, condition)`: the same polling loop in `bridge_tests/limits_tests.rs` and `hostile_tests.rs` (115) of one crate.
- `test_runtime()` four times and `test_caps()` three times inside `torchsnap-gadget-runtime` (`bridge_tests/support.rs`, `interface_gate_tests.rs`, `runtime/cached_component_tests.rs`, `runtime/tests.rs`).
  `ProvisionedCaps` derives `Default`, so a copy that grants little needs no shared definition: a literal with `..Default::default()` does.
- `make_fifo(path)` in `torchsnap-gadget-services/src/caps/filesystem_tests.rs`, `torchsnap-gadget-services/src/caps/command/child_tests.rs` and `torchsnap-gadget-services/src/gadget_source/source_tests.rs`.
- A clipboard that does nothing: `NoClipboard` implements `SystemClipboard` in `torchsnap-gadget-host/src/gadget_loader_tests.rs`, `NoDesktop` in `torchsnap-gadget-host/examples/headless.rs`. The clipboard gadget's own tests share one `FakeClipboard` (`torchsnap-builtin-gadgets/src/clipboard/test_rig.rs`).
- A key source for the shortcut recorder that does nothing (`pause_hotkeys`, `resume_hotkeys`, `physical_code`, `physical_key`): `torchsnap-ui/src/controls/shortcut_recorder_tests.rs`, `torchsnap-ui/tests/visual/stories/shortcut_recorder.rs`, `torchsnap-app/src/shared/shortcut_section_tests.rs`, `torchsnap-app/src/windows/settings/pages/general_tests.rs`.
- Waiting for a thread with a limit (added 2026-12-26): in crates that ban `Receiver::recv_timeout` in `clippy.toml`, each such wait in a test carries an `#[expect(clippy::disallowed_methods, reason = "...")]` of four lines, for example five in `crates/torchsnap-app/src/file_log_tests.rs`. A script found at least 16 sites.

GPUI input helpers, counted by function body on 2026-12-26 in `torchsnap-ui` and `torchsnap-app`:

- click on a debug selector: 11 definitions (`click_selector` in `torchsnap-ui/src/controls/testing.rs`; `click` in the tests of welcome, update, settings, general page, developer page, host pages, gadget source, page view, view items and console). Some run until parked afterwards and some do not.
- key down and key up of one keystroke: `press_and_release` five times (row confirm, view session, settings, update, install) and the same body as `press` in console, welcome and `controls/testing.rs`. Two of them do not park. Other `press` helpers use `simulate_keystrokes` under the same name.
- `settle`: 11 functions with different bodies: advance the settings quiet period (5), or run 1 or 3 frames (6).
- `redraw` by `window.refresh()`: 6 identical.

`controls/testing.rs` already has some of these but is `pub(crate)`, so the app copies them.

Checked again on 2026-12-05: every helper still has its copies, and the line numbers above drifted. One copy came in since: `shared_compile_cache` in `crates/torchsnap-app/src/test_support/wasm_gadgets.rs` (line 164); `interface_gate_tests.rs` and `runtime/tests.rs` hold the `test_runtime` copies.

Opus's todo `01M8MJV85W0VYMK6HHCPJRQNWC` covers the hand-fired timers, and `01M8MJYPJG7TX3RC12X34V00ZQ` the launcher port; they are the same pattern at a larger size.

## Why it is worth less than it costs

Nothing here serves a case; the copies exist because the second test file was written from the first. Each is cheap. Together they are why a change to `CachedComponent::new` or to a platform trait touches four test files that have nothing else to do with it.

## Proposal

- `shared_compile_cache`, `test_runtime`, `next_view_message`: one definition behind `torchsnap-gadget-runtime`'s `test-support` feature (the crate's own tests and `torchsnap-gadget-host` already enable it).
- `eventually`, `test_caps`: one per crate, in a `test_util` module of the runtime's tests.
- `make_fifo`: `torchsnap-test-support`, next to `read_only_dir`.
- The no-op clipboard: a fake behind the `test-support` feature of `torchsnap-builtin-gadgets`, used by the tests of `torchsnap-gadget-host` and the example.
- The no-op key source: `torchsnap-ui`'s `test_support`, which the app's tests already use.
- `torchsnap_ui::test_support::input` with `click(cx, selector)`, `press(cx, key)`, `redraw(cx)` and `settle_frames(cx, n)`; the app's quiet period wait stays in the app as `settle_quiet`. The two variants that do not park need a look: either they keep a name that says so or their tests are shown to pass with parking.
- The bounded wait: `receive(&receiver, limit)` in `torchsnap-test-support`, which panics with a clear message when nothing arrives. That crate has no `clippy.toml`, so the helper needs no exception. The bans on `thread::sleep` and on `recv` without a limit stay in force in tests.

What would be lost: nothing. A helper behind a feature is visible to dependants' tests, which is the point.

## Effort and risk

Small, mechanical, test code only. Each move can be its own commit.

## To assess

- Is one sweep worth a task, or should this ride along when the files are touched for the fixture and fake todos?

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do, riding along with 01M8MKEGTN, 01M8MJV85W and the fixture work. Effort: small.
- Minor correction: the no-op clipboard in `examples/headless.rs` is `NoDesktop`, a general fake over several traits.
