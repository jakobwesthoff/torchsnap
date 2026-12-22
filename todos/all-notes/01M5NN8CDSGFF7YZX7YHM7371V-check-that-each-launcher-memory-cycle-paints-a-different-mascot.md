---
title: "Check that each launcher memory cycle paints a different mascot"
kind: investigation
component: project
origin: implementation
tags: [macos, memory, testing, tooling]
---
# Check that each launcher memory cycle paints a different mascot

The Tauri launcher cached one new decoded mascot image per show in WebKit, which grew memory by about 68 MiB over 500 shows on a Raspberry Pi 5 (Linux memory investigation, 2026-10-24). The GPUI launcher has no WebView, and its memory over show/hide cycles is measured: `tools/bench-memory-windows` ran 100 show and dismiss cycles and 100 `window.open`/`window.close` cycles of the launcher on a test profile of a release build, twice each (QA3, 2026-11-15). Footprint was 23 to 24 MB idle, about 31 MB after the first cycle and 29 to 32 MB after 100, with no growth after cycle 10 beyond the run-to-run spread of about 3 MB.

## Remaining

A footprint figure counts only for a launcher seen painted on screen, with a different mascot at consecutive cycles. The QA3 run did not verify that. The mascot is drawn and decoded on every show (`crates/torchsnap-app/src/windows/launcher/mascot_lifecycle.rs`), so a run in which the draw or the decode silently fails would look flat for the wrong reason.

The launcher scenarios check nothing on screen today. `--check-pixels` takes a `window.screenshot` only in `window_scenario`, after the open snapshot, and runs it through `tools/png-check`; `launcher_scenario` (`launcher-hide`, `launcher-close`) takes none, and the script's header says "The launcher scenarios are not checked" (checked 2026-11-20).

- Take a `window.screenshot` of the launcher at several cycles of `launcher_scenario` (the control method exists, ADR 0032) and check that the card is painted with its mascot and that consecutive cycles show different mascots (compare the mascot region, or the draw record of the cycle). `launcher-hide` shows and dismisses the launcher panel; check in https://docs.torchsnap.app/control-api/commands/#windowscreenshot whether `window.screenshot` reaches it, and if it cannot, say so in the script's header.
- Do not take a single picture right after the show. On the first show of a freshly started app the screen can lag the show command: the Linux testbed run of 2026-10-24 (`tools/bench-memory-cycles`, a script of that Linux testbed work) saw "not painted (0 px)" on the first show, and with a hold of 1.5 s the same check reported painted. Take pictures until the area differs from one taken before the show, with a timeout.
- Test the check in `tools/tests` with a fake screen whose first picture is the desktop; `test_png_check.py` already stubs the app.
- Repeat the 100-cycle run with the check in place and compare the footprint with the numbers above.

## Preconditions on the Mac

The installed Torchsnap must be quit (`pgrep -x torchsnap` empty). The benchmark's release build has the same bundle id, `app.torchsnap`, so a run without a test profile (`TORCHSNAP_PROFILE_DIR`, `TORCHSNAP_TEST_INSTANCE=1`, as `tools/bench-memory-windows` sets them) would write into the installed app's data.
