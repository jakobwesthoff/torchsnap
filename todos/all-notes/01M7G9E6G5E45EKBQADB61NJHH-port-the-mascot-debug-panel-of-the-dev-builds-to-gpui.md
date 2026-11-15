---
title: "Port the mascot debug panel of the dev builds to GPUI"
kind: feature
component: frontend
status: blocked
impact: low
horizon: someday
origin: discussion
tags: [gpui-rewrite, ux]
---
# Port the mascot debug panel of the dev builds to GPUI

In dev builds of the React launcher a double click on the mascot also opens a debug panel with the trace of the seasonal draw (which occasion, pool and character were drawn and why). The GPUI rewrite does not port it (decided by Claude for Jakob's review, 2026-11-15; the default of `LOG/plans/rewrite-plan-packages.md` section 9, question 2). The core draw record of the seasonal mascot package keeps the data, so the panel can come back later, perhaps as an entry of the dev console. ADR 0059 mentions the panel (line 86, `tauri dev`), so ADR 0081 says it is dropped.

## Goal

A dev-only view of the draw record, either as a launcher overlay or a dev console entry. Keep it out of release builds.

## Revisit when

The launcher parity step has landed and the dev console exists in GPUI; then decide whether the console should show draw records.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Keep the launcher at parity with seasonal mascots and the overlay](01M7G9BFG1JPGRDBHEB95JA1MK-keep-the-launcher-at-parity-with-seasonal-mascots-and-the-overlay.md)
