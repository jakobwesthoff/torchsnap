---
title: "The bench screen check can picture the first show before the launcher has painted"
kind: bug
component: project
impact: low
origin: implementation
tags: [linux, testing, tooling]
---
# The bench screen check can picture the first show before the launcher has painted

The pixel check in `tools/bench-memory-windows` takes a single picture right after the launcher is shown, and on the first show of a freshly started app that picture can still show the desktop. The `linux-testbed` run of 2026-10-24 saw this as "not painted (0 px)" on the first show, although the launcher paints: with a hold of 1.5 s after the show, the same check reported painted.

## Problem

With `--check-pixels`, `tools/bench-memory-windows` takes `window.screenshot` after each window opens (after the open snapshot) and fails when the PNG is empty or one colour (`tools/png-check`). The launcher scenarios `launcher-hide` and `launcher-close` are checked the same way: `launcher_scenario` takes one screenshot after the show command. The code is in `launcher_scenario` and `window_scenario`, around lines 158-230 of the script.

On the first show after the app starts, the screen can lag the show command, so that one picture still shows the desktop and the check fails. The failure points the safe way: a run fails, no invalid figure passes. The original observation came from `tools/bench-memory-cycles` on the `linux-testbed` branch, which no longer exists in the repository; the same race applies to the check that remains.

## Suggested fix

After the show, take pictures until the area differs from one taken before the show, with a timeout, instead of a single picture. Test it with a fake screen whose first picture is the desktop. The test goes in `tools/tests`, where `test_png_check.py` already stubs the app.
