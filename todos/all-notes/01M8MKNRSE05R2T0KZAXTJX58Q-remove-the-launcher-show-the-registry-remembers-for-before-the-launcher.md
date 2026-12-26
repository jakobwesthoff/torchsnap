---
title: "Remove the launcher show the registry remembers for before the launcher registered"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Remove the launcher show the registry remembers for before the launcher registered

The window registry keeps a flag, `show_when_registered`, for a show of the launcher that arrives before the launcher's controls are registered, and runs that show at registration. In the running app no show can arrive in that gap: the whole start runs in one synchronous call on the main thread. Two of the three callers of the remembering function reach the main thread through a queue that is drained only after that call returns, and the third runs in a start step after the launcher registered.

## Finding

- `crates/torchsnap-app/src/shell/registry.rs`: `Registry::show_when_registered`, `register_launcher_control` running the remembered show, `show_launcher_when_ready` with the comment "The hotkey and the control channel can fire during start, before the launcher window is registered, and neither should lose the show."
- Three callers (read on 2026-12-26):
  - `ControlHost::show` (`crates/torchsnap-app/src/adapters/control_host.rs`), through `self.ask(..)`, which posts a job to `MainThread`'s queue (`bridge/main_thread.rs`). A foreground task drains the queue, and a foreground task runs only when the main thread is back in its run loop.
  - `single_instance::deliver_to` (`crates/torchsnap-app/src/single_instance.rs`), for a second start with `--show-launcher`. `platform.rs` posts it to the same queue (`on_launch`).
  - `single_instance::start_with`, for `--show-launcher` on the first start. It runs in the `command_line` step, which `start::run` calls after `windows`.
- `start::run` (`start.rs`) is one synchronous function called from GPUI's run closure (`main.rs`). The control server starts in the `core` step and the launcher registers in the `windows` step of the same call, so no queued job runs between them.
- The hotkey does not use the flag at all: `actions::show_launcher` (`actions.rs:102-106`) and the tray (`tray.rs:270-273`) read `launcher_control` and do nothing without it. The other control commands answer "the launcher is not ready yet" (`control_host.rs`, around line 149).
- If the core does not start, the launcher never registers and the process ends.

## Why it is worth less than it costs

The flag serves an ordering that the start cannot produce. It costs little code (about 15 lines and its tests in `adapters/control_host_tests.rs`, from line 269), but it states a race in a comment that a reader then has to disprove, and it makes `show` the one control command that behaves differently from `hide`, `toggle` and `dismiss` before the launcher exists.

## Proposal

`ControlHost::show` uses `with_launcher` like its siblings. The two callers in `single_instance.rs` show the launcher through `launcher_control`, as `actions::show_launcher` does, and the doc comment of `deliver_to` ("a show waits for it") changes with them. `show_when_registered` and `show_launcher_when_ready` go.

What it loses: if the start ever becomes asynchronous between the control server and the launcher's registration, an early `show` answers "the launcher is not ready yet" and the test driver retries, as it already must for `status`.

## Effort and risk

Small. Check the app tests that start the binary and call `show` at once (`crates/torchsnap-app/tests/`): they wait for `ready` in `status` first, or need to.

## To assess

- Does any test rely on a `show` sent before `ready`? If the isolated test instance of ADR 32 does, keep the behaviour there by waiting in the driver.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds (it had one caller then; the two in `single_instance.rs` came on 2026-12-11 and do not change the argument); the one product test that shows first (`tests/control.rs`) waits for `ready`, so it does not depend on the flag.
