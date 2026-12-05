---
title: "Name the console's source filter by what it shows"
kind: bug
component: ui
impact: low
horizon: next
origin: review
tags: [gpui-rewrite, ux, logging]
---
# Name the console's source filter by what it shows

Found on 2026-11-16 by the rw-console package in its code comparison of the GPUI console with the Tauri console (`src/devtools/` on `main`; table in the rewrite logbook `plans/rw-console-log.md`). The closed source select in the console toolbar reads "5 selected" (Jakob's screenshot showed "8 selected") while every source is shown, which reads like a filter is active.

## Suggested fix

Label the closed select "All sources" when every source is shown, the source's name when exactly one is, and "N sources" otherwise, as the Tauri toolbar did (`ConsoleToolbar.tsx`, `SourceDropdown`). Where: `Select::multi` in `crates/torchsnap-ui/src/controls/select.rs` (a caller-supplied summary label) and `sources_select` in `crates/torchsnap-app/src/windows/console/`. Test the three cases.

## Relations

- Part of: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md)
