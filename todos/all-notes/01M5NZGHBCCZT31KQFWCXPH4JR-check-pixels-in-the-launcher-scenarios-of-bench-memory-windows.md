---
title: "Check pixels in the launcher scenarios of bench-memory-windows"
kind: improvement
component: project
origin: investigation
tags: [testing, tooling, memory]
---
# Check pixels in the launcher scenarios of bench-memory-windows

A benchmark that reads only the app's own state can report a healthy run for a window that paints nothing, and such a window looks cheap in memory. `tools/bench-memory-windows --check-pixels` closes that for the window scenarios: after each open phase it takes `window.screenshot` and fails the scenario when the PNG is empty or one colour (`tools/png-check`). The launcher scenarios `launcher-hide` and `launcher-close` still check nothing on screen.

## Suggested fix

Take one `window.screenshot` of `main` after the first open of `launcher-close` and run it through `tools/png-check`. `launcher-hide` shows and dismisses the launcher panel, which `window.screenshot` may not reach (check `docs/control-api.md`); if it cannot, say so in the script's header instead of leaving the gap unstated. Add the cases to `tools/tests/test_png_check.py`, which already stubs the app.
