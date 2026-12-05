---
title: "Keep the console's key hint strip inside the window"
kind: bug
component: ui
horizon: next
origin: review
tags: [gpui-rewrite, ux]
---
# Keep the console's key hint strip inside the window

Found on 2026-11-16 by the rw-console package in its code comparison of the GPUI console with the Tauri console (`src/devtools/` on `main`; table in the rewrite logbook `plans/rw-console-log.md`). At a 900 pt wide console window the key hint strip at the bottom runs past the right edge, worse at the 700 pt minimum width: with a record selected (which adds the record keys) the "Filter" hint lies outside the window. Visible in the console references added by rw-console (`crates/torchsnap-app/tests/references/console-{light,dark}.png`). It predates the console rework.

## Suggested fix

Let the strip wrap onto a second line like the launcher footer (whole hints, `flex_wrap`), or drop lower-ranked hints that do not fit; keep the strip's height stable when the selection appears. Test: at 700 pt with a record selected, every hint's bounds lie inside the window.

## Relations

- Part of: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md)
