---
title: "Replace the unreadable Page Up and Page Down key caps"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Replace the unreadable Page Up and Page Down key caps

Jakob reported on 2026-11-16, with a screenshot of the developer console's key hint strip (bundle from gpui-rewrite 73c83442, dark): the two caps before "Page" show small glyphs he cannot identify: "what symbols should those be. i cant identify them as anything, we need something else here".

## Problem

Read in the code (2026-11-16): `KeyCombo::caps` in `crates/torchsnap-app/src/shared/launcher_parts/slots.rs` maps `PageUp` to "⇞" (U+21DE) and `PageDown` to "⇟" (U+21DF); the spoken names are "Page Up" and "Page Down". At the strip's cap size the glyphs are a few pixels tall and, whatever font draws them, few people know them. The table is shared: the console strip (`console/keys.rs`, group "Page") and any launcher hint that names these keys use it. The Tauri build showed no hint for these keys, so this is new in the GPUI build. MacBook keyboards have no Page Up key at all; there it is Fn plus Up.

## Suggested fix

Text caps `PgUp` and `PgDn`, like the neighbouring "Home" and "End"; the group label stays "Page" and the spoken names stay "Page Up" and "Page Down". Update the test in `slots.rs` (`key("PageDown").caps()`) and the console references.

## Decisions

- 2026-11-16, Jakob (asqr 01M7JC4ZFP2XWC8Z8BFEFJT4M8): `PgUp` / `PgDn`; the arrow glyphs "sehen absurd aus".

## Relations

- Part of: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md)
