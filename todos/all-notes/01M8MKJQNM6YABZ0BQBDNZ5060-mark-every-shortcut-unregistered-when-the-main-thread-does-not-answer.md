---
title: "Mark every shortcut unregistered when the main thread does not answer instead of diffing against the last answered registration"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Mark every shortcut unregistered when the main thread does not answer instead of diffing against the last answered registration

Found in the simplification review of 2026-11-29. The gadget host registers global shortcuts through `ShellServices::register_shortcuts`, which asks the GPUI main thread and gives up after `ASK_TIMEOUT` (2 s). For that timeout the host keeps a copy of the last answered registration, and on a timeout decides per key whether its problem state carries over (unchanged combo) or becomes "may not be registered" (new or changed combo), then runs one extra registration without a signal. The extra registration alone already settles the state a moment later; the per-key carry-over only decides what Settings shows in between.

## Finding

- `crates/torchsnap-gadget-host/src/lib.rs`: the field `last_registered: Mutex<BTreeMap<String, Shortcut>>` (line 976), written on every answered registration (around 1876); `keep_unchanged_shortcut_problems` (line 1915, called at 1891); `enum Registration { Answered, Unanswered }` (line 1008); the `retry_pending`/`is_retry` loop in `run_shortcut_reactor` (from line 1025).
- The only source of `Err`: `crates/torchsnap-app/src/adapters/host_services.rs` (the `ask` at line 266), `main_thread.ask` with `ASK_TIMEOUT` (`crates/torchsnap-app/src/bridge/main_thread.rs:27`), so a main thread that is blocked for 2 s or gone at shutdown.
- Tests: in `host_services_tests/shortcuts_tests.rs`.

## Why it is worth less than it costs

The case is a main thread that does not answer in 2 s while shortcuts are being registered, which is an app that hangs or quits. For the few hundred milliseconds until the retry runs, Settings shows either the old problem of an unchanged key (today) or "may not be registered" for every key (proposal). Nobody reads the shortcut page in that window. The cost is a second copy of the registration state with its lock, a per-key diff, and tests for each branch.

## Proposal

On `Err`, record the error as the problem of every requested key and return `Unanswered`; the reactor's single retry stays and overwrites the state when the main thread answers. Remove `last_registered` and `keep_unchanged_shortcut_problems`. If the retry also gets no answer, Settings keeps showing the error until the next change, as today for new keys.

Alternative: drop the retry too, so a timed-out registration stays visible as a problem until the next shortcut change. Simpler still, but a user who changed nothing would then see a stale problem after a one-off hang.

What is lost: an unchanged key briefly shows "may not be registered" after a hang, until the retry clears it.

## Effort and risk

Small. Check the reactor tests in `host_services_tests/shortcuts_tests.rs` that pin the carry-over; no WIT or docs change beyond the ADR that describes the reactor, if one does (search ADR 0044 (run a gadget's calls on a lane) and `docs/gadget-host.md`, "Global shortcuts", whose last paragraph describes the unanswered case).

## To assess

- Keep the one retry, or drop it as well?

Found by Opus in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Keep the one retry.
- Holds; the only `Err` source is the 2 s `main_thread.ask`. The tests are in `crates/torchsnap-gadget-host/src/host_services_tests/shortcuts_tests.rs` (not the app's adapter file of the same name).
