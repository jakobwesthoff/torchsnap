---
title: "Show the crashed-gadget Settings card without the raw trap text"
kind: improvement
component: ui
origin: request
tags: [gpui-rewrite, ux]
---
# Show the crashed-gadget Settings card without the raw trap text

Jakob's decision (asqr 2026-11-18): the Settings card of a crashed gadget shows "<Gadget> crashed and was turned off." and one sentence "Details in the log file", without the technical reason such as "wasm trap: wasm `unreachable` instruction executed". The launcher notice stays as it is.

## Current state

`crates/torchsnap-app/src/models/gadgets.rs`, `crash_banner_text` (around line 363 and its tests around 526-533) builds the card text with the raw reason. Reference images `settings-gadgets-crash-{light,dark}.png` and `settings-gadget-page-crash-*` show it.

## Done when

The card text is the two sentences above in both places that show it, tests pin the text, the references are re-recorded, and the CHANGELOG entry about the crash card says what it shows.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
