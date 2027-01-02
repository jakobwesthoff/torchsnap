---
title: "Decide whether the Show in Dock setting is worth keeping"
kind: refactor
component: ui
status: needs-discussion
horizon: someday
origin: discussion
tags: [simplification, macos, gpui-rewrite]
---
# Decide whether the Show in Dock setting is worth keeping

To be discussed again some time later (2026-12-04): whether Torchsnap needs the "Show in Dock" setting at all, or whether the app should only ever live in the menu bar. Not now.

## Facts

- The setting `show_in_dock` (General page, off by default) turns the app from an Accessory app into a Regular one: Dock icon, Cmd+Tab entry, a menu bar and a Dock menu, applied at once (ADR 5, `crates/torchsnap-app/src/app/dock.rs`). The menu bar icon stays in every case.
- It was decided on 2026-11-18  and kept on 2026-11-29, when the question was "keep or remove, menu bar only", at a cost of `dock.rs` (390 lines) and 684 lines of tests.

## What removing it would take

`dock.rs` and its tests, the row on the General page, the `show_in_dock` key with a migration that drops a stored value, the docs paragraphs in `start/settings.mdx` (torchsnap-docs), an amendment of ADR 5, and the Dock and menu bar items on the manual-check list.

## Revisit when

No trigger known; reconsider at the next sweep or when the settings are reviewed before 1.0.
