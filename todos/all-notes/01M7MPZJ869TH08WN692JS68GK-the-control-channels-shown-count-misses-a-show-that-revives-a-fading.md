---
title: "The control channel's shown count misses a show that revives a fading launcher"
kind: bug
component: ui
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, testing]
---
# The control channel's shown count misses a show that revives a fading launcher

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O2-6, at `542da996`). Since the fade of ADR 0097, a show that arrives during the 100 ms fade-out revives the window and is not counted, but `status.shownCount` is documented as how often the launcher was shown, for scripts that wait for a higher value. The end-to-end show/hide test likely fails since the fade merged; nobody noticed because no gate runs it.

## Problem

`adapters/control_host.rs` (around 221-224) reports `shown_count` as `registry::created_count(WindowId::Launcher)` (`shell/registry.rs` around 74-76: "for the launcher is how often it was shown"). The revive branch (around 216-248) returns before `count_creation` (called only for new windows, around 285 and 291); a registry test (around line 902) asserts `created_count == 1` after a revive by design. `docs/control-api.md` (around line 194) promises the counter rises per show. The control channel reports the launcher hidden at once on hide. `crates/torchsnap-app/tests/control.rs` (around 324-346) does hide, show, dismiss, toggle and asserts `shownCount == 3`; with IPC round trips well under 100 ms and reduce motion off, the re-shows are revives and the count stays 1. The last test-control runs in the rewrite logbook date from 2026-11-15, before the fade merged on 2026-11-16 (`db31ae1d`, `f59d643d`). Read in the code; the test outcome is a hypothesis until `just test-control` runs (2026-11-17).

## Impact

ADR 0083's harness and any script that waits for a higher shown count after hide and show hang until timeout or fail depending on whether the show lands inside the fade. `tools/update-rehearsal` (around line 428) uses the same counter, only for the first show.

## Suggested fix

Count shows, not windows: a show counter incremented on every successful presentation, also in the revive branch after `show_panel` succeeds; keep `created_count` for window creations (the registry test asserts on that one); update the comment at `registry.rs` around 74. Then run `just test-control` once.

## Test

Registry test: open, faded close, open again: shown count 2, windows created 1. `tests/control.rs` as it is (it already expects 3).

## Relations

- Relates to: [Run the end-to-end control tests and visual tests in a required gate](01M7MPMVC996MQC4XAK63K65WZ-run-the-end-to-end-control-tests-and-visual-tests-in-a-required-gate.md), why this went unnoticed
