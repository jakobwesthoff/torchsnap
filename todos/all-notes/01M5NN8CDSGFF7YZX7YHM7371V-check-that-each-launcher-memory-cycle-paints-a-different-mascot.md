---
title: "Check that each launcher memory cycle paints a different mascot"
kind: investigation
component: project
origin: investigation
tags: [macos, memory]
---
# Check that each launcher memory cycle paints a different mascot

The Tauri launcher cached one new decoded mascot image per show in WebKit, which grew memory by about 68 MiB over 500 shows on a Raspberry Pi 5 (Linux memory investigation, 2026-10-24). The GPUI launcher has no WebView, and its memory over show/hide cycles is measured: `tools/bench-memory-windows` ran 100 show and dismiss cycles and 100 `window.open`/`window.close` cycles of the launcher on a test profile of a release build, twice each (QA3, 2026-11-15). Footprint was 23 to 24 MB idle, about 31 MB after the first cycle and 29 to 32 MB after 100, with no growth after cycle 10 beyond the run-to-run spread of about 3 MB.

## Remaining

A footprint figure counts only for a launcher seen painted on screen, with a different mascot at consecutive cycles. The QA3 run did not verify that. The mascot is drawn after every dismiss and decoded in the background (`crates/torchsnap-app/src/windows/launcher/mascot_lifecycle.rs`), so a run in which the draw or the decode silently fails would look flat for the wrong reason.

- Take a `window.screenshot` of the launcher at several cycles of the benchmark (the control method exists, ADR 0083; `tools/bench-memory-windows --check-pixels` already uses it for window scenarios) and check that the card is painted with its mascot and that consecutive cycles show different mascots (compare the mascot region, or the draw record of the cycle).
- Repeat the 100-cycle run with the check in place and compare the footprint with the numbers above.
- The separate todo "Check pixels in the launcher scenarios of bench-memory-windows" adds one screenshot per launcher scenario; this check extends it to several cycles.

## Preconditions on the Mac

The installed Torchsnap must be quit (`pgrep -x torchsnap` empty). The benchmark's release build has the same bundle id, `app.torchsnap`, so a run without a test profile (`TORCHSNAP_PROFILE_DIR`, `TORCHSNAP_TEST_INSTANCE=1`, as `tools/bench-memory-windows` sets them) would write into the installed app's data.
